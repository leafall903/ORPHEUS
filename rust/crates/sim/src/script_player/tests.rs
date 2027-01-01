use crate::deadeye::target_delta;
use crate::script_init::World;
use crate::script_init::{
    WorldCombat as _, WorldEntities as _, WorldMovement as _, WorldPresentation as _,
    WorldSpatial as _, WorldSpawnsAi as _,
};
use std::collections::{BTreeMap, BTreeSet};

use super::*;
use crate::{
    collision_scene::CollisionScene,
    commands::Command,
    game_combat::{PosedShot, Stun, eye_height},
    game_content::TUTORIAL_MODE,
    game_heroes::CASSIDY,
    game_hitscan::{TargetPose, aim_direction},
    game_replication::BodyStep,
    mover::{Mover, sample_movement_flags},
    scene_assets::MOVER_CATEGORY,
    script_expr::to_float,
    script_init::{Site, TargetTagEffect},
    script_wire::Value,
    static_ray::{Vec3, capsule_entry_distance, norm},
    world::GAME_MODE_ENTITY,
};

mod charge_receiver;
mod launch_origin;
mod projectile_expiry_profile;
mod shield_presentation;

impl PlayerBodyRuntime {
    fn script_world(&mut self) -> crate::room_script_world::RoomScriptWorld<'_> {
        crate::room_script_world::RoomScriptWorld::new(&mut self.ecs, self.subject)
    }
}
use crate::{
    collision_index::TriangleIndex, contact_world::ContactWorld, game_instance::TOURNAMENT_QUANTA,
    mover_settings::MoverSettings,
};

#[allow(clippy::too_many_arguments)]
fn spawn_test_ecs(
    graphs: Arc<GraphStore>,
    mode: u64,
    hero: u64,
    controller: u32,
    entity: u32,
    body_filter: u64,
    position: [f64; 3],
    target_tags: Option<BTreeSet<u64>>,
    spatial_frame: Option<Arc<crate::game_combat::RoomSpatialFrame>>,
) -> (bevy_ecs::world::World, bevy_ecs::entity::Entity) {
    use crate::room_script_world::components::*;
    let mut ecs = bevy_ecs::world::World::new();
    let mut env = ScriptEnvResource::new(graphs, mode);
    env.spatial_frame = spatial_frame;
    ecs.insert_resource(env);
    let subject = ecs
        .spawn((
            ScriptSubjectComponent {
                entity,
                controller,
                owner: 0,
                hero,
                body_definition: 0,
                team: crate::match_scene::team_from_spawn_filter(body_filter),
                body_filter,
                pool_types_known: true,
                dead: false,
                placement_graphs: Vec::new(),
                in_transfer_startup: false,
                controller_on_fire: false,
                voice_variant_counter: 0,
                voice_cooldowns: Default::default(),
            },
            ScriptPoseComponent {
                position,
                collision_category: 0x08,
                ..Default::default()
            },
            ScriptVitalsComponent {
                vitals: Vitals::empty(),
                death_source: None,
            },
            ScriptTagsAndModsComponent {
                base_target_tags: target_tags,
                ..Default::default()
            },
            ScriptMotionOutboxComponent::default(),
            ScriptOwnerInputComponent::default(),
            ScriptRequestsOutboxComponent::default(),
        ))
        .id();
    (ecs, subject)
}

fn prepared_soldier_component(
    graphs: Arc<GraphStore>,
    tagged: bool,
) -> (Component, bevy_ecs::world::World, bevy_ecs::entity::Entity) {
    use crate::{game_clock::FIRST_TICK, game_content::GameMap};
    let pools = crate::game_pools::PoolCatalog::from_graphs(&graphs)
        .unwrap()
        .hero_pools(SOLDIER)
        .unwrap();
    let body = &graphs.bodies()[&0x0400_0000_0000_03cf];
    assert!(body.target_tags.is_some());
    let roots = crate::script_init::player_roots(body, &graphs).unwrap();
    let health = pools.total();
    let variables = crate::script_init::player_entity_variables(body, health, health);
    let entity = 0xa000_0101;
    let (mut ecs, subject) = spawn_test_ecs(
        Arc::clone(&graphs),
        PRACTICE_RANGE_MODE,
        SOLDIER,
        0xa000_0100,
        entity,
        crate::match_scene::team_bit(0).unwrap(),
        GameMap::practice_range().spawn_point(0, 0).unwrap().0,
        tagged.then(|| body.target_tags.clone().unwrap()),
        None,
    );
    let mut component = Component::start(
        graphs,
        entity,
        variables,
        roots,
        FIRST_TICK,
        &mut crate::room_script_world::RoomScriptWorld::new(&mut ecs, subject),
        MAX_INIT_WORK,
    )
    .unwrap();
    component
        .advance_frame(
            FIRST_TICK,
            &mut crate::room_script_world::RoomScriptWorld::new(&mut ecs, subject),
        )
        .unwrap();
    (component, ecs, subject)
}

fn movement_blocker_spawn_bundle(state_rid: u16) -> serde_json::Value {
    serde_json::json!({
        "version": 1,
        "graphs": [
            {
                "index": 621, "items": 2,
                "header": {"m_nodesBitCount": 2, "m_statesBitCount": 2,
                           "m_remoteSyncNodesBitCount": 2, "m_syncVarsBitCount": 2},
                "fields": {}, "containers": {}, "unknown_nodes": [],
                "states": [], "entries": [0], "remote": [], "sync_vars": [],
                "nodes": [
                    {"pos": 0, "uid": 0, "rid": 0, "remote": -1, "state": null,
                     "class": "STUStatescriptEntryGameMessage", "client_only": false,
                     "server_only": false, "fields": {}},
                    {"pos": 1, "uid": 1, "rid": state_rid, "remote": -1, "state": 1,
                     "class": "STUStatescriptStateMoveTo", "client_only": false,
                     "server_only": false, "fields": {}}
                ]
            }
        ],
        "bodies": {
            "0x040000000000AF12": {
                "hero": "0x02E000000000AF12",
                "name": "Movement blocker fixture",
                "graphs": [{"graph": 621, "m_75408640": 0}],
                "manager": null, "weapons": []
            }
        },
        "missing": []
    })
}

fn movement_blocker_spawn_factory(roots: Vec<Root>) -> PlayerBodyFactory {
    use crate::game_content::PRACTICE_RANGE_MODE;
    let bundle = movement_blocker_spawn_bundle(1);
    let graphs = Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap());
    let codecs = Arc::new(CodecTable::from_json(r#"{"classes":{}}"#).unwrap());
    let hero = Hero {
        guid: 0x02e0_0000_0000_af12,
        name: "Fixture".into(),
        en_name: None,
        role: "Damage".into(),
        body: 0x0400_0000_0000_af12,
    };
    let (mut factory, _) = fixture_body_factory();
    factory.graphs = Arc::clone(&graphs);
    factory.codecs = Arc::clone(&codecs);
    factory.mode = PRACTICE_RANGE_MODE;
    factory.hero = hero.guid;
    factory.body = hero.body;
    factory.roots = roots;
    let body = graphs.bodies().values().next().unwrap();
    factory.variables = crate::script_init::player_entity_variables(body, 400.0, 400.0);
    factory.movement_blockers = Arc::new(mount_movement_blockers(&graphs, &factory.roots));
    factory.charge_route =
        charge::ChargeRoute::prepare(&graphs, body, factory.mode, &factory.roots).unwrap();
    factory
}

mod abilities_and_mobility;
mod hero_matrix_audit;
mod lifecycle_and_state;
mod movement_and_sprint;
mod ultimates_and_forms;
mod weapon_firing;
mod wire_and_projection;

mod passive_damage;
