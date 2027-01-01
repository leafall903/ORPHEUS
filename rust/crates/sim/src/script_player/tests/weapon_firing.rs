use super::*;

#[test]
fn swept_displacement_requests_belong_to_the_live_player_body() {
    use crate::script_init::{Relocation, ScriptedMotion, SweptDisplacement};

    let (factory, spawn) = fixture_body_factory();
    let mut body = factory.start(spawn).unwrap();
    let displacement = SweptDisplacement::new([2.25, 0.0, 0.0]).unwrap();
    let alternate = ScriptedMotion::Relocate(Relocation::new([0.0, 0.0, 1.0]).unwrap());
    let site = Site {
        entity: spawn.entity,
        instance: 1,
        graph: 1_783,
        node: Some(4),
    };
    let foreign = Site {
        entity: spawn.controller,
        ..site
    };
    assert_eq!(
        crate::script_init::WorldMovement::queue_swept_displacement(
            &mut crate::room_script_world::RoomScriptWorld::new(&mut body.ecs, body.subject),
            foreign,
            31,
            displacement,
        ),
        None
    );
    assert_eq!(
        crate::script_init::WorldMovement::queue_swept_displacement(
            &mut crate::room_script_world::RoomScriptWorld::new(&mut body.ecs, body.subject),
            site,
            31,
            displacement
        ),
        Some(true)
    );
    assert_eq!(
        body.script_world()
            .queue_scripted_motion(site, 32, alternate),
        Some(true)
    );
    assert_eq!(
        body.take_scripted_motion(),
        Some((31, ScriptedMotion::Sweep(displacement)))
    );
    assert_eq!(body.take_scripted_motion(), Some((32, alternate)));
    assert_eq!(body.take_scripted_motion(), None);
    assert_eq!(
        body.script_world()
            .queue_scripted_motion(site, 32, alternate),
        Some(true)
    );
    assert!(
        body.receive_damage(
            10_000.0,
            crate::vitals::Death {
                time: 0.5,
                frame: 31,
                killer: spawn.controller,
            },
            &crate::script_init::HitTags::EMPTY
        )
        .killed
    );
    assert_eq!(body.take_scripted_motion(), None);
    assert_eq!(
        body.script_world()
            .queue_scripted_motion(site, 33, alternate),
        Some(false)
    );
}

#[test]
fn player_natives_follow_the_verified_owner_and_override_shapes() {
    use crate::script_expr::EvalError;
    use serde_json::json;

    let spawn = fixture_body_factory().1;
    let mut runtime = fixture_hitscan_factory(20.0).start(spawn).unwrap();
    let evaluate = |body: &mut PlayerBodyRuntime, config: &Json| {
        body.component.evaluate_state_config(
            1,
            0,
            config,
            &mut crate::room_script_world::RoomScriptWorld::new(&mut body.ecs, body.subject),
        )
    };
    let owner = json!({"$":"STU_B5A0CAF0","m_EE729DCB":0});
    let size = json!({"$":"STU_FDBB0B67","m_entity":owner});
    assert_eq!(evaluate(&mut runtime, &size), Ok(Value::Float(1.0)));
    for (value, supported) in [
        (Value::Integer(1), true),
        (Value::Float(1.0), true),
        (Value::Bool(true), false),
        (Value::Float(1.25), false),
        (Value::Null, true),
    ] {
        runtime
            .component
            .set_entity_variable(
                31_210,
                value,
                &mut crate::room_script_world::RoomScriptWorld::new(
                    &mut runtime.ecs,
                    runtime.subject,
                ),
            )
            .unwrap();
        assert_eq!(
            evaluate(&mut runtime, &size),
            if supported {
                Ok(Value::Float(1.0))
            } else {
                Err(EvalError::UnsupportedConfig("STU_FDBB0B67".into()))
            }
        );
    }
    let dynamic = json!({"$":"STUConfigVarDynamic","m_identifier":400,"m_60DB8F99":true});
    let dynamic_size = json!({"$":"STU_FDBB0B67","m_entity":dynamic});
    for (entity, supported) in [(spawn.entity, true), (spawn.entity + 1, false), (0, false)] {
        runtime
            .component
            .set_entity_variable(
                400,
                Value::Entity(entity),
                &mut crate::room_script_world::RoomScriptWorld::new(
                    &mut runtime.ecs,
                    runtime.subject,
                ),
            )
            .unwrap();
        assert_eq!(
            evaluate(&mut runtime, &dynamic_size).ok(),
            supported.then_some(Value::Float(1.0))
        );
    }

    let mut scoped = json!({
        "$":"STU_F4C77F4A", "m_4BA4C058":1, "m_EE729DCB":0,
        "m_value":{"$":"STU_37F20D24","m_resourceKey":null,"m_EE729DCB":0}
    });
    let original_mode = runtime.env().mode;
    for mode in [PRACTICE_RANGE_MODE, TUTORIAL_MODE] {
        runtime.env_mut().mode = mode;
        assert_eq!(evaluate(&mut runtime, &scoped), Ok(Value::Asset(mode)));
    }
    runtime.env_mut().mode = original_mode;
    scoped["m_4BA4C058"] = json!(2);
    assert_eq!(
        evaluate(&mut runtime, &scoped),
        Err(EvalError::UnsupportedConfig("STU_F4C77F4A".into()))
    );
    scoped["m_4BA4C058"] = json!(1);
    scoped["m_value"] = owner.clone();
    assert_eq!(
        evaluate(&mut runtime, &scoped),
        Err(EvalError::UnsupportedConfig("STU_F4C77F4A".into()))
    );

    let ai = json!({"$":"STU_DB742151","m_entity":owner,"m_EE729DCB":0});
    assert_eq!(
        evaluate(&mut runtime, &ai),
        Ok(Value::Entity(spawn.controller))
    );
    let path = json!({"$":"STU_D3EB8D87","m_00903303":ai,"m_EE729DCB":0});
    assert_eq!(evaluate(&mut runtime, &path), Ok(Value::Bool(false)));
    assert!(runtime.env().spatial_frame.is_none());
    let site = Site {
        entity: spawn.entity,
        instance: 1,
        graph: 42,
        node: Some(0),
    };
    let mut host = runtime.script_world();
    assert_eq!(
        host.entity_variable(spawn.controller, 32581),
        Some(Value::Null)
    );
    assert_eq!(host.entity_variable(spawn.controller + 0x100, 32581), None);
    assert_eq!(
        host.entity_component92(site, spawn.controller + 0x100),
        None
    );
    let mut weapon = crate::script_init::AiWeaponOverride {
        target: spawn.entity,
        slot: 0,
        identifier: 0x0d80_0000_0000_023a,
        enabled: false,
        priority: 2.0,
        prefer_later: false,
    };
    assert_eq!(host.ai_weapon_override(site, weapon, true), Some(false));
    weapon.target = spawn.controller + 0x100;
    assert_eq!(host.ai_weapon_override(site, weapon, true), None);
    let other_path =
        json!({"$":"STU_D3EB8D87","m_00903303":{"$":"STU_DB742151","m_entity":dynamic}});
    assert_eq!(
        evaluate(&mut runtime, &other_path),
        Err(EvalError::UnsupportedConfig("STU_DB742151".into()))
    );
    let branch = json!({"$":"STU_A77AC2AC","m_EE729DCB":0});
    assert_eq!(evaluate(&mut runtime, &branch), Ok(Value::Bool(false)));
    runtime.env_mut().mode = TUTORIAL_MODE;
    assert_eq!(evaluate(&mut runtime, &branch), Ok(Value::Bool(true)));
    runtime.env_mut().mode = PRACTICE_RANGE_MODE;
    let flag = |value| json!({"$":"STUConfigVarBool","m_EE729DCB":0,"m_value":value});
    let selector = json!({
        "$":"STU_ED45C5E8","m_EE729DCB":0,"m_range":{"$":"STUConfigVarFloat","m_value":0},
        "m_first":flag(0),"m_second":flag(0),"m_subject":owner
    });
    assert_eq!(evaluate(&mut runtime, &selector), Ok(Value::Null));
    let unsupported_selector = Err(EvalError::UnsupportedConfig("STU_ED45C5E8".into()));
    for (field, value) in [
        ("m_second", flag(1)),
        ("m_range", json!({"$":"STUConfigVarFloat","m_value":2.5})),
        ("m_subject", dynamic.clone()),
        ("m_other", owner.clone()),
        ("m_filter", Json::Null),
    ] {
        let mut variant = selector.clone();
        variant[field] = value;
        assert_eq!(
            evaluate(&mut runtime, &variant),
            unsupported_selector,
            "{field}"
        );
    }
    runtime.env_mut().mode = 0;
    assert_eq!(
        evaluate(&mut runtime, &branch),
        Err(EvalError::UnsupportedConfig("STU_A77AC2AC".into()))
    );
    assert_eq!(evaluate(&mut runtime, &selector), unsupported_selector);
}

#[test]
fn target_tag_effects_restore_authored_tags_and_remaining_grants() {
    let (mut factory, spawn) = fixture_body_factory();
    let authored = 0x0d60_0000_0000_0042;
    let tag = 0x0d60_0000_0000_0422;
    factory.target_tags = Some(BTreeSet::from([authored]));
    let mut runtime_tmp = factory.start(spawn).unwrap();
    let mut world = runtime_tmp.script_world();
    let site = Site {
        entity: spawn.entity,
        instance: 1,
        graph: 42,
        node: Some(1),
    };
    let read = |world: &crate::room_script_world::RoomScriptWorld<'_>, tag| {
        world.has_target_tag(site, spawn.entity, tag)
    };
    let grant = TargetTagEffect {
        entity: spawn.entity,
        tag,
        present: true,
    };
    let suppress = TargetTagEffect {
        present: false,
        ..grant
    };
    let mask_authored = TargetTagEffect {
        tag: authored,
        ..suppress
    };

    assert_eq!(read(&world, authored), Some(true));
    assert!(world.set_target_tag_effect(site, mask_authored, true));
    assert_eq!(read(&world, authored), Some(false));
    assert!(world.set_target_tag_effect(site, mask_authored, false));
    assert_eq!(read(&world, authored), Some(true));

    assert_eq!(read(&world, tag), Some(false));
    for _ in 0..2 {
        assert!(world.set_target_tag_effect(site, grant, true));
    }
    assert_eq!(read(&world, tag), Some(true));
    for _ in 0..2 {
        assert!(world.set_target_tag_effect(site, suppress, true));
    }
    assert_eq!(read(&world, tag), Some(false));
    assert!(!world.set_target_tag_effect(site, grant, true));
    assert!(world.set_target_tag_effect(site, grant, false));
    assert!(world.set_target_tag_effect(site, suppress, false));
    assert_eq!(read(&world, tag), Some(false));
    assert!(world.set_target_tag_effect(site, suppress, false));
    assert_eq!(read(&world, tag), Some(true));
    assert!(world.set_target_tag_effect(site, grant, false));
    assert_eq!(read(&world, tag), Some(false));
    assert!(!world.set_target_tag_effect(site, grant, false));
}

#[test]
fn foreign_target_tags_read_the_frozen_body_generation() {
    use crate::{
        collision_cache::CollisionCache,
        contact_world::ContactWorld,
        game_combat::{PlayerBodyState, RoomSimulation},
        game_replication::BodyId,
        mover_settings::MoverSettings,
        script_graph::RoomSpatialNeeds,
    };

    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/actor-direct-target-tags-v1.json"
    ))
    .unwrap();
    let tags = contract["input"]["tags"].as_object().unwrap();
    let tag = |name: &str| parse_guid(tags[name].as_str().unwrap()).unwrap();

    let (factory, spawn) = fixture_body_factory();
    let other = OwnerBodySpawn {
        controller: spawn.controller + 0x100,
        entity: spawn.entity + 0x100,
        slot: spawn.slot + 1,
        ..spawn
    };
    let observer_site = Site {
        entity: spawn.entity,
        instance: 1,
        graph: 42,
        node: Some(1),
    };
    let target_site = Site {
        entity: other.entity,
        ..observer_site
    };
    let effect = |tag, present| TargetTagEffect {
        entity: other.entity,
        tag,
        present,
    };

    let mut observer = factory.start(spawn).unwrap();
    let mut target = factory.start(other).unwrap();
    target.tags_mods_mut().base_target_tags =
        Some(BTreeSet::from([tag("base"), tag("suppressed")]));
    assert!(target.script_world().set_target_tag_effect(
        target_site,
        effect(tag("grant"), true),
        true
    ));
    let suppression = effect(tag("suppressed"), false);
    assert!(
        target
            .script_world()
            .set_target_tag_effect(target_site, suppression, true)
    );

    let cache = CollisionCache {
        header: serde_json::from_value(serde_json::json!({
            "meshes": [], "hulls": 0, "models": 0, "placements": 0, "identifiers": []
        }))
        .unwrap(),
        meshes: vec![],
        hulls: vec![],
        models: vec![],
        placements: vec![],
    };
    let ground = Arc::new(CollisionScene::movement_probe(&cache, &BTreeSet::new()).unwrap());
    let contacts = Arc::new(ContactWorld::new(Vec::new()).unwrap());
    let mut room = RoomSimulation::new(Vec::new()).unwrap();
    room.enable_spatial_queries(false, ground, RoomSpatialNeeds::EntityTags);
    let body = |generation, runtime: PlayerBodyRuntime| {
        let mover = Mover::new(
            MoverSettings::default(),
            Arc::clone(&contacts),
            other.pose.position,
            0,
            MOVER_CATEGORY,
        )
        .unwrap();
        PlayerBodyState::new(
            BodyId {
                entity: other.entity,
                generation,
            },
            other.controller,
            other.slot,
            1,
            factory.hero,
            mover,
            Some(Box::new(runtime)),
            other.frame,
            None,
        )
    };
    let assert_tags = |observer: &mut PlayerBodyRuntime, generation: &str| {
        for name in tags.keys() {
            assert_eq!(
                observer
                    .script_world()
                    .has_target_tag(observer_site, other.entity, tag(name)),
                contract["expected"][generation][name.as_str()].as_bool(),
                "{generation}: {name}"
            );
        }
    };

    room.spawn_player_body(body(1, target)).unwrap();
    let first = room.capture_spatial_frame(other.frame).unwrap().unwrap();
    observer.set_spatial_frame(Arc::clone(&first));
    assert_tags(&mut observer, "first_generation");
    assert_eq!(
        observer
            .script_world()
            .has_target_tag(observer_site, other.entity + 1, tag("base")),
        None
    );

    let mut replacement = factory.start(other).unwrap();
    replacement.tags_mods_mut().base_target_tags = None;
    assert!(
        replacement
            .script_world()
            .set_target_tag_effect(target_site, suppression, true)
    );
    room.spawn_player_body(body(2, replacement)).unwrap();
    let next = room
        .capture_spatial_frame(other.frame + 1)
        .unwrap()
        .unwrap();
    assert_ne!(
        first.actor_identity(other.entity),
        next.actor_identity(other.entity)
    );
    assert_tags(&mut observer, "first_generation");
    observer.set_spatial_frame(next);
    assert_tags(&mut observer, "next_generation");
}

#[test]
fn target_tag_effects_keep_unknown_tags_and_replacement_independent() {
    let (factory, spawn) = fixture_body_factory();
    let tag = 0x0d60_0000_0000_0422;
    let site = Site {
        entity: spawn.entity,
        instance: 1,
        graph: 42,
        node: Some(1),
    };
    let read = |runtime: &mut PlayerBodyRuntime| {
        runtime
            .script_world()
            .has_target_tag(site, spawn.entity, tag)
    };
    let effect = TargetTagEffect {
        entity: spawn.entity,
        tag,
        present: true,
    };
    let mut runtime = factory.start(spawn).unwrap();
    assert_eq!(read(&mut runtime), None);
    let foreign = TargetTagEffect {
        entity: spawn.controller,
        ..effect
    };
    assert!(
        !runtime
            .script_world()
            .set_target_tag_effect(site, foreign, true)
    );
    assert!(
        runtime
            .script_world()
            .set_target_tag_effect(site, effect, true)
    );
    assert_eq!(read(&mut runtime), Some(true));
    assert_eq!(
        runtime
            .script_world()
            .has_target_tag(site, spawn.entity, tag + 1),
        None
    );

    let mut replacement = factory
        .start(OwnerBodySpawn {
            frame: spawn.frame + 1,
            ..spawn
        })
        .unwrap();
    assert_eq!(read(&mut replacement), None);
    assert!(
        runtime
            .script_world()
            .set_target_tag_effect(site, effect, false)
    );
    assert_eq!(read(&mut runtime), None);
}

#[test]
fn health_queries_read_the_authoritative_vitals() {
    use crate::script_expr::EvalError;
    use serde_json::json;

    let spawn = fixture_body_factory().1;
    let mut runtime = fixture_hitscan_factory(20.0).start(spawn).unwrap();
    let evaluate = |body: &mut PlayerBodyRuntime, config: &Json| {
        body.component.evaluate_state_config(
            1,
            0,
            config,
            &mut crate::room_script_world::RoomScriptWorld::new(&mut body.ecs, body.subject),
        )
    };
    let owner = json!({"$": "STU_B5A0CAF0"});
    let current = json!({"$": "STU_32E6E4D8", "m_entity": owner});
    let maximum = json!({"$": "STU_7D7D2470", "m_entity": owner});
    assert_eq!(evaluate(&mut runtime, &current), Ok(Value::Float(200.0)));
    assert_eq!(evaluate(&mut runtime, &maximum), Ok(Value::Float(200.0)));
    assert_eq!(
        runtime.receive_damage(
            75.0,
            crate::vitals::Death {
                time: 0.0,
                frame: spawn.frame,
                killer: spawn.entity + 1,
            },
            &crate::script_init::HitTags::EMPTY
        ),
        crate::vitals::Damage {
            dealt: 75.0,
            killed: false,
            ..Default::default()
        }
    );
    assert_eq!(evaluate(&mut runtime, &current), Ok(Value::Float(125.0)));
    assert_eq!(evaluate(&mut runtime, &maximum), Ok(Value::Float(200.0)));

    let target = json!({"$": "STUConfigVarDynamic", "m_identifier": 400, "m_60DB8F99": true});
    let current = json!({"$": "STU_32E6E4D8", "m_entity": target});
    for (entity, expected) in [
        (
            spawn.entity + 1,
            Err(EvalError::UnsupportedConfig("STU_32E6E4D8".into())),
        ),
        (0, Ok(Value::Float(0.0))),
    ] {
        runtime
            .component
            .set_entity_variable(
                400,
                Value::Entity(entity),
                &mut crate::room_script_world::RoomScriptWorld::new(
                    &mut runtime.ecs,
                    runtime.subject,
                ),
            )
            .unwrap();
        assert_eq!(evaluate(&mut runtime, &current), expected);
    }
}

#[test]
fn settled_player_pools_update_the_owner_health_projection() {
    use crate::{
        script_init::{HUD_HEALTH, HUD_MAX_HEALTH, OWNER_HEALTH},
        script_snapshot_wire::View,
        vitals::Death,
    };

    let contract: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/player-health-presentation-v1.json"
    ))
    .unwrap();
    let input = |key: &str| contract["input"][key].as_f64().unwrap();
    let expected = |key: &str| Value::Float(contract["expected"][key].as_f64().unwrap());
    let (factory, spawn) = fixture_body_factory();
    let mut body = factory.start(spawn).unwrap();
    let source = Death {
        time: 0.0,
        frame: spawn.frame,
        killer: spawn.entity + 1,
    };
    let assert_health = |body: &PlayerBodyRuntime, stage| {
        let snapshot = body.snapshot().unwrap();
        assert_eq!(
            snapshot.variables.get(&OWNER_HEALTH),
            Some(&expected(stage))
        );
        let owner = body.encoder().project(snapshot, View::Owner).unwrap();
        assert_eq!(
            owner.entity_variables().get(&HUD_HEALTH),
            Some(&expected(stage))
        );
        assert_eq!(
            owner.entity_variables().get(&HUD_MAX_HEALTH),
            Some(&expected("maximum"))
        );
    };

    assert_health(&body, "initial");
    assert_eq!(
        body.receive_damage(input("damage"), source, &crate::script_init::HitTags::EMPTY)
            .dealt,
        input("damage")
    );
    assert!(body.take_health_update().is_some());
    assert_health(&body, "after_damage");

    assert_eq!(body.heal(input("heal")), input("heal"));
    assert!(body.take_health_update().is_some());
    assert_health(&body, "after_heal");

    assert!(
        body.receive_damage(
            input("lethal_damage"),
            source,
            &crate::script_init::HitTags::EMPTY
        )
        .killed
    );
    assert!(body.take_health_update().is_some());
    assert_health(&body, "after_death");
    assert!(body.take_health_update().is_none());
}

#[test]
fn typed_health_queries_read_the_live_distribution_after_damage() {
    use crate::script_expr::EvalError;
    use serde_json::json;

    let (_, spawn) = fixture_body_factory();
    let mut factory = fixture_hitscan_factory(20.0);
    let mixed = HealthPools {
        health: 200.0,
        armour: 50.0,
        shields: 25.0,
    };
    let evaluate = |body: &mut PlayerBodyRuntime, config: &Json| {
        body.component.evaluate_state_config(
            1,
            0,
            config,
            &mut crate::room_script_world::RoomScriptWorld::new(&mut body.ecs, body.subject),
        )
    };
    let query = |class, kind| {
        json!({
            "$":class, "m_entity":{"$":"STU_B5A0CAF0"}, "m_7BE02F89":null,
            "m_7E8B666C":{"$":"STU_297E1A30","m_7E8B666C":kind,"m_EE729DCB":0}
        })
    };
    let current = "STU_783B4CF0";
    let maximum = "STU_68883EAC";
    let unsupported = |class: &str| Err(EvalError::UnsupportedConfig(class.into()));

    factory.pools = None;
    let mut unknown = factory.start(spawn).unwrap();
    assert_eq!(
        evaluate(&mut unknown, &query(current, 0)),
        unsupported(current)
    );
    factory.pools = Some(crate::game_pools::HealthPools {
        health: 200.0,
        armour: 0.0,
        shields: 0.0,
    });
    let mut single = factory.start(spawn).unwrap();
    let hit = crate::vitals::Death {
        time: 0.0,
        frame: spawn.frame,
        killer: spawn.entity + 1,
    };
    single.vitals_comp_mut().vitals.damage(75.0, hit);
    for (kind, amount) in [(0, 125.0), (1, 0.0), (2, 0.0)] {
        assert_eq!(
            evaluate(&mut single, &query(current, kind)),
            Ok(Value::Float(amount))
        );
    }

    factory.pools = Some(mixed);
    for id in [253, 1732, 1737] {
        factory.variables.insert(id, Value::Float(mixed.total()));
    }
    let mut body = factory.start(spawn).unwrap();
    for (kind, amount) in [(0, 200.0), (1, 50.0), (2, 25.0)] {
        for class in [current, maximum] {
            assert_eq!(
                evaluate(&mut body, &query(class, kind)),
                Ok(Value::Float(amount))
            );
        }
    }
    assert!(body.take_health_update().is_none());
    assert_eq!(body.vitals_comp_mut().vitals.damage(30.0, hit).dealt, 27.5);
    for (kind, amount) in [(0, 200.0), (1, 47.5), (2, 0.0)] {
        assert_eq!(
            evaluate(&mut body, &query(current, kind)),
            Ok(Value::Float(amount))
        );
    }
    assert_eq!(
        evaluate(&mut body, &query(maximum, 2)),
        Ok(Value::Float(25.0))
    );
    assert_eq!(
        body.take_health_update(),
        Some(body.vitals_comp().vitals.component())
    );
    assert!(body.take_health_update().is_none());
    assert!(body.vitals_comp_mut().vitals.damage(1000.0, hit).killed);
    for kind in [0, 1, 2] {
        assert_eq!(
            evaluate(&mut body, &query(current, kind)),
            Ok(Value::Float(0.0))
        );
    }
    let mut named = query(current, 0);
    named["m_7BE02F89"] = json!({"$":"STUConfigVarIdentifier","m_identifier":"0x01"});
    let mut foreign = query(current, 0);
    foreign["m_entity"] = json!({"$":"STU_F76C486C","m_D63CBEC2":{"$":"STU_B5A0CAF0"}});
    for config in [named, query(current, 3), foreign] {
        assert_eq!(evaluate(&mut single, &config), unsupported(current));
    }
}

#[test]
fn entity_relations_resolve_only_the_active_player_pair() {
    use crate::script_expr::EvalError;
    use serde_json::json;

    let (_, mut spawn) = fixture_body_factory();
    let factory = fixture_hitscan_factory(20.0);
    spawn.controller = 0xa012_3400;
    let replacement = OwnerBodySpawn {
        entity: 0xa012_7856,
        ..spawn
    };
    let mut first = factory.start(spawn).unwrap();
    let mut second = factory.start(replacement).unwrap();
    let target = json!({"$":"STUConfigVarDynamic","m_identifier":400,"m_60DB8F99":true});
    let owner = json!({"$":"STU_F76C486C","m_D63CBEC2":target,"m_EE729DCB":0});
    let possessor = json!({"$":"STU_F7262B36","m_801B298F":target});
    let primary_possessor = json!({"$":"STU_DB742151","m_entity":target});
    let body = json!({"$":"STU_0AC15F78","m_entity":target});
    let invalid_owner = json!({"$":"STU_F76C486C","m_D63CBEC2":target,"m_EE729DCB":1});
    let evaluate = |runtime: &mut PlayerBodyRuntime, config: &Json, target: Value| {
        runtime
            .component
            .set_entity_variable(
                400,
                target,
                &mut crate::room_script_world::RoomScriptWorld::new(
                    &mut runtime.ecs,
                    runtime.subject,
                ),
            )
            .unwrap();
        runtime.component.evaluate_state_config(
            1,
            0,
            config,
            &mut crate::room_script_world::RoomScriptWorld::new(&mut runtime.ecs, runtime.subject),
        )
    };
    let unsupported_owner = || Err(EvalError::UnsupportedConfig("STU_F76C486C".into()));
    let unsupported_body = || Err(EvalError::UnsupportedConfig("STU_0AC15F78".into()));
    assert_eq!(
        evaluate(&mut first, &owner, Value::Entity(spawn.entity)),
        Ok(Value::Entity(spawn.controller))
    );
    assert_eq!(
        evaluate(&mut first, &possessor, Value::Entity(spawn.entity)),
        Ok(Value::Entity(spawn.controller))
    );
    assert_eq!(
        evaluate(&mut first, &body, Value::Entity(spawn.controller)),
        Ok(Value::Entity(spawn.entity))
    );
    assert_eq!(
        evaluate(&mut second, &body, Value::Entity(spawn.controller)),
        Ok(Value::Entity(replacement.entity))
    );
    assert_eq!(
        evaluate(&mut second, &owner, Value::Entity(replacement.entity)),
        Ok(Value::Entity(spawn.controller))
    );
    assert_eq!(
        evaluate(&mut second, &possessor, Value::Entity(replacement.entity)),
        Ok(Value::Entity(spawn.controller))
    );
    for (runtime, entity) in [
        (&mut first, spawn.entity),
        (&mut second, replacement.entity),
    ] {
        assert_eq!(
            evaluate(runtime, &primary_possessor, Value::Entity(entity)),
            Ok(Value::Entity(spawn.controller))
        );
        assert_eq!(
            evaluate(runtime, &primary_possessor, Value::Entity(spawn.controller)),
            Ok(Value::Entity(spawn.controller))
        );
    }
    for entity in [spawn.entity, spawn.controller, 0] {
        assert_eq!(
            evaluate(&mut second, &owner, Value::Entity(entity)),
            unsupported_owner()
        );
    }
    assert_eq!(
        evaluate(&mut second, &body, Value::Entity(replacement.entity)),
        unsupported_body()
    );
    assert_eq!(
        evaluate(&mut second, &possessor, Value::Entity(spawn.entity)),
        Err(EvalError::UnsupportedConfig("STU_F7262B36".into()))
    );
    assert_eq!(
        evaluate(
            &mut second,
            &body,
            Value::Integer(i64::from(spawn.controller))
        ),
        unsupported_body()
    );
    assert_eq!(
        evaluate(
            &mut second,
            &invalid_owner,
            Value::Entity(replacement.entity)
        ),
        unsupported_owner()
    );
}

#[test]
fn body_factory_preparation_retains_distinct_startup_failures() {
    use crate::script_init::{Diagnostic, Issue};
    use crate::script_snapshot_wire::{SnapshotError, StateSite};
    use serde_json::json;

    const GRAPH: u32 = 91;
    const UNKNOWN_ACTION: &str = "SyntheticUnknownStartupAction";
    const PLAIN_STATE: &str = "STUStatescriptState";

    let (fixture, spawn) = fixture_body_factory();
    let hero = Hero {
        guid: 1,
        name: "Synthetic".into(),
        en_name: None,
        role: "Fixture".into(),
        body: 2,
    };
    let prepare = |class: &str, state, probe| {
        let (slot, states, plug) = if state {
            (Some(0), json!([1]), "m_beginPlug")
        } else {
            (None, json!([]), "m_inPlug")
        };
        let bundle = json!({
            "version":1, "missing":[],
            "graphs":[{
                "index":GRAPH, "items":2, "entries":[0], "states":states,
                "remote":[], "sync_vars":[], "containers":{}, "unknown_nodes":[], "fields":{},
                "header":{"m_nodesBitCount":2,"m_statesBitCount":2,
                    "m_remoteSyncNodesBitCount":2,"m_syncVarsBitCount":2},
                "nodes":[
                    {"pos":0,"rid":0,"uid":0,"remote":-1,"class":"STUStatescriptEntry",
                     "state":null,"server_only":false,"client_only":false,
                     "fields":{"m_outPlug":{"$":"Plug","links":[[1,plug]]}}},
                    {"pos":1,"rid":1,"uid":1,"remote":-1,"class":class,
                     "state":slot,"server_only":false,"client_only":false,
                     "fields":{"m_2BBEEAB8":state,"m_ADEB6E05":!state}}
                ]
            }],
            "bodies":{
                format!("0x{:016X}", hero.body):{
                    "hero":format!("0x{:016X}",hero.guid),"name":"Synthetic",
                    "graphs":[{"graph":GRAPH,"m_75408640":0}],"weapons":[]
                }
            }
        });
        let graphs = GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap();
        PlayerBodyFactory::prepare(
            Arc::new(graphs),
            Arc::clone(&fixture.codecs),
            3,
            &hero,
            Some(crate::game_pools::HealthPools {
                health: 200.0,
                armour: 0.0,
                shields: 0.0,
            }),
            false,
            (probe, OwnerBodySetup::default()),
        )
    };

    let Err(OwnerBodyPreparationError::Projection(SnapshotError::Incomplete {
        entity,
        diagnostics,
    })) = prepare(UNKNOWN_ACTION, false, spawn)
    else {
        panic!("unknown action must retain the initialization diagnostics");
    };
    assert_eq!(entity, spawn.entity);
    assert!(matches!(
        diagnostics.as_slice(),
        [Diagnostic {
            site: Site { graph: GRAPH, node: Some(1), .. },
            issue: Issue::UnsupportedAction(class),
            registration_rejected: false,
            server_only: false,
        }] if class == UNKNOWN_ACTION
    ));

    assert!(matches!(
        prepare(PLAIN_STATE, true, spawn),
        Err(OwnerBodyPreparationError::Projection(SnapshotError::UnsupportedState {
            site: StateSite { graph: GRAPH, state: 0, .. },
            class,
            ..
        })) if class == PLAIN_STATE
    ));

    assert!(matches!(
        prepare(PLAIN_STATE, true, OwnerBodySpawn { quanta: 0, ..spawn }),
        Err(OwnerBodyPreparationError::Start(
            OwnerBodyStartupError::Clock
        ))
    ));
}

#[test]
fn player_host_team_counts_are_available_before_body_start_and_refresh_afterward() {
    use serde_json::json;

    #[derive(serde::Deserialize)]
    struct Input {
        query_team: u8,
        invalid_team: u8,
        initial_teams: Vec<u8>,
        updated_teams: Vec<u8>,
        free_for_all_teams: Vec<u8>,
    }

    #[derive(serde::Deserialize)]
    struct Expected {
        initial: u32,
        updated: Option<u32>,
        empty: Option<u32>,
        without_snapshot: Option<u32>,
        invalid_team: Option<u32>,
        free_for_all_query_team: Option<u32>,
        free_for_all_pool: Option<u32>,
    }

    let fixture: Json = serde_json::from_str(include_str!(
        "../../../../../../fixtures/behavior/script-player-host-facts-v1.json"
    ))
    .unwrap();
    let input: Input =
        serde_json::from_value(fixture["input"]["team_member_counts"].clone()).unwrap();
    let expected: Expected =
        serde_json::from_value(fixture["expected"]["team_member_counts"].clone()).unwrap();

    const GRAPH: u32 = 731;
    const COUNT_VAR: u32 = 36;
    let bundle = json!({
        "version": 1, "missing": [], "bodies": {},
        "graphs": [{
            "index": GRAPH, "items": 2, "entries": [0], "states": [], "remote": [],
            "sync_vars": [], "containers": {}, "unknown_nodes": [], "fields": {},
            "header": {"m_nodesBitCount": 2, "m_statesBitCount": 2,
                "m_remoteSyncNodesBitCount": 2, "m_syncVarsBitCount": 2},
            "nodes": [
                {"pos": 0, "rid": 0, "uid": 0, "remote": -1, "class": "STUStatescriptEntry",
                    "state": null, "server_only": false, "client_only": false,
                    "fields": {"m_outPlug": {"$": "Plug", "links": [[1, "m_inPlug"]]}}},
                {"pos": 1, "rid": 1, "uid": 1, "remote": -1, "class": "STUStatescriptActionSetVar",
                    "state": null, "server_only": false, "client_only": false,
                    "fields": {"m_ADEB6E05": true,
                        "m_out_Var": {"$": "STUConfigVarDynamic", "m_identifier": COUNT_VAR,
                            "m_60DB8F99": true},
                        "m_value": {"$": "STU_D289FA32", "m_team": input.query_team}}}
            ]
        }]
    });
    let (mut factory, spawn) = fixture_body_factory();
    factory.graphs =
        Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap());
    factory.roots = vec![Root::new(1, GRAPH)];

    let mut runtime = factory
        .start_with_setup(
            spawn,
            OwnerBodySetup {
                team_member_counts: Some(TeamMemberCounts::from_teams(false, input.initial_teams)),
                ..Default::default()
            },
        )
        .unwrap();
    let snapshot = runtime.snapshot().unwrap();
    assert!(
        snapshot.initialization_complete(),
        "{:?}",
        snapshot.diagnostics
    );
    assert_eq!(
        snapshot.variables.get(&COUNT_VAR),
        Some(&Value::Integer(i64::from(expected.initial)))
    );
    assert_eq!(
        runtime.script_world().team_members(input.invalid_team),
        expected.invalid_team
    );

    runtime.set_team_member_counts(TeamMemberCounts::from_teams(false, input.updated_teams));
    assert_eq!(
        runtime.script_world().team_members(input.query_team),
        expected.updated
    );
    runtime.set_team_member_counts(TeamMemberCounts::from_teams(false, []));
    assert_eq!(
        runtime.script_world().team_members(input.query_team),
        expected.empty
    );
    runtime.set_team_member_counts(TeamMemberCounts::from_teams(true, input.free_for_all_teams));
    assert_eq!(
        runtime.script_world().team_members(input.query_team),
        expected.free_for_all_query_team
    );
    assert_eq!(
        runtime.script_world().team_members(4),
        expected.free_for_all_pool
    );

    let mut without_snapshot = fixture_body_factory().0.start(spawn).unwrap();
    assert_eq!(
        without_snapshot
            .script_world()
            .team_members(input.query_team),
        expected.without_snapshot
    );
}

#[test]
fn owner_startup_evaluates_owned_entity_count_without_an_ai_controller() {
    use serde_json::json;

    const DESTINATION: u32 = 812;
    let (mut factory, spawn) = fixture_body_factory();
    let bundle = json!({
        "version": 1, "missing": [], "bodies": {}, "graphs": [{
            "index": 87, "items": 2, "entries": [0], "states": [], "remote": [],
            "sync_vars": [], "containers": {}, "unknown_nodes": [], "fields": {},
            "header": {"m_nodesBitCount": 2, "m_statesBitCount": 2,
                "m_remoteSyncNodesBitCount": 2, "m_syncVarsBitCount": 2},
            "nodes": [
                {"pos": 0, "rid": 0, "uid": 0, "remote": -1, "class": "STUStatescriptEntry",
                    "state": null, "server_only": false, "client_only": false,
                    "fields": {"m_outPlug": {"$": "Plug", "links": [[1, "m_inPlug"]]}}},
                {"pos": 1, "rid": 1, "uid": 1, "remote": -1, "class": "STUStatescriptActionSetVar",
                    "state": null, "server_only": false, "client_only": false,
                    "fields": {"m_ADEB6E05": true,
                        "m_out_Var": {"$": "STUConfigVarDynamic", "m_identifier": DESTINATION,
                            "m_60DB8F99": true},
                        "m_value": {"$": "STU_967463AB",
                            "m_92D12BE6": {"$": "STU_DB742151",
                                "m_entity": {"$": "STU_B5A0CAF0"}},
                            "m_C8655030": {"$": "STU_8556841E",
                                "m_entityDef": "0x040000000000FA32"}}}}
            ]
        }]
    });
    factory.graphs =
        Arc::new(GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap());
    factory.roots = vec![Root::new(1, 87)];

    let runtime = factory.start(spawn).unwrap();
    let snapshot = runtime.snapshot().unwrap();
    assert!(
        snapshot.initialization_complete(),
        "{:?}",
        snapshot.diagnostics
    );
    // The owner has no registered deployments before its first room sample.
    assert_eq!(snapshot.variables[&DESTINATION], Value::Integer(0));
}
