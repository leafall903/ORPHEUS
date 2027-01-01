//! Headless T3a 32-hero spatial fuzzer runner (§9.3).

use std::sync::Arc;
use std::time::Instant;

use orpheus_sim::collision_scene::BreakableState;
use orpheus_sim::commands::Command;
use orpheus_sim::game_clock::{FIRST_TICK, TICK_PERIOD};
use orpheus_sim::game_combat::RoomSimulation;
use orpheus_sim::game_replication::{BodyId, BodyStep, OwnerBodyRuntime};
use orpheus_sim::scene_assets::SceneAssets;
use orpheus_sim::script_graph::RoomSpatialNeeds;
use orpheus_sim::script_player::{OwnerBodySetup, OwnerBodySpawn};
use orpheus_sim::script_snapshot_wire::View;
use orpheus_sim::world::Movement;

use super::miner::{HazardAnchor, HazardCategory, MinedMap};
use super::oracles::{AlarmHit, AlarmKind, ReproSeed, normalize_root_cause};

use orpheus_sim::game_instance::RETAIL_QUANTA;

pub struct FuzzConfig {
    pub full_angles: bool,
    pub hero_filter: Option<Vec<String>>,
}

#[derive(Default)]
pub struct FuzzStats {
    pub maps_run: usize,
    pub heroes_run: usize,
    pub total_runs: usize,
    pub total_ticks: usize,
    pub elapsed_secs: f64,
}

#[path = "../conformance/roster.rs"]
mod roster;

/// Mid-range (2.5m-6.0m) railing-breaking heroes resolved via the shared
/// conformance hero roster: `(roster_id, primary_skill_buttons)`.
/// Blast radii and projectile ballistics come strictly from `OwnerBodyRuntime`.
const MID_RANGE_BREAKER_SKILLS: &[(&str, u32)] = &[
    ("doomfist", 0x10),  // Doomfist E (Seismic Slam)
    ("junkrat", 0x01),   // Junkrat LMB (Frag Launcher)
    ("pharah", 0x01),    // Pharah LMB (Rocket Launcher)
    ("reinhardt", 0x10), // Reinhardt E (Fire Strike)
];

fn deg_to_wire_yaw(deg: f64) -> i32 {
    ((deg.rem_euclid(360.0)) * 65_536.0 / 360.0).round() as i32
}

fn deg_to_wire_pitch(deg: f64) -> i32 {
    ((deg.clamp(-89.0, 89.0)) * 65_536.0 / 360.0).round() as i32
}

pub fn fuzz_mined_map(
    mined: &MinedMap,
    assets: &SceneAssets,
    cfg: &FuzzConfig,
) -> Result<(Vec<AlarmHit>, FuzzStats), String> {
    let started = Instant::now();
    let prepared = assets
        .prepare(mined.map.clone())
        .map_err(|e| format!("prepare {}: {e}", mined.spec.tag))?;
    let ground = prepared.ground_scene();
    let combat = prepared.combat_rays_scene();
    let weapon_cat = orpheus_sim::scene_assets::weapon_terrain_category(combat);
    let breakables = Arc::new(BreakableState::new());

    let mut room = RoomSimulation::new(Vec::new())
        .map_err(|e| format!("RoomSimulation::new {}: {e}", mined.spec.tag))?;
    room.enable_spatial_queries(
        false,
        prepared.test_combat_rays(),
        RoomSpatialNeeds::Queries,
    );
    room.set_breakables(Arc::clone(&breakables));
    room.prepare_spatial_frame(FIRST_TICK)
        .map_err(|e| format!("prepare_spatial_frame {}: {e}", mined.spec.tag))?;
    let spatial_frame = room.owner_startup_spatial_frame(0);

    let heroes: Vec<_> = assets
        .heroes()
        .heroes()
        .filter(|h| {
            cfg.hero_filter.as_ref().is_none_or(|filters| {
                filters.iter().any(|f| {
                    h.name
                        .to_ascii_lowercase()
                        .contains(&f.to_ascii_lowercase())
                        || format!("0x{:016X}", h.guid).eq_ignore_ascii_case(f)
                })
            })
        })
        .cloned()
        .collect();

    let angle_offsets: &[(f64, f64)] = if cfg.full_angles {
        &[(0.0, 0.0), (45.0, 0.0), (0.0, 25.0), (0.0, -25.0)]
    } else {
        &[(0.0, 0.0), (0.0, -20.0)]
    };

    // Exercise movement + primary/secondary/ability1/ability2/ult/melee/jump.
    let phases: &[(u32, u32, i8)] = &[
        (0x1, 4, 0),     // LMB
        (0x800, 4, 127), // quick melee while closing distance
        (0x8, 5, 127),   // Shift ability
        (0x10, 5, 127),  // E ability
        (0x2, 4, 0),     // RMB
        (0x4, 3, 127),   // Jump
        (0x20, 4, 127),  // Q ult
    ];
    let timeline: Vec<(u32, u32, i8)> = phases.to_vec();

    let mut hits = Vec::new();
    let mut stats = FuzzStats {
        maps_run: 1,
        heroes_run: heroes.len(),
        ..FuzzStats::default()
    };
    let dt = TICK_PERIOD.as_secs_f64();

    for (h_idx, hero) in heroes.iter().enumerate() {
        let factory = match assets.compile_owner_factory_for_test(&prepared, hero) {
            Ok(f) => f,
            Err(err) => {
                if let Some(first) = mined.anchors.first() {
                    hits.push(AlarmHit {
                        seed: ReproSeed {
                            map_guid: first.map_guid.clone(),
                            mode_guid: first.mode_guid.clone(),
                            hero_guid: format!("0x{:016X}", hero.guid),
                            hero_name: hero.name.clone(),
                            category: first.category,
                            start_position: first.position,
                            yaw: deg_to_wire_yaw(first.yaw_deg),
                            pitch: deg_to_wire_pitch(first.pitch_deg),
                            input_timeline: Vec::new(),
                            alarm: AlarmKind::VmCrash,
                            root_cause: format!("compile_owner_factory: {err}"),
                            detail: format!("{err}"),
                        },
                    });
                }
                continue;
            }
        };

        for anchor in &mined.anchors {
            let anchor_angles: &[(f64, f64)] =
                if anchor.category == HazardCategory::BreakableRailing && !cfg.full_angles {
                    // Aim toward the breakable prop rather than -20 deg into the floor.
                    &[(0.0, 0.0), (5.0, 0.0)]
                } else {
                    angle_offsets
                };
            for &(dyaw, dpitch) in anchor_angles {
                stats.total_runs += 1;
                breakables.clear();
                let yaw = deg_to_wire_yaw(anchor.yaw_deg + dyaw);
                let pitch = deg_to_wire_pitch(anchor.pitch_deg + dpitch);
                let owner = BodyId {
                    entity: 0xa000_0200 + (h_idx as u32),
                    generation: 1,
                };
                let mut mover =
                    match prepared.player_spawn_mover_at(hero.body, 0, anchor.position, yaw) {
                        Ok(mut m) => {
                            m.set_breakables(Arc::clone(&breakables));
                            m
                        }
                        Err(err) => {
                            hits.push(AlarmHit {
                                seed: make_seed(
                                    anchor,
                                    hero.guid,
                                    &hero.name,
                                    yaw,
                                    pitch,
                                    &[],
                                    AlarmKind::VmCrash,
                                    "player_spawn_mover_at",
                                    &err.to_string(),
                                ),
                            });
                            continue;
                        }
                    };
                let mut player = match factory.start_with_setup(
                    OwnerBodySpawn {
                        controller: 0xa000_0100 + (h_idx as u32),
                        entity: owner.entity,
                        body_filter: orpheus_sim::match_scene::team_bit(0).unwrap_or(0x08),
                        slot: h_idx as u8,
                        frame: FIRST_TICK,
                        pose: Movement {
                            position: anchor.position,
                            yaw,
                            pitch,
                            ..Movement::default()
                        },
                        eye_position: Some([
                            anchor.position[0],
                            anchor.position[1] + mover.eye_height(),
                            anchor.position[2],
                        ]),
                        quanta: RETAIL_QUANTA,
                        skin: 0,
                    },
                    OwnerBodySetup {
                        spatial_frame: spatial_frame.clone(),
                        team_member_counts: Some(
                            orpheus_sim::game_instance::TeamMemberCounts::from_teams(false, [0]),
                        ),
                        room_activity: Some(prepared.owner_room_activity()),
                        mover_settings: Default::default(),
                        is_transfer_spawn: false,
                    },
                ) {
                    Ok(p) => p,
                    Err(err) => {
                        hits.push(AlarmHit {
                            seed: make_seed(
                                anchor,
                                hero.guid,
                                &hero.name,
                                yaw,
                                pitch,
                                &[],
                                AlarmKind::VmCrash,
                                "start_with_setup",
                                &err.to_string(),
                            ),
                        });
                        continue;
                    }
                };

                let mut frame = FIRST_TICK;
                // Settle one idle tick so spawn-edge depenetration is excluded from movement checks.
                let settle_cmd = Command {
                    frame,
                    yaw,
                    pitch,
                    ..Command::default()
                };
                if mover
                    .step(ground.triangles(), settle_cmd, dt, |_, _| {})
                    .is_err()
                {
                    continue;
                }
                let mut prev_pos = mover.pose().position;
                let mut peak_y = prev_pos[1];
                let mut stuck_ticks = 0u32;
                let mut vm_failed = false;
                let mut void_flagged = false;
                let mut tunnel_flagged = false;
                let mut stuck_flagged = false;
                let mut teleported = false;

                'phase_loop: for &(buttons, ticks, forward) in phases {
                    for _ in 0..ticks {
                        frame += 1;
                        stats.total_ticks += 1;
                        let cmd = Command {
                            frame,
                            yaw,
                            pitch,
                            buttons,
                            forward,
                            ..Command::default()
                        };
                        if let Err(err) = player.advance(cmd, &mover, BodyStep::Posed) {
                            hits.push(AlarmHit {
                                seed: make_seed(
                                    anchor,
                                    hero.guid,
                                    &hero.name,
                                    yaw,
                                    pitch,
                                    &timeline,
                                    AlarmKind::VmCrash,
                                    &normalize_root_cause(&err.to_string()),
                                    &format!("advance({buttons:#x}@f{frame}): {err}"),
                                ),
                            });
                            vm_failed = true;
                            break 'phase_loop;
                        }
                        for (vc_frame, vc, _) in player.take_velocity_changes() {
                            mover.queue_velocity_change(vc_frame, vc);
                        }
                        let pose = mover.pose();
                        let eye = [
                            pose.position[0],
                            pose.position[1] + mover.eye_height(),
                            pose.position[2],
                        ];
                        let yaw_rad = f64::from(yaw) * std::f64::consts::TAU / 65_536.0;
                        let pitch_rad = f64::from(pitch) * std::f64::consts::TAU / 65_536.0;
                        let aim_dir = [
                            yaw_rad.sin() * pitch_rad.cos(),
                            pitch_rad.sin(),
                            yaw_rad.cos() * pitch_rad.cos(),
                        ];
                        for _shot in player.take_shots(Some(cmd), &mover) {
                            if let Ok(hit) = combat.cast_weapon_ray(
                                eye,
                                aim_dir,
                                50.0,
                                weapon_cat,
                                Some(&breakables),
                            ) {
                                for &(_, placement) in &hit.breakables {
                                    breakables.mark_broken(placement);
                                }
                            }
                        }
                        if buttons & 0x800 != 0 {
                            if let Ok(hit) = combat.cast_weapon_ray(
                                eye,
                                aim_dir,
                                2.8,
                                weapon_cat,
                                Some(&breakables),
                            ) {
                                for &(_, placement) in &hit.breakables {
                                    breakables.mark_broken(placement);
                                }
                            }
                            let melee_tip = [
                                eye[0] + aim_dir[0] * 1.6,
                                eye[1] + aim_dir[1] * 1.6,
                                eye[2] + aim_dir[2] * 1.6,
                            ];
                            for placement in
                                combat.breakables_in_sphere(melee_tip, 0.9, Some(&breakables))
                            {
                                breakables.mark_broken(placement);
                            }
                        }
                        if let Some((m_frame, motion)) = player.take_scripted_motion() {
                            let _ = mover.queue_scripted_motion(m_frame, motion);
                        }
                        if let Err(err) = mover.step(ground.triangles(), cmd, dt, |_, _| {}) {
                            hits.push(AlarmHit {
                                seed: make_seed(
                                    anchor,
                                    hero.guid,
                                    &hero.name,
                                    yaw,
                                    pitch,
                                    &timeline,
                                    AlarmKind::VmCrash,
                                    "Mover::step",
                                    &format!("step({buttons:#x}@f{frame}): {err:?}"),
                                ),
                            });
                            vm_failed = true;
                            break 'phase_loop;
                        }
                        let next_pos = mover.pose().position;
                        if next_pos[1] > peak_y {
                            peak_y = next_pos[1];
                        }

                        // Check VM completeness & projection invariants.
                        if let Some(snap) = player.snapshot() {
                            if !snap.initialization_complete() {
                                let diag = snap
                                    .diagnostics
                                    .first()
                                    .map(|d| format!("{d:?}"))
                                    .unwrap_or_else(|| "Incomplete".to_owned());
                                hits.push(AlarmHit {
                                    seed: make_seed(
                                        anchor,
                                        hero.guid,
                                        &hero.name,
                                        yaw,
                                        pitch,
                                        &timeline,
                                        AlarmKind::VmCrash,
                                        &normalize_root_cause(&diag),
                                        &diag,
                                    ),
                                });
                                vm_failed = true;
                                break 'phase_loop;
                            }
                            if let Err(err) = player.encoder().project(snap, View::Owner) {
                                hits.push(AlarmHit {
                                    seed: make_seed(
                                        anchor,
                                        hero.guid,
                                        &hero.name,
                                        yaw,
                                        pitch,
                                        &timeline,
                                        AlarmKind::VmCrash,
                                        "owner_projection",
                                        &err.to_string(),
                                    ),
                                });
                                vm_failed = true;
                                break 'phase_loop;
                            }
                        }

                        // ALARM-TUNNEL: check the mover's authoritative `ContactWorld` directly
                        // using a swept probe at `y + 1.25m` (strictly inside the CharacterBody
                        // cylinder above the `pogo + radius` floor-lift zone on slopes) with
                        // vertical-wall normal `< 0.20`, excluding teleport ticks (`step_dist <= 1.5`).
                        let step_dx = next_pos[0] - prev_pos[0];
                        let step_dy = next_pos[1] - prev_pos[1];
                        let step_dz = next_pos[2] - prev_pos[2];
                        let step_dist = step_dx.hypot(step_dy).hypot(step_dz);
                        if step_dist > 1.5 {
                            teleported = true;
                        }
                        let move_cat = mover.collision_category();
                        if !tunnel_flagged && step_dist > 0.05 && step_dist <= 1.5 {
                            let cw = mover.contact_world();
                            let sweep_start = [
                                prev_pos[0] as f32,
                                (prev_pos[1] + 1.25) as f32,
                                prev_pos[2] as f32,
                            ];
                            let sweep_end = [
                                next_pos[0] as f32,
                                (next_pos[1] + 1.25) as f32,
                                next_pos[2] as f32,
                            ];
                            let cw_hit = cw
                                .scene_sweep_with_breakables(
                                    orpheus_collision::contact_gjk::sweep::MeshProbe {
                                        points: &[[0.0, 0.0, 0.0]],
                                        radius: 0.05,
                                        start: sweep_start,
                                        end: sweep_end,
                                        category: move_cat,
                                    },
                                    Some(&breakables),
                                )
                                .ok()
                                .flatten();
                            if let Some(ch) = cw_hit {
                                let frac = f64::from(ch.hit.fraction);
                                // Retail CharacterBody (`contact_triangle.rs`) is intentionally
                                // one-sided: front faces block, backfaces are pass-through escape
                                // planes. Only treat a Mesh hit as a solid wall crossing when the
                                // sweep hits the triangle's outward front face; Hull and Round
                                // shapes are always solid.
                                let is_front_face = match cw.shape(ch.shape) {
                                    Some(shape) => match (shape.geometry(), ch.triangle) {
                                        (
                                            orpheus_collision::contact_world::StaticGeometry::Mesh(
                                                mesh,
                                            ),
                                            Some(tid),
                                        ) => mesh.triangle(tid).is_none_or(|tri| {
                                            let world_normal = match shape.frame() {
                                                Some(frame) => {
                                                    orpheus_collision::contact_math::rotate(
                                                        frame.rotation,
                                                        tri.normal(),
                                                    )
                                                }
                                                None => tri.normal(),
                                            };
                                            orpheus_collision::contact_math::dot(
                                                ch.hit.normal,
                                                world_normal,
                                            ) > 0.0
                                        }),
                                        _ => true,
                                    },
                                    None => true,
                                };
                                if is_front_face
                                    && ch.hit.normal[1].abs() < 0.20
                                    && frac > 0.05
                                    && frac < 0.95
                                {
                                    let real_probe = mover.placement_probe();
                                    let real_cp = real_probe.capsule_pose();
                                    let embedded = !real_probe
                                        .fits(real_cp.radius, real_cp.top)
                                        .unwrap_or(true);
                                    // When not embedded during a multi-round corner slide, the
                                    // straight chord prev -> next can clip a doorway corner while
                                    // an L-shaped lateral detour (<= 0.65m along the wall normal)
                                    // around that corner is completely clear.
                                    let has_corner_detour = !embedded
                                        && step_dist >= 0.45
                                        && {
                                            let nx = ch.hit.normal[0];
                                            let nz = ch.hit.normal[2];
                                            let nlen = nx.hypot(nz).max(1.0e-5);
                                            let mid = [
                                                (sweep_start[0] + sweep_end[0]) * 0.5,
                                                (sweep_start[1] + sweep_end[1]) * 0.5,
                                                (sweep_start[2] + sweep_end[2]) * 0.5,
                                            ];
                                            [0.35_f32, 0.65, -0.35, -0.65].into_iter().any(|off| {
                                            let detour = [
                                                mid[0] + (nx / nlen) * off,
                                                mid[1],
                                                mid[2] + (nz / nlen) * off,
                                            ];
                                            let leg1 = cw
                                                .scene_sweep_with_breakables(
                                                    orpheus_collision::contact_gjk::sweep::MeshProbe {
                                                        points: &[[0.0, 0.0, 0.0]],
                                                        radius: 0.05,
                                                        start: sweep_start,
                                                        end: detour,
                                                        category: move_cat,
                                                    },
                                                    Some(&breakables),
                                                )
                                                .ok()
                                                .flatten();
                                            let leg2 = cw
                                                .scene_sweep_with_breakables(
                                                    orpheus_collision::contact_gjk::sweep::MeshProbe {
                                                        points: &[[0.0, 0.0, 0.0]],
                                                        radius: 0.05,
                                                        start: detour,
                                                        end: sweep_end,
                                                        category: move_cat,
                                                    },
                                                    Some(&breakables),
                                                )
                                                .ok()
                                                .flatten();
                                            leg1.is_none() && leg2.is_none()
                                        })
                                        };
                                    if (step_dist >= 0.45 && !has_corner_detour) || embedded {
                                        hits.push(AlarmHit {
                                            seed: make_seed(
                                                anchor,
                                                hero.guid,
                                                &hero.name,
                                                yaw,
                                                pitch,
                                                &timeline,
                                                AlarmKind::Tunnel,
                                                "Mover::contact_world_tunnel",
                                                &format!(
                                                    "ContactWorld sweep (y+1.25m, embedded={embedded}, dist={step_dist:.3}m) crossed solid wall {prev_pos:?} -> {next_pos:?} at frac={frac:.3} (normal={:?})",
                                                    ch.hit.normal
                                                ),
                                            ),
                                        });
                                        tunnel_flagged = true;
                                    }
                                }
                            }
                        }

                        // ALARM-VOID: unexpected drop >1.5m below an unbreakable railing anchor
                        // (excluding teleports and jumping over the railing top) ONLY when the
                        // mover's authoritative `ContactWorld` has an unbroken vertical railing
                        // between `anchor.position` and `next_pos` at `anchor.y + 0.9m`.
                        let cleared_railing_top = peak_y >= anchor.position[1] + 0.75;
                        if !void_flagged
                            && !teleported
                            && matches!(anchor.category, HazardCategory::UnbreakableRailing)
                            && !cleared_railing_top
                            && next_pos[1] < anchor.position[1] - 1.5
                            && (step_dy < -0.25 || mover.pose().velocity[1] < -2.0)
                        {
                            let rx = next_pos[0] - anchor.position[0];
                            let rz = next_pos[2] - anchor.position[2];
                            let rdist = rx.hypot(rz);
                            let crossed_solid_railing = rdist > 0.25 && {
                                let cw = mover.contact_world();
                                cw.scene_sweep_with_breakables(
                                    orpheus_collision::contact_gjk::sweep::MeshProbe {
                                        points: &[[0.0, 0.0, 0.0]],
                                        radius: 0.05,
                                        start: [
                                            anchor.position[0] as f32,
                                            (anchor.position[1] + 0.9) as f32,
                                            anchor.position[2] as f32,
                                        ],
                                        end: [
                                            next_pos[0] as f32,
                                            (anchor.position[1] + 0.9) as f32,
                                            next_pos[2] as f32,
                                        ],
                                        category: move_cat,
                                    },
                                    Some(&breakables),
                                )
                                .ok()
                                .flatten()
                                .is_some_and(|h| {
                                    h.hit.normal[1].abs() < 0.25 && h.hit.fraction < 0.9
                                })
                            };
                            if crossed_solid_railing {
                                hits.push(AlarmHit {
                                    seed: make_seed(
                                        anchor,
                                        hero.guid,
                                        &hero.name,
                                        yaw,
                                        pitch,
                                        &timeline,
                                        AlarmKind::Void,
                                        "Mover::railing_drop_void",
                                        &format!(
                                            "crossed ContactWorld unbroken railing plane and dropped {:.2}m below anchor",
                                            anchor.position[1] - next_pos[1]
                                        ),
                                    ),
                                });
                                void_flagged = true;
                            }
                        }

                        // ALARM-STUCK: >= 15 consecutive throttled ticks with < 1cm movement.
                        if !stuck_flagged && forward != 0 && step_dist < 0.01 {
                            stuck_ticks += 1;
                            if stuck_ticks >= 15 {
                                hits.push(AlarmHit {
                                    seed: make_seed(
                                        anchor,
                                        hero.guid,
                                        &hero.name,
                                        yaw,
                                        pitch,
                                        &timeline,
                                        AlarmKind::Stuck,
                                        "Mover::geometry_stuck_15t",
                                        &format!(
                                            "stuck for {stuck_ticks} ticks near {:?}",
                                            next_pos
                                        ),
                                    ),
                                });
                                stuck_flagged = true;
                            }
                        } else {
                            stuck_ticks = 0;
                        }

                        prev_pos = next_pos;
                    }
                }

                // ALARM-BREAKABLE: on BreakableRailing anchors, offensive phases should break at least one prop.
                if !vm_failed
                    && anchor.category == HazardCategory::BreakableRailing
                    && breakables.broken_count() == 0
                {
                    hits.push(AlarmHit {
                        seed: make_seed(
                            anchor,
                            hero.guid,
                            &hero.name,
                            yaw,
                            pitch,
                            &timeline,
                            AlarmKind::Breakable,
                            "breakable_not_shattered_in_t3a_driver",
                            "no breakable marked broken after LMB/melee/Shift/E/RMB/Q sequence",
                        ),
                    });
                }
            }

            // Independent mid-range (2.5m-6.0m, forward=0, NO 0x800 melee) skill breakable pass
            // driving real `OwnerBodyRuntime`, `Mover`, `owner_move` (Doomfist E Seismic Slam),
            // and `ProjectileFlight` (Junkrat LMB, Pharah LMB, Reinhardt E) from production data.
            if anchor.category == HazardCategory::BreakableRailing {
                if let Some(&(_, skill_buttons)) = MID_RANGE_BREAKER_SKILLS
                    .iter()
                    .find(|&&(id, _)| roster::hero_guid(id) == hero.guid)
                {
                    stats.total_runs += 1;
                    breakables.clear();
                    let yaw = deg_to_wire_yaw(anchor.yaw_deg);
                    let pitch = deg_to_wire_pitch(anchor.pitch_deg);
                    let yaw_rad = f64::from(yaw) * std::f64::consts::TAU / 65_536.0;
                    // Probe backwards along -aim to pick a GROUNDED, unobstructed standoff in [2.5, 6.0]m.
                    let aim_dir = [yaw_rad.sin(), 0.0, yaw_rad.cos()];
                    let standoff_pos = [5.5_f64, 4.5, 3.5, 2.5].into_iter().find_map(|dist| {
                        let bx = anchor.position[0] - aim_dir[0] * dist;
                        let bz = anchor.position[2] - aim_dir[2] * dist;
                        let test_eye = [bx, anchor.position[1] + 1.4, bz];
                        let clear_los = combat
                            .cast_weapon_ray(test_eye, aim_dir, dist, weapon_cat, None)
                            .ok()
                            .is_some_and(|h| h.wall.is_none_or(|w| w.distance >= dist - 0.5));
                        if !clear_los {
                            return None;
                        }
                        let floor_hit = ground
                            .cast_ray(
                                [bx, anchor.position[1] + 1.0, bz],
                                [0.0, -1.0, 0.0],
                                2.5,
                                orpheus_sim::scene_assets::MOVER_CATEGORY,
                            )
                            .ok()
                            .flatten()?;
                        ((floor_hit.point[1] - anchor.position[1]).abs() <= 0.8)
                            .then_some((dist, [bx, floor_hit.point[1], bz]))
                    });
                    let Some((standoff, back_pos)) = standoff_pos else {
                        // No grounded unobstructed mid-range standoff exists behind this anchor.
                        continue;
                    };
                    let mid_timeline = vec![(skill_buttons, 8, 0)];
                    let mid_owner = BodyId {
                        entity: 0xa000_0600 + (h_idx as u32),
                        generation: 1,
                    };
                    let mut mid_mover =
                        match prepared.player_spawn_mover_at(hero.body, 0, back_pos, yaw) {
                            Ok(mut m) => {
                                m.set_breakables(Arc::clone(&breakables));
                                m
                            }
                            Err(err) => {
                                hits.push(AlarmHit {
                                    seed: make_seed(
                                        anchor,
                                        hero.guid,
                                        &hero.name,
                                        yaw,
                                        pitch,
                                        &mid_timeline,
                                        AlarmKind::VmCrash,
                                        "mid_range_spawn_mover",
                                        &err.to_string(),
                                    ),
                                });
                                continue;
                            }
                        };
                    let mut mid_player = match factory.start_with_setup(
                        OwnerBodySpawn {
                            controller: 0xa000_0500 + (h_idx as u32),
                            entity: mid_owner.entity,
                            body_filter: orpheus_sim::match_scene::team_bit(0).unwrap_or(0x08),
                            slot: h_idx as u8,
                            frame: FIRST_TICK,
                            pose: Movement {
                                position: back_pos,
                                yaw,
                                pitch,
                                ..Movement::default()
                            },
                            eye_position: Some([
                                back_pos[0],
                                back_pos[1] + mid_mover.eye_height(),
                                back_pos[2],
                            ]),
                            quanta: RETAIL_QUANTA,
                            skin: 0,
                        },
                        OwnerBodySetup {
                            spatial_frame: spatial_frame.clone(),
                            team_member_counts: Some(
                                orpheus_sim::game_instance::TeamMemberCounts::from_teams(
                                    false,
                                    [0],
                                ),
                            ),
                            room_activity: Some(prepared.owner_room_activity()),
                            mover_settings: Default::default(),
                            is_transfer_spawn: false,
                        },
                    ) {
                        Ok(p) => p,
                        Err(err) => {
                            hits.push(AlarmHit {
                                seed: make_seed(
                                    anchor,
                                    hero.guid,
                                    &hero.name,
                                    yaw,
                                    pitch,
                                    &mid_timeline,
                                    AlarmKind::VmCrash,
                                    "mid_range_start_with_setup",
                                    &err.to_string(),
                                ),
                            });
                            continue;
                        }
                    };
                    let mut mid_frame = FIRST_TICK;
                    let mut flights: Vec<(
                        orpheus_sim::projectile_flight::ProjectileFlight,
                        Option<f64>,
                        bool,
                    )> = Vec::new();
                    let mut vm_ok = true;
                    let is_doomfist = hero.guid == roster::hero_guid("doomfist");
                    let mid_pitch = if is_doomfist {
                        deg_to_wire_pitch(45.0)
                    } else {
                        pitch
                    };
                    // Settle 20 idle ticks so hero spawn equip completes, then trigger the skill
                    // (forward=0, NO melee). For Doomfist E, tap Jump (0x40) right before pressing
                    // 0x10 with downward pitch to invoke airborne targeted Seismic Slam
                    // (`owner_select_landing` + `ground_wave_targets` -> `break_in_ground_wave`).
                    for step_idx in 0..141u32 {
                        mid_frame += 1;
                        stats.total_ticks += 1;
                        let buttons = if is_doomfist {
                            if (20..=25).contains(&step_idx) {
                                0x40
                            } else if (26..=35).contains(&step_idx) {
                                skill_buttons
                            } else {
                                0
                            }
                        } else if (20..=29).contains(&step_idx) {
                            skill_buttons
                        } else {
                            0
                        };
                        let cmd = Command {
                            frame: mid_frame,
                            yaw,
                            pitch: mid_pitch,
                            buttons,
                            forward: 0,
                            ..Command::default()
                        };
                        if let Err(err) = mid_player.advance(cmd, &mid_mover, BodyStep::Posed) {
                            hits.push(AlarmHit {
                                seed: make_seed(
                                    anchor,
                                    hero.guid,
                                    &hero.name,
                                    yaw,
                                    pitch,
                                    &mid_timeline,
                                    AlarmKind::VmCrash,
                                    &normalize_root_cause(&err.to_string()),
                                    &format!("mid_range advance({buttons:#x}@f{mid_frame}): {err}"),
                                ),
                            });
                            vm_ok = false;
                            break;
                        }
                        mid_mover.set_move_request(mid_player.move_request());
                        mid_mover.set_owner_move(mid_player.owner_move());
                        for (vc_frame, vc, server_only) in mid_player.take_velocity_changes() {
                            mid_mover.queue_script_velocity_change(vc_frame, vc, server_only);
                        }
                        if let Some(modifiers) = mid_player.movement_modifiers() {
                            mid_mover.track_modifiers(cmd.frame, modifiers);
                        }
                        if let Some(directions) = mid_player.direction_modifiers() {
                            mid_mover.track_direction_modifiers(cmd.frame, directions);
                        }
                        while let Some((m_frame, motion)) = mid_player.take_scripted_motion() {
                            let _ = mid_mover.queue_scripted_motion(m_frame, motion);
                        }
                        for shot in mid_player.take_shots(Some(cmd), &mid_mover) {
                            match shot {
                                orpheus_sim::game_combat::PosedShot::Hitscan(hs) => {
                                    if let Ok(hit) = combat.cast_weapon_ray(
                                        hs.origin,
                                        hs.direction,
                                        hs.reach,
                                        weapon_cat,
                                        Some(&breakables),
                                    ) {
                                        for &(_, placement) in &hit.breakables {
                                            breakables.mark_broken(placement);
                                        }
                                    }
                                }
                                orpheus_sim::game_combat::PosedShot::Projectile(proj) => {
                                    let blast_radius = proj
                                        .ballistics
                                        .blast
                                        .as_ref()
                                        .map(|b| {
                                            b.rings.iter().map(|&(r, _)| r).fold(0.0_f64, f64::max)
                                        })
                                        .filter(|&r| r > 0.0);
                                    let piercing = proj.piercing;
                                    if let Some(flight) =
                                        orpheus_sim::projectile_flight::ProjectileFlight::new(
                                            proj.ballistics,
                                            proj.origin,
                                            proj.direction,
                                            None,
                                        )
                                    {
                                        let flight = if let Some(g) = proj.gravity {
                                            flight.with_gravity(g)
                                        } else {
                                            flight
                                        };
                                        flights.push((
                                            flight.with_piercing(piercing),
                                            blast_radius,
                                            piercing,
                                        ));
                                    }
                                }
                                _ => {}
                            }
                        }
                        let mut live_flights = Vec::with_capacity(flights.len());
                        for (mut flight, blast_radius, piercing) in flights.drain(..) {
                            let ended = flight.advance(mid_frame, &[], |origin, dir, reach| {
                                let res = combat.cast_weapon_ray(
                                    origin,
                                    dir,
                                    reach,
                                    weapon_cat,
                                    Some(&breakables),
                                )?;
                                for &(_, placement) in &res.breakables {
                                    if piercing {
                                        breakables.mark_broken(placement);
                                    }
                                }
                                if !piercing {
                                    if let Some(&(_, placement)) = res.breakables.first() {
                                        breakables.mark_broken(placement);
                                        return Ok(res.breakables.first().map(|&(d, _)| d));
                                    }
                                }
                                Ok(res.wall.map(|w| w.distance))
                            });
                            match ended {
                                Ok(Some(end)) => {
                                    if let Some(radius) = blast_radius {
                                        for placement in combat.breakables_in_sphere(
                                            end.point,
                                            radius,
                                            Some(&breakables),
                                        ) {
                                            breakables.mark_broken(placement);
                                        }
                                    }
                                }
                                Ok(None) => live_flights.push((flight, blast_radius, piercing)),
                                Err(_) => {}
                            }
                        }
                        flights = live_flights;
                        if let Err(err) = mid_mover.step(ground.triangles(), cmd, dt, |_, _| {}) {
                            hits.push(AlarmHit {
                                seed: make_seed(
                                    anchor,
                                    hero.guid,
                                    &hero.name,
                                    yaw,
                                    pitch,
                                    &mid_timeline,
                                    AlarmKind::VmCrash,
                                    "mid_range_mover_step",
                                    &format!("step({buttons:#x}@f{mid_frame}): {err:?}"),
                                ),
                            });
                            vm_ok = false;
                            break;
                        }
                        if breakables.broken_count() > 0 {
                            break;
                        }
                    }
                    if vm_ok && breakables.broken_count() == 0 {
                        hits.push(AlarmHit {
                            seed: make_seed(
                                anchor,
                                hero.guid,
                                &hero.name,
                                yaw,
                                pitch,
                                &mid_timeline,
                                AlarmKind::Breakable,
                                "mid_range_skill_breakable_unshattered",
                                &format!(
                                    "real OwnerBodyRuntime mid-range ({standoff:.1}m, forward=0, no melee) skill {skill_buttons:#x} shattered 0 breakables"
                                ),
                            ),
                        });
                    }
                }
            }
        }
    }

    stats.elapsed_secs = started.elapsed().as_secs_f64();
    Ok((hits, stats))
}

#[allow(clippy::too_many_arguments)]
fn make_seed(
    anchor: &HazardAnchor,
    hero_guid: u64,
    hero_name: &str,
    yaw: i32,
    pitch: i32,
    timeline: &[(u32, u32, i8)],
    alarm: AlarmKind,
    root_cause: &str,
    detail: &str,
) -> ReproSeed {
    ReproSeed {
        map_guid: anchor.map_guid.clone(),
        mode_guid: anchor.mode_guid.clone(),
        hero_guid: format!("0x{hero_guid:016X}"),
        hero_name: hero_name.to_owned(),
        category: anchor.category,
        start_position: anchor.position,
        yaw,
        pitch,
        input_timeline: timeline.to_vec(),
        alarm,
        root_cause: root_cause.to_owned(),
        detail: detail.to_owned(),
    }
}
