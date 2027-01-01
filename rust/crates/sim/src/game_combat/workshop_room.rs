//! Room side of Workshop requests that need the map or a bot's next life.

use std::{f64::consts::TAU, sync::Arc, time::Duration};

use orpheus_workshop::{WorkshopGround, WorkshopSight, WorkshopSightBarriers, WorkshopValue};

use crate::{
    collision_scene::CollisionScene,
    game_combat::{BotState, RoomSimulation, deployables::BarrierProbeEntry},
    scene_assets::{queries::floor_between, weapon_terrain_category},
    static_ray::norm,
};

/// Rings searched around a point that has no floor of its own, in metres.
const RINGS: [f64; 6] = [1.0, 2.0, 4.0, 8.0, 16.0, 32.0];
const RING_PROBES: u32 = 8;
/// How far above the asked height a floor still counts.
const REACH_UP: f64 = 2.0;
/// Floors near the asked height win over ones far below it, such as the ground under a cliff.
const REACH_DOWN: [f64; 2] = [8.0, 60.0];

fn nearest_floor(ground: &CollisionScene, position: [f64; 3]) -> Option<[f64; 3]> {
    if !position.iter().all(|axis| axis.is_finite()) {
        return None;
    }
    REACH_DOWN.iter().find_map(|&down| {
        nearest_spot(position, |x, z| {
            let y = position[1];
            floor_between(ground, x, z, y + REACH_UP, y - down)
        })
    })
}

fn nearest_spot([x, y, z]: [f64; 3], floor: impl Fn(f64, f64) -> Option<f64>) -> Option<[f64; 3]> {
    if let Some(height) = floor(x, z) {
        return Some([x, height, z]);
    }
    RINGS.iter().find_map(|radius| {
        (0..RING_PROBES)
            .filter_map(|step| {
                let (sin, cos) = (TAU * f64::from(step) / f64::from(RING_PROBES)).sin_cos();
                let (x, z) = (x + radius * cos, z + radius * sin);
                floor(x, z).map(|height| [x, height, z])
            })
            .min_by(|a, b| (a[1] - y).abs().total_cmp(&(b[1] - y).abs()))
    })
}

impl RoomSimulation {
    pub(super) fn workshop_ground(&self) -> WorkshopGround {
        let Some(queries) = &self.spatial().spatial_queries else {
            return WorkshopGround::default();
        };
        let ground = Arc::clone(&queries.ground);
        WorkshopGround::new(move |position| nearest_floor(&ground, position))
    }

    /// The geometry bullets use, so that seeing and hitting agree.
    pub fn set_workshop_rays(&mut self, rays: Arc<CollisionScene>) {
        self.services_mut().workshop_state.rays = Some(rays);
    }

    /// Walls and props always block; barriers only when the script asks for them.
    pub(super) fn workshop_sight(&self) -> WorkshopSight {
        let Some(queries) = &self.spatial().spatial_queries else {
            return WorkshopSight::default();
        };
        let rays = self.services().workshop_state.rays.as_ref();
        let rays = Arc::clone(rays.unwrap_or(&queries.ground));
        let breakables = queries.breakables.clone();
        let category = weapon_terrain_category(&rays);
        let barriers: Vec<_> = if self.has_barrier_probe_targets() {
            self.barrier_probe_entries()
                .into_iter()
                .filter(BarrierProbeEntry::blocks_sight)
                .collect()
        } else {
            Vec::new()
        };
        WorkshopSight::new(move |from, to, rule| {
            let open =
                rays.segment_clear_with_breakables(from, to, category, breakables.as_deref());
            let delta: [f64; 3] = std::array::from_fn(|axis| to[axis] - from[axis]);
            let distance = norm(delta);
            if open != Some(true) || distance <= 1e-6 {
                return open == Some(true);
            }
            let direction = delta.map(|axis| axis / distance);
            RoomSimulation::probe_barrier_ray_entries_matching(
                &barriers,
                from,
                direction,
                distance,
                |entry| match rule {
                    WorkshopSightBarriers::Ignore => false,
                    WorkshopSightBarriers::All => true,
                    WorkshopSightBarriers::EnemiesOf(team) => team != Some(entry.team()),
                },
            )
            .is_none()
        })
    }

    /// Bots only: a player's own client decides where that player looks.
    pub(super) fn turn_workshop_bot(&mut self, entity: u32, direction: [f64; 3], to_player: bool) {
        let Some(&ecs) = self.actors_index().by_wire.get(&entity) else {
            return;
        };
        if let Some(mut state) = self.world.get_mut::<BotState>(ecs) {
            state.bot.turn_at_once(direction, to_player);
        }
    }

    /// `None` gives the bots their hero's name back.
    fn name_workshop_bots(&mut self, bots: &[u32], name: Option<&str>) {
        let state = &mut self.services_mut().workshop_state;
        for (&key, wire) in &state.dummy_bots {
            if !bots.contains(wire) {
                continue;
            }
            match name {
                Some(name) => state.dummy_bot_names.insert(key, name.to_owned()),
                None => state.dummy_bot_names.remove(&key),
            };
        }
    }

    /// Bots only. Match clocks are not driven from here yet.
    pub(super) fn apply_workshop_room_action(&mut self, name: &str, args: &[WorkshopValue]) {
        if let "start forcing dummy bot name" | "stop forcing dummy bot name" = name {
            let bots = args.first().map(WorkshopValue::as_entities);
            let forced = args.get(1).map(WorkshopValue::as_display_string);
            self.name_workshop_bots(&bots.unwrap_or_default(), forced.as_deref());
            return;
        }
        let Some(&ecs) = args
            .first()
            .and_then(WorkshopValue::as_entity)
            .and_then(|entity| self.actors_index().by_wire.get(&entity))
        else {
            return;
        };
        let hero = match name {
            "resurrect" => None,
            "start forcing player to be hero" => {
                let Some(hero) =
                    args.get(1)
                        .map(WorkshopValue::as_display_string)
                        .and_then(|query| {
                            self.services()
                                .workshop_state
                                .heroes
                                .as_deref()?
                                .find_hero(&query)
                                .map(|hero| (hero.guid, hero.body, hero.name.clone()))
                        })
                else {
                    return;
                };
                Some(hero)
            }
            _ => return,
        };
        let Some(mut state) = self.world.get_mut::<BotState>(ecs) else {
            return;
        };
        let dead = state.bot.dead || state.vitals.death().is_some();
        match hero {
            None if !dead => return,
            Some((guid, _, _)) if !dead && state.bot.spawn.hero == guid => return,
            Some((guid, body, name)) => {
                let spawn = Arc::make_mut(&mut state.bot.spawn);
                (spawn.hero, spawn.body, spawn.name, spawn.hero_body) = (guid, body, name, true);
            }
            None => {}
        }
        // The respawn pass brings it back under a new id; variables follow it there.
        state.resurrect_pending = Some((state.bot.position, state.bot.yaw, 0));
        state.respawn_at = Some(Duration::ZERO);
    }
}

#[cfg(test)]
mod tests {
    use orpheus_workshop::parse_workshop;

    use super::*;

    #[test]
    fn the_nearest_spot_is_the_floor_below_or_the_closest_ring() {
        let ledge = |x: f64, _z: f64| (x >= 3.0).then_some(1.0);
        assert_eq!(nearest_spot([5.0, 2.0, 0.0], ledge), Some([5.0, 1.0, 0.0]));
        assert_eq!(nearest_spot([0.0, 2.0, 0.0], ledge), Some([4.0, 1.0, 0.0]));
        assert_eq!(nearest_spot([-90.0, 2.0, 0.0], ledge), None);
    }

    #[test]
    fn a_dead_bot_returns_as_the_forced_hero_where_it_was_sent() {
        let heroes = crate::game_heroes::HeroCatalog::from_json(
            r#"{"0x0000000000001001": {"name": "Dummy Alpha", "class": "Damage", "body": "0x0000000000002001"},
                "0x0000000000001002": {"name": "Dummy Beta", "class": "Damage", "body": "0x0000000000002002"}}"#,
        )
        .unwrap();
        let program = parse_workshop(
            r#"
rule("spawn")
{
    event { Ongoing - Global; }
    actions
    {
        Create Dummy Bot(Hero(Dummy Alpha), Team 2, 0, Vector(0, 0, 5), Forward);
        Wait(0.016, Ignore Condition);
        Global.Bot = Players In Slot(0, Team 2);
        Set Player Variable(Global.Bot, Mark, 7);
        Kill(Global.Bot, Null);
        Wait(0.016, Ignore Condition);
        Start Forcing Player To Be Hero(Global.Bot, Hero(Dummy Beta));
        Teleport(Global.Bot, Vector(3, 0, 9));
    }
}
"#,
        )
        .expect("parse");
        assert_eq!(program.unknown_summary_line(), None);
        let mut room = RoomSimulation::new(Vec::new()).unwrap();
        room.set_workshop_heroes(Arc::new(heroes));
        room.attach_workshop_program(program);
        for tick in 1..=6 {
            room.step_workshop_tick(tick);
        }
        let old = room.services().workshop_state.dummy_bots[&(1, 0)];
        room.respawn_due(7, Duration::from_millis(112)).unwrap();
        let new = room.services().workshop_state.dummy_bots[&(1, 0)];
        assert_ne!(old, new);
        let ecs = room.actors_index().by_wire[&new];
        let state = room.world.get::<BotState>(ecs).unwrap();
        assert!(!state.bot.dead && state.vitals.death().is_none());
        assert_eq!(state.bot.spawn.name, "Dummy Beta");
        assert_eq!(state.bot.position, [3.0, 0.0, 9.0]);
        assert_eq!(
            room.workshop_vm().unwrap().player_var(new, "mark"),
            Some(&WorkshopValue::Number(7.0))
        );
    }

    #[test]
    fn a_wall_hides_what_is_behind_it_and_a_bot_turns_at_once() {
        let heroes = crate::game_heroes::HeroCatalog::from_json(
            r#"{"0x0000000000001001": {"name": "Dummy Alpha", "class": "Damage", "body": "0x0000000000002001"}}"#,
        )
        .unwrap();
        let program = parse_workshop(
            r#"
rule("sight and facing")
{
    event { Ongoing - Global; }
    actions
    {
        Global.Hidden = Is In Line of Sight(Vector(0, 0.5, 0.2), Vector(-2, 0.5, 0.2), Barriers Do Not Block LOS);
        Global.Open = Is In Line of Sight(Vector(0, 0.5, 5), Vector(-2, 0.5, 5), All Barriers Block LOS);
        Create Dummy Bot(Hero(Dummy Alpha), Team 2, 0, Vector(0, 0, 5), Forward);
        Wait(0.016, Ignore Condition);
        Set Facing(Players In Slot(0, Team 2), Vector(1, 0, 0), To World);
    }
}
"#,
        )
        .unwrap();
        assert!(program.unknown_names.is_empty());
        let mut room = RoomSimulation::new(Vec::new()).unwrap();
        room.enable_spatial_queries(
            false,
            Arc::new(crate::game_combat::tests::fixture_ground()),
            crate::game_combat::RoomSpatialNeeds::Queries,
        );
        room.set_workshop_heroes(Arc::new(heroes));
        room.attach_workshop_program(program);
        for tick in 1..=4 {
            room.step_workshop_tick(tick);
        }
        let vm = room.workshop_vm().unwrap();
        assert_eq!(vm.global_var("Hidden"), Some(&WorkshopValue::Bool(false)));
        assert_eq!(vm.global_var("Open"), Some(&WorkshopValue::Bool(true)));
        let bot = room.services().workshop_state.dummy_bots[&(1, 0)];
        let ecs = room.actors_index().by_wire[&bot];
        let yaw = room.world.get::<BotState>(ecs).unwrap().bot.yaw;
        assert!((yaw - 16_384.0).abs() < 1.0, "facing +X, got {yaw}");
    }
}
