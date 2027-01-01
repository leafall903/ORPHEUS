use std::sync::Arc;

use serde_json::Value as Json;

use super::lifecycle::PlayerBodyRuntime;
use crate::{
    commands::Command,
    game_combat::{ObservedShot, PosedBioticField, PosedHitscan, PosedProjectile, PosedShot},
    game_hitscan::{HitDefinition, aim_direction},
    game_projectiles::{ImpactSpawn, authored_number, local_prediction, predicted_sync},
    game_replication::OwnerBodyRuntime,
    mover::Mover,
    projectile_flight::{
        ProjectileBallistics, authored_gravity, posed_projectile_direction, posed_projectile_origin,
    },
    script_expr::to_float,
    script_init::ReportedShot,
    script_snapshot_wire::{ProjectedSnapshot, View},
    script_wire::Value,
    weapon_spread::for_each_authored_hitscan_direction,
};

impl PlayerBodyRuntime {
    /// Freeze the observer effect independently of the room's projectile flight.
    fn observer_projectile(
        &self,
        cached: &mut Option<Option<ProjectedSnapshot>>,
        report: ReportedShot,
        ballistics: &ProjectileBallistics,
        origin: [f64; 3],
        direction: [f64; 3],
        skip_owner: bool,
    ) -> Option<Arc<ObservedShot>> {
        let snapshot = cached
            .get_or_insert_with(|| {
                self.encoder()
                    .project(self.component.snapshot()?, View::Observer)
                    .ok()
            })
            .as_ref()?;
        let shot = report.event;
        let mut volley = snapshot.freeze_volley_with_states(
            shot,
            report.presentation,
            &report.presentation_states,
        )?;
        let captured = if let Some(context) = &report.owner_presentation {
            self.encoder()
                .capture_owner_volley_at_shot(self.component.snapshot()?, context, &mut volley)
                .unwrap_or(false)
        } else {
            self.encoder()
                .project(self.component.snapshot()?, View::Owner)
                .ok()
                .is_some_and(|owner| owner.capture_owner_volley(&mut volley))
        };
        if !captured {
            // Best-effort H1 capture; observer-only tests may omit H1 stack providers.
        }
        Some(Arc::new(
            ObservedShot::new(
                volley,
                ballistics.definition?,
                origin,
                direction,
                shot.frame,
                ballistics.lifetime,
            )
            .with_skip_owner(skip_owner),
        ))
    }

    pub(super) fn take_posed_shots(
        &mut self,
        command: Option<Command>,
        mover: &Mover,
    ) -> Vec<PosedShot> {
        let shots = self.component.take_reported_shots().unwrap_or_default();
        #[cfg(feature = "inspector")]
        if !shots.is_empty() && crate::owner_trace::enabled() {
            let pose_frame = command.map(|command| command.frame);
            for report in &shots {
                let shot = report.event;
                crate::owner_trace::record(format_args!(
                    "owner-volley vm-shot body={:08x} shot_frame={} pose_frame={pose_frame:?} instance={} state={} counter={} start_ms={} ordinal={}",
                    shot.entity,
                    shot.frame,
                    shot.instance,
                    shot.raw_state,
                    shot.activation,
                    shot.activation_ms,
                    shot.ordinal
                ));
            }
        }
        let Some(command) = command else {
            return Vec::new();
        };
        let [x, y, z] = mover.pose().position;
        let origin = [
            x,
            y + mover.eye_height() + f64::from(mover.spring_offset()),
            z,
        ];
        self.pose_mut().eye_position = Some(origin);
        let mut posed = Vec::with_capacity(shots.len());
        let mut projected_observer = None;
        let mut pose = |report: ReportedShot| -> Option<()> {
            let shot = report.event;
            let node = self.component.shot_node(&shot)?;
            let graphs_ref = Arc::clone(&self.env().graphs);
            let status_scripts_ref = Arc::clone(&self.env().status_scripts);
            let env_mode = self.env().mode;
            let default_critical = graphs_ref
                .entity_critical_multiplier(self.subject_comp().body_definition)
                .unwrap_or(1.0);
            let mut evaluate = |config: &Json| {
                self.component.evaluate_shot_config(
                    &shot,
                    config,
                    &mut crate::room_script_world::RoomScriptWorld::new(
                        &mut self.ecs,
                        self.subject,
                    ),
                )
            };
            let impact_spawn = ImpactSpawn::from_volley(node, &mut evaluate).ok().flatten();
            let mine = impact_spawn.and_then(|spawn| spawn.scripted_handoff(&graphs_ref));
            if let Some(spawn) = impact_spawn.filter(|s| {
                s.on_spawn_graph.is_none()
                    && s.definition == crate::game_combat::BIOTIC_FIELD_ENTITY
            }) {
                if let Some(Value::Asset(canister)) = node
                    .field("m_projectileEntity.m_entityDef")
                    .and_then(|config| evaluate(config).ok())
                {
                    if self.leases.entity(canister, shot.frame, 0).is_some() {
                        posed.push(PosedShot::BioticField(PosedBioticField {
                            shot,
                            feet: [x, y, z],
                            canister,
                            definition: spawn.definition,
                        }));
                        return Some(());
                    }
                }
            }
            let speed = node.field("m_projectileSpeed").unwrap_or(&Json::Null);
            if !speed.is_null() && to_float(&evaluate(speed).ok()?) != 0.0 {
                let origin = posed_projectile_origin(
                    node,
                    mover.pose().position,
                    mover.pose().yaw,
                    origin,
                    &mut evaluate,
                );
                let gravity = authored_gravity(&node.fields, &mut evaluate).ok()?;
                let count =
                    authored_number(node.field("m_numProjectilesPerShot"), 1.0, &mut evaluate)
                        .ok()?;
                if !count.is_finite() || count < 1.0 || count > 32.0 {
                    return None;
                }
                let mut ballistics = ProjectileBallistics::from_authored_with_critical(
                    node,
                    default_critical,
                    &mut evaluate,
                )
                .ok()??;
                if mine.is_some() {
                    // The handoff model never rebounds: first contact with the
                    // solid world is its deploy, like the accepted reference.
                    ballistics.terrain_rebound = None;
                }
                let direct_policy = node
                    .field(crate::schema::fields::VOLLEY_DIRECT_HIT)
                    .map(crate::game_hitscan::HitTargetPolicy::from_authored);
                let blast_policy = node
                    .field(crate::schema::fields::VOLLEY_BLAST_HIT)
                    .map(crate::game_hitscan::HitTargetPolicy::from_authored);
                let has_direct_status = crate::schema::node_field_chain(
                    node,
                    &[
                        crate::schema::fields::VOLLEY_DIRECT_HIT,
                        crate::schema::fields::DAMAGE_MODIFIER_BLOCK,
                    ],
                )
                .is_some_and(|v| !v.is_null());
                let target_policy = match (
                    direct_policy.filter(|policy| {
                        ballistics.direct.is_some_and(|h| h.amount > 0.0)
                            || has_direct_status
                            || policy.status_effect.is_some()
                    }),
                    blast_policy.filter(|_| {
                        ballistics
                            .blast
                            .as_ref()
                            .is_some_and(|b| b.hit.amount > 0.0 || b.knockback.is_some())
                    }),
                ) {
                    (Some(d), Some(b)) => d.union(b),
                    (Some(d), None) => d,
                    (None, Some(b)) => b,
                    (None, None) => crate::game_hitscan::HitTargetPolicy::default(),
                };
                let piercing = crate::schema::node_field_chain(
                    node,
                    &[
                        crate::schema::fields::VOLLEY_DIRECT_HIT,
                        crate::schema::fields::DIRECT_HIT_SECONDARY,
                    ],
                )
                .filter(|v| !v.is_null())
                .and_then(|v| evaluate(v).ok())
                .is_some_and(|v| crate::script_expr::truthy(&v))
                    && ballistics
                        .blast
                        .as_ref()
                        .is_none_or(|b| b.hit.amount <= 0.0 && b.knockback.is_none());
                let post_bounce_fuse = node
                    .field(crate::schema::fields::VOLLEY_POST_BOUNCE_FUSE)
                    .filter(|v| !v.is_null())
                    .and_then(|v| evaluate(v).ok())
                    .map(|v| to_float(&v))
                    .filter(|v| v.is_finite() && *v > 0.0);
                let sticky_delay = if crate::schema::node_field_chain(
                    node,
                    &[
                        crate::schema::fields::VOLLEY_SECONDARY_CONFIG,
                        crate::schema::fields::VOLLEY_SECONDARY_PARAM_A,
                    ],
                )
                .filter(|v| !v.is_null())
                .and_then(|v| evaluate(v).ok())
                .is_some_and(|v| crate::script_expr::truthy(&v))
                {
                    Some(1.0)
                } else if crate::schema::node_field_chain(
                    node,
                    &[
                        crate::schema::fields::VOLLEY_SECONDARY_CONFIG,
                        crate::schema::fields::VOLLEY_SECONDARY_PARAM_B,
                    ],
                )
                .filter(|v| !v.is_null())
                .and_then(|v| evaluate(v).ok())
                .is_some_and(|v| crate::script_expr::truthy(&v))
                {
                    crate::schema::node_field_chain(
                        node,
                        &[
                            crate::schema::fields::VOLLEY_BLAST_HIT,
                            crate::schema::fields::BLAST_HIT_PARAM,
                        ],
                    )
                    .filter(|v| !v.is_null())
                    .and_then(|v| evaluate(v).ok())
                    .map(|v| to_float(&v))
                    .filter(|v| v.is_finite() && *v > 0.0)
                } else {
                    None
                };
                let persist_entity = crate::schema::node_field_chain(
                    node,
                    &[
                        crate::schema::fields::VOLLEY_SECONDARY_CONFIG,
                        crate::schema::fields::VOLLEY_SECONDARY_PARAM_C,
                    ],
                )
                .filter(|v| !v.is_null())
                .and_then(|v| evaluate(v).ok())
                .is_some_and(|v| crate::script_expr::truthy(&v));
                // Some shot configs store a literal status asset in the
                // modifier block. Keep the policy's decoded asset when the
                // block itself has no evaluable expression.
                let mut effect =
                    |field: &str, policy: Option<crate::game_hitscan::HitTargetPolicy>| {
                        crate::schema::node_field_chain(
                            node,
                            &[
                                field,
                                "m_modifyHealth",
                                crate::schema::fields::DAMAGE_MODIFIER_BLOCK,
                            ],
                        )
                        .filter(|v| !v.is_null())
                        .and_then(|v| evaluate(v).ok())
                        .and_then(|v| match v {
                            Value::Asset(guid) if guid != 0 => Some(guid),
                            _ => None,
                        })
                        .or_else(|| policy?.status_effect)
                    };
                let direct_effect = effect(crate::schema::fields::VOLLEY_DIRECT_HIT, direct_policy);
                let blast_effect = effect(crate::schema::fields::VOLLEY_BLAST_HIT, blast_policy);
                let direct_knockback = crate::schema::node_field_chain(
                    node,
                    &[crate::schema::fields::VOLLEY_DIRECT_HIT, "m_modifyHealth"],
                )
                .and_then(|mh| crate::script_init::Knockback::from_authored(mh, &mut evaluate));
                // If the volley specifies a persistent projectile entity (`m_147777B3 = true`)
                // without an explicit `m_49CBA3BC` impact spawn (e.g. Concussion Mine,
                // Dynamite, Translocator, Sentry Turret, Pulse Bomb), promote its authored
                // entity definition and primary graph from the retail entity catalog.
                let impact_spawn = impact_spawn.or_else(|| {
                    if !persist_entity || sticky_delay.is_some() {
                        return None;
                    }
                    let definition = ballistics.definition?;
                    let on_spawn_graph = graphs_ref.entity_body(definition).and_then(|b| {
                        b.graphs
                            .iter()
                            .filter_map(|binding| binding.graph)
                            .find(|&g| !graphs_ref.is_shared_hero_base_graph(g))
                            .map(|idx| 0x0580_0000_0000_0000 | u64::from(idx))
                    });
                    Some(ImpactSpawn {
                        definition,
                        on_spawn_graph,
                    })
                });
                if persist_entity && sticky_delay.is_none() {
                    ballistics.blast = None;
                }
                if ballistics.direct.is_some_and(|hit| hit.amount < 0.0)
                    || ballistics
                        .blast
                        .as_ref()
                        .is_some_and(|blast| blast.hit.amount < 0.0)
                {
                    return None;
                }
                if impact_spawn.is_none()
                    && ballistics.definition.is_none()
                    && !ballistics.direct.is_some_and(|hit| hit.amount > 0.0)
                    && !ballistics
                        .blast
                        .as_ref()
                        .is_some_and(|blast| blast.hit.amount > 0.0 || blast.knockback.is_some())
                {
                    return None;
                }
                // Rebounding flights still use their advertised prediction lease.
                // Sending an observed launch too gives the caster a second body.
                let predicted = node.is_networked()
                    && local_prediction(node)
                    && predicted_sync(node, &mut evaluate).ok()?
                    && count == 1.0
                    && ballistics
                        .definition
                        .is_some_and(|def| self.leases.entity(def, shot.frame, 0).is_some());
                let stun = blast_effect.or(direct_effect).and_then(|effect_guid| {
                    let wrapper_graph = status_scripts_ref.graph_for(effect_guid)?;
                    let secs = crate::game_combat::extract_wrapper_stun_seconds(
                        &graphs_ref,
                        env_mode,
                        wrapper_graph,
                    )?;
                    crate::game_combat::Stun::from_seconds(secs)
                });
                // Suppress only a projectile admitted to the owner's native
                // lease. A local-prediction flag alone can still select a
                // server-only burst, which needs native entities for its owner.
                let skip_owner = predicted;
                // Prediction owns the shooter's leased entity. Every other
                // viewer still needs a frozen volley and a native launch.
                let can_present_volley = node.is_networked()
                    && ballistics.definition.is_some()
                    && ballistics.speed.is_finite()
                    && ballistics.speed > 0.0
                    && ballistics.lifetime.is_finite()
                    && ballistics.lifetime > 0.0;
                if count == 1.0 {
                    let direction =
                        posed_projectile_direction(node, aim_direction(&command), &mut evaluate)?;
                    let default_critical = ballistics.direct.map_or(1.0, |hit| hit.critical);
                    let expiry_volley = node
                        .field(crate::schema::fields::VOLLEY_EXPIRY_TRANSITION)
                        .and_then(|transition| {
                            crate::script_enemy::projectile_expiry_pattern(
                                transition,
                                direction,
                                &shot,
                                node.pos,
                                default_critical,
                                &mut evaluate,
                            )
                        });
                    let presentation = if can_present_volley {
                        self.observer_projectile(
                            &mut projected_observer,
                            report,
                            &ballistics,
                            origin,
                            direction,
                            skip_owner,
                        )
                    } else {
                        None
                    };
                    let hit_effect = stun.map(|_| crate::script_init::Site {
                        entity: shot.entity,
                        instance: shot.instance,
                        graph: shot.graph,
                        node: Some(node.pos),
                    });
                    posed.push(PosedShot::Projectile(Box::new(PosedProjectile {
                        expiry_volley,
                        stun,
                        hit_effect,
                        shot,
                        ballistics,
                        origin,
                        direction,
                        gravity,
                        predicted,
                        target_policy,
                        piercing,
                        impact_spawn,
                        mine,
                        post_bounce_fuse,
                        sticky_delay,
                        direct_effect,
                        blast_effect,
                        direct_knockback,
                        presentation,
                    })));
                } else {
                    if !node
                        .field(crate::schema::fields::VOLLEY_LAUNCH_PATTERN)
                        .is_some_and(Json::is_object)
                    {
                        return None;
                    }
                    let base_dir =
                        posed_projectile_direction(node, aim_direction(&command), &mut evaluate)
                            .unwrap_or_else(|| aim_direction(&command));
                    let mut directions = Vec::new();
                    for_each_authored_hitscan_direction(
                        node,
                        &report,
                        base_dir,
                        &mut evaluate,
                        |direction| directions.push(direction),
                    );
                    let default_critical = ballistics.direct.map_or(1.0, |hit| hit.critical);
                    let directions: Vec<_> = directions
                        .into_iter()
                        .map(|direction| {
                            let expiry_volley = node
                                .field(crate::schema::fields::VOLLEY_EXPIRY_TRANSITION)
                                .and_then(|transition| {
                                    crate::script_enemy::projectile_expiry_pattern(
                                        transition,
                                        direction,
                                        &shot,
                                        node.pos,
                                        default_critical,
                                        &mut evaluate,
                                    )
                                });
                            (direction, expiry_volley)
                        })
                        .collect();
                    let presentation = if can_present_volley {
                        self.observer_projectile(
                            &mut projected_observer,
                            report,
                            &ballistics,
                            origin,
                            aim_direction(&command),
                            skip_owner,
                        )
                    } else {
                        None
                    };
                    let hit_effect = stun.map(|_| crate::script_init::Site {
                        entity: shot.entity,
                        instance: shot.instance,
                        graph: shot.graph,
                        node: Some(node.pos),
                    });
                    for (direction, expiry_volley) in directions {
                        posed.push(PosedShot::Projectile(Box::new(PosedProjectile {
                            expiry_volley,
                            stun,
                            hit_effect,
                            shot,
                            ballistics: ballistics.clone(),
                            origin,
                            direction,
                            gravity,
                            predicted: false,
                            target_policy,
                            piercing,
                            impact_spawn,
                            mine,
                            post_bounce_fuse,
                            sticky_delay,
                            direct_effect,
                            blast_effect,
                            direct_knockback: direct_knockback.clone(),
                            presentation: presentation.clone(),
                        })));
                    }
                }
                return Some(());
            }
            let hit_config = node.field(crate::schema::fields::VOLLEY_DIRECT_HIT)?;
            let hit = HitDefinition::from_authored_with_critical(
                hit_config,
                default_critical,
                &mut evaluate,
            )
            .ok()??;
            if hit.amount <= 0.0 {
                return None;
            }
            let hit_policy = crate::game_hitscan::HitTargetPolicy::from_authored(hit_config);
            let knockback = hit_config
                .get("m_modifyHealth")
                .and_then(|mh| crate::script_init::Knockback::from_authored(mh, &mut evaluate));
            let reach = node
                .field(crate::schema::fields::WEAPON_REACH)
                .unwrap_or(&Json::Null);
            let reach = if reach.is_null() {
                0.0
            } else {
                to_float(&evaluate(reach).ok()?)
            };
            let mut push_hitscan = |direction| {
                let shot_box = Box::new(PosedHitscan {
                    source: shot.entity,
                    origin,
                    direction,
                    command,
                    shot_frame: shot.frame,
                    reach,
                    hit,
                    knockback: knockback.clone(),
                });
                if hit_policy.affects_allies
                    || hit_policy.healing
                    || hit_policy.status_effect.is_some()
                {
                    posed.push(PosedShot::AllyHitscan(shot_box, hit_policy));
                } else {
                    posed.push(PosedShot::Hitscan(shot_box));
                }
            };
            if let Some(axis_cfg) = crate::schema::node_field_chain(
                node,
                &[
                    crate::schema::fields::VOLLEY_LAUNCH_PATTERN,
                    crate::schema::fields::SPREAD_RING_PARAM_E,
                ],
            )
            .filter(|v| !v.is_null())
            {
                match evaluate(axis_cfg) {
                    Ok(Value::Vector(axis)) if axis.iter().all(|c| c.is_finite()) => {
                        let len = crate::static_ray::norm(axis);
                        if len > 1e-6 {
                            push_hitscan(axis.map(|c| c / len));
                        } else {
                            for_each_authored_hitscan_direction(
                                node,
                                &report,
                                aim_direction(&command),
                                &mut evaluate,
                                push_hitscan,
                            );
                        }
                    }
                    Ok(Value::Null) => {
                        for_each_authored_hitscan_direction(
                            node,
                            &report,
                            aim_direction(&command),
                            &mut evaluate,
                            push_hitscan,
                        );
                    }
                    Ok(_) => return None,
                    Err(err) => {
                        orpheus_core::log_warn!(
                            "weapon_volley",
                            "failed to evaluate hitscan spread pattern: {err}"
                        );
                        return None;
                    }
                }
            } else {
                for_each_authored_hitscan_direction(
                    node,
                    &report,
                    aim_direction(&command),
                    &mut evaluate,
                    push_hitscan,
                );
            }
            Some(())
        };
        for report in shots {
            pose(report);
        }
        posed
    }
}
