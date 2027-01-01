//! Compact (<= 5 KB) pure-data JSON repro snapshot exporter (§9.4) and
//! room-level breakable state inspection/reset helpers (盲区 14).

use serde::{Deserialize, Serialize};

use super::RoomSimulation;
use super::{BotState, PlayerBodyState};

/// Maximum serialized byte size for a one-click `dump-repro` snapshot.
pub const MAX_REPRO_SNAPSHOT_BYTES: usize = 5120;
/// Maximum input samples retained (~5 seconds at 62.5 Hz).
pub const MAX_REPRO_INPUT_SAMPLES: usize = 315;
/// Maximum VM diagnostics emitted in a repro snapshot.
pub const MAX_REPRO_VM_DIAGNOSTICS: usize = 20;
/// Horizontal/3D radius (meters) around the focus entity for nearby summaries.
pub const REPRO_NEARBY_RADIUS_M: f64 = 10.0;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReproInputSample {
    pub tick: u32,
    pub entity: u32,
    pub hero_guid: u64,
    pub position: [f32; 3],
    pub yaw: i32,
    pub pitch: i32,
    pub buttons: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReproEntitySummary {
    pub entity: u32,
    pub kind: String,
    pub team: Option<u8>,
    pub position: [f32; 3],
    pub alive: bool,
    pub health: Option<f32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReproBreakableSummary {
    pub broken_count: usize,
    pub broken_placements: Vec<usize>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReproSnapshot {
    pub schema_version: u32,
    pub map_guid: u64,
    pub mode_guid: u64,
    pub tick: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub focus_entity: Option<u32>,
    pub inputs: Vec<ReproInputSample>,
    pub nearby_entities: Vec<ReproEntitySummary>,
    pub breakables: ReproBreakableSummary,
    pub vm_diagnostics: Vec<String>,
}

fn dist3(a: [f64; 3], b: [f64; 3]) -> f64 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    dx.hypot(dy).hypot(dz)
}

fn round_pos_f32(p: [f64; 3]) -> [f32; 3] {
    p.map(|v| ((v * 100.0).round() / 100.0) as f32)
}

impl RoomSimulation {
    /// Reset all broken map breakables to intact (used on round/sub-map transitions).
    pub fn reset_breakables(&self) {
        if let Some(breakables) = self
            .spatial()
            .spatial_queries
            .as_ref()
            .and_then(|q| q.breakables.as_deref())
        {
            breakables.clear();
        }
    }

    /// Return the currently broken map breakable placement indices (sorted).
    pub fn broken_breakable_placements(&self) -> Vec<usize> {
        let mut list = self
            .spatial()
            .spatial_queries
            .as_ref()
            .and_then(|q| q.breakables.as_deref())
            .map_or_else(Vec::new, |b| b.broken_placements());
        list.sort_unstable();
        list
    }

    /// Record a compact input/pose sample into the bounded 5-second repro ring buffer.
    pub fn record_repro_input(&mut self, sample: ReproInputSample) {
        let ring = &mut self.spatial_mut().repro_inputs;
        if ring.len() >= MAX_REPRO_INPUT_SAMPLES {
            ring.pop_front();
        }
        ring.push_back(sample);
    }

    /// Build a structured repro snapshot focused around `focus_entity` (or the first player).
    pub fn dump_repro_snapshot(
        &self,
        focus_entity: Option<u32>,
        note: Option<&str>,
    ) -> ReproSnapshot {
        let map_guid = self.config().map_guid.unwrap_or(0);
        let mode_guid = self
            .services()
            .pvp_objective
            .as_ref()
            .map_or(0, |p| p.mode_guid());
        let tick = self.spatial().spatial_frame.as_ref().map_or(0, |(t, _)| *t);

        let mut focus = focus_entity;
        let mut focus_pos: Option<[f64; 3]> = None;
        for (&wire, &ecs_entity) in &self.actors_index().players_by_wire {
            if let Some(player) = self.world.get::<PlayerBodyState>(ecs_entity) {
                if focus.is_none() || focus == Some(wire) {
                    focus = Some(wire);
                    focus_pos = Some(player.mover.pose().position);
                    break;
                }
            }
        }

        let mut nearby_entities = Vec::new();
        for (&wire, &ecs_entity) in &self.actors_index().players_by_wire {
            let Some(player) = self.world.get::<PlayerBodyState>(ecs_entity) else {
                continue;
            };
            let pos = player.mover.pose().position;
            if focus_pos.is_none_or(|center| dist3(pos, center) <= REPRO_NEARBY_RADIUS_M) {
                let vitals = player.vitals();
                nearby_entities.push(ReproEntitySummary {
                    entity: wire,
                    kind: "player".to_owned(),
                    team: Some(player.team),
                    position: round_pos_f32(pos),
                    alive: vitals.is_none_or(|v| v.death().is_none()),
                    health: vitals.map(|v| ((v.total() * 10.0).round() / 10.0) as f32),
                });
            }
        }
        for (&wire, &ecs_entity) in &self.actors_index().by_wire {
            let Some(bot) = self.world.get::<BotState>(ecs_entity) else {
                continue;
            };
            let pos = bot.bot.position;
            if focus_pos.is_none_or(|center| dist3(pos, center) <= REPRO_NEARBY_RADIUS_M) {
                let vitals = &bot.vitals;
                nearby_entities.push(ReproEntitySummary {
                    entity: wire,
                    kind: "bot".to_owned(),
                    team: Some(bot.bot.spawn.team),
                    position: round_pos_f32(pos),
                    alive: vitals.death().is_none(),
                    health: Some(((vitals.total() * 10.0).round() / 10.0) as f32),
                });
            }
        }

        let broken = self.broken_breakable_placements();
        let breakables = ReproBreakableSummary {
            broken_count: broken.len(),
            broken_placements: broken.into_iter().take(32).collect(),
        };

        let diags = &self.services().runtime_diagnostics;
        let vm_diagnostics: Vec<String> = diags
            .iter()
            .rev()
            .take(MAX_REPRO_VM_DIAGNOSTICS)
            .rev()
            .map(|s| s.chars().take(120).collect())
            .collect();

        let inputs: Vec<ReproInputSample> = self.spatial().repro_inputs.iter().cloned().collect();

        ReproSnapshot {
            schema_version: 1,
            map_guid,
            mode_guid,
            tick,
            note: note.map(|n| n.chars().take(160).collect()),
            focus_entity: focus,
            inputs,
            nearby_entities,
            breakables,
            vm_diagnostics,
        }
    }

    /// Serialize a one-click repro snapshot guaranteed to fit within `MAX_REPRO_SNAPSHOT_BYTES` (5 KB).
    pub fn dump_repro_json(
        &self,
        focus_entity: Option<u32>,
        note: Option<&str>,
    ) -> Result<String, serde_json::Error> {
        let mut snap = self.dump_repro_snapshot(focus_entity, note);
        let mut json = serde_json::to_string(&snap)?;
        if json.len() <= MAX_REPRO_SNAPSHOT_BYTES {
            return Ok(json);
        }
        // Progressively tighten diagnostic length, nearby entities, and older inputs
        // (always retaining the newest input samples first) until within 5 KB.
        for diag in &mut snap.vm_diagnostics {
            if diag.chars().count() > 64 {
                *diag = diag.chars().take(64).collect();
            }
        }
        snap.nearby_entities.truncate(16);
        snap.breakables.broken_placements.truncate(16);
        json = serde_json::to_string(&snap)?;
        while json.len() > MAX_REPRO_SNAPSHOT_BYTES && snap.inputs.len() > 8 {
            let keep = snap.inputs.len() / 2;
            let start = snap.inputs.len() - keep;
            snap.inputs = snap.inputs.split_off(start);
            json = serde_json::to_string(&snap)?;
        }
        while json.len() > MAX_REPRO_SNAPSHOT_BYTES && !snap.vm_diagnostics.is_empty() {
            snap.vm_diagnostics.remove(0);
            json = serde_json::to_string(&snap)?;
        }
        while json.len() > MAX_REPRO_SNAPSHOT_BYTES && !snap.inputs.is_empty() {
            snap.inputs.remove(0);
            json = serde_json::to_string(&snap)?;
        }
        Ok(json)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dump_repro_json_caps_diagnostics_and_stays_within_5kb() {
        let mut room = RoomSimulation::new(Vec::new()).unwrap();
        room.set_map(0x0800_0000_0000_0001, "");
        for tick in 0..MAX_REPRO_INPUT_SAMPLES as u32 {
            room.record_repro_input(ReproInputSample {
                tick,
                entity: 0x1001,
                hero_guid: 0x02E0_0000_0000_0001,
                position: [tick as f32 * 0.1, 1.0, 2.0],
                yaw: (tick as i32) * 10,
                pitch: 0,
                buttons: tick & 0xF,
            });
        }
        for i in 0..35 {
            room.record_diagnostic(format!("vm-diag-{i}: {}", "x".repeat(200)));
        }
        let json = room
            .dump_repro_json(Some(0x1001), Some("doomfist slid through railing"))
            .expect("serialize repro snapshot");
        assert!(
            json.len() <= MAX_REPRO_SNAPSHOT_BYTES,
            "repro snapshot exceeded 5 KB: {} bytes",
            json.len()
        );
        let parsed: ReproSnapshot = serde_json::from_str(&json).expect("round-trip JSON");
        assert_eq!(parsed.schema_version, 1);
        assert_eq!(parsed.map_guid, 0x0800_0000_0000_0001);
        assert_eq!(parsed.focus_entity, Some(0x1001));
        assert!(parsed.vm_diagnostics.len() <= MAX_REPRO_VM_DIAGNOSTICS);
        assert!(parsed.note.as_deref() == Some("doomfist slid through railing"));
    }

    #[test]
    fn reset_breakables_clears_recorded_placements() {
        let mut room = RoomSimulation::new(Vec::new()).unwrap();
        let state = std::sync::Arc::new(crate::collision_scene::BreakableState::new());
        room.enable_spatial_queries(
            false,
            std::sync::Arc::new(crate::game_combat::tests::fixture_ground()),
            crate::script_graph::RoomSpatialNeeds::Queries,
        );
        room.set_breakables(std::sync::Arc::clone(&state));
        assert!(state.mark_broken(3));
        assert!(state.mark_broken(1));
        assert_eq!(room.broken_breakable_placements(), vec![1, 3]);
        room.reset_breakables();
        assert!(room.broken_breakable_placements().is_empty());
    }
}
