//! Bot and player input-override action execution and continuous reevaluation for `WorkshopVm`.

use crate::{
    ast::{WorkshopAction, WorkshopExpr},
    control_flow::resolve_direction,
    vm::{
        EvalContext, WorkshopEffect, WorkshopValue, WorkshopVm, WorkshopWorldSnapshot,
        workshop_button_mask,
    },
};

#[derive(Clone, Debug)]
pub(crate) struct ActiveFacing {
    direction: WorkshopExpr,
    turn_rate: WorkshopExpr,
    to_player: bool,
    reeval_direction: bool,
    reeval_turn_rate: bool,
    cached_direction: [f64; 3],
    cached_turn_rate: f64,
    pub(crate) event_player: Option<u32>,
}

#[derive(Clone, Debug)]
pub(crate) struct ActiveThrottle {
    direction: WorkshopExpr,
    magnitude: WorkshopExpr,
    to_player: bool,
    add_to_existing: bool,
    reeval_direction: bool,
    reeval_magnitude: bool,
    pub(crate) cached_direction: [f64; 3],
    pub(crate) cached_magnitude: f64,
    pub(crate) event_player: Option<u32>,
}

fn is_evaluate_once(expr: &WorkshopExpr) -> bool {
    matches!(expr, WorkshopExpr::Call { name, .. } if name == "evaluate once")
}

impl WorkshopVm {
    pub(crate) fn try_step_bot_control(
        &mut self,
        action: &WorkshopAction,
        ctx: &EvalContext<'_>,
        effects: &mut Vec<WorkshopEffect>,
    ) -> bool {
        match action {
            WorkshopAction::PressButton { target, button } => {
                let entities = self.eval_expr(target, ctx).as_entities();
                let btn = self.expr_label_or_eval(Some(button), ctx);
                let mask = workshop_button_mask(&btn);
                if mask != 0 {
                    for entity in entities {
                        effects.push(WorkshopEffect::PressButton {
                            entity,
                            button_mask: mask,
                        });
                    }
                }
                true
            }
            WorkshopAction::StartHoldingButton { target, button } => {
                let entities = self.eval_expr(target, ctx).as_entities();
                let btn = self.expr_label_or_eval(Some(button), ctx);
                let mask = workshop_button_mask(&btn);
                if mask != 0 {
                    for entity in entities {
                        effects.push(WorkshopEffect::StartHoldingButton {
                            entity,
                            button_mask: mask,
                        });
                    }
                }
                true
            }
            WorkshopAction::StopHoldingButton { target, button } => {
                let entities = self.eval_expr(target, ctx).as_entities();
                let btn = self.expr_label_or_eval(Some(button), ctx);
                let mask = workshop_button_mask(&btn);
                if mask != 0 {
                    for entity in entities {
                        effects.push(WorkshopEffect::StopHoldingButton {
                            entity,
                            button_mask: mask,
                        });
                    }
                }
                true
            }
            WorkshopAction::StartFacing {
                target,
                direction,
                turn_rate,
                to_player,
                reevaluate,
            } => {
                let entities = self.eval_expr(target, ctx).as_entities();
                let dir = resolve_direction(&self.eval_expr(direction, ctx));
                let rate = self.eval_expr(turn_rate, ctx).as_f64().max(0.0);
                let reeval_direction = *reevaluate && !is_evaluate_once(direction);
                let reeval_turn_rate = *reevaluate && !is_evaluate_once(turn_rate);
                for entity in entities {
                    self.active_facings.insert(
                        entity,
                        ActiveFacing {
                            direction: direction.clone(),
                            turn_rate: turn_rate.clone(),
                            to_player: *to_player,
                            reeval_direction,
                            reeval_turn_rate,
                            cached_direction: dir,
                            cached_turn_rate: rate,
                            event_player: ctx.event_player,
                        },
                    );
                    effects.push(WorkshopEffect::SetFacingControl {
                        entity,
                        direction: dir,
                        turn_rate: rate,
                        to_player: *to_player,
                    });
                }
                true
            }
            WorkshopAction::SetFacing {
                target,
                direction,
                to_player,
            } => {
                let entities = self.eval_expr(target, ctx).as_entities();
                let direction = resolve_direction(&self.eval_expr(direction, ctx));
                for entity in entities {
                    effects.push(WorkshopEffect::SetFacing {
                        entity,
                        direction,
                        to_player: *to_player,
                    });
                }
                true
            }
            WorkshopAction::StopFacing { target } => {
                let entities = self.eval_expr(target, ctx).as_entities();
                for entity in entities {
                    self.active_facings.remove(&entity);
                    effects.push(WorkshopEffect::StopFacingControl { entity });
                }
                true
            }
            WorkshopAction::StartThrottleInDirection {
                target,
                direction,
                magnitude,
                to_player,
                add_to_existing,
                reevaluate,
            } => {
                let entities = self.eval_expr(target, ctx).as_entities();
                let dir = resolve_direction(&self.eval_expr(direction, ctx));
                let mag = self.eval_expr(magnitude, ctx).as_f64().clamp(0.0, 1.0);
                let reeval_direction = *reevaluate && !is_evaluate_once(direction);
                let reeval_magnitude = *reevaluate && !is_evaluate_once(magnitude);
                for entity in entities {
                    self.active_throttles.insert(
                        entity,
                        ActiveThrottle {
                            direction: direction.clone(),
                            magnitude: magnitude.clone(),
                            to_player: *to_player,
                            add_to_existing: *add_to_existing,
                            reeval_direction,
                            reeval_magnitude,
                            cached_direction: dir,
                            cached_magnitude: mag,
                            event_player: ctx.event_player,
                        },
                    );
                    effects.push(WorkshopEffect::SetThrottleControl {
                        entity,
                        direction: dir,
                        magnitude: mag,
                        to_player: *to_player,
                        add_to_existing: *add_to_existing,
                    });
                }
                true
            }
            WorkshopAction::StopThrottleInDirection { target } => {
                let entities = self.eval_expr(target, ctx).as_entities();
                for entity in entities {
                    self.active_throttles.remove(&entity);
                    effects.push(WorkshopEffect::StopThrottleControl { entity });
                }
                true
            }
            WorkshopAction::SetPlayerHealth { target, amount } => {
                let entities = self.eval_expr(target, ctx).as_entities();
                let hp = self.eval_expr(amount, ctx).as_f64().max(0.0);
                for entity in entities {
                    effects.push(WorkshopEffect::SetPlayerHealth { entity, amount: hp });
                }
                true
            }
            WorkshopAction::SetRespawnMaxTime { target, seconds } => {
                let entities = self.eval_expr(target, ctx).as_entities();
                let seconds = self.eval_expr(seconds, ctx).as_f64().max(0.0);
                for entity in entities {
                    effects.push(WorkshopEffect::SetRespawnMaxTime { entity, seconds });
                }
                true
            }
            WorkshopAction::SetAllowedHeroes { target, heroes } => {
                let entities = self.eval_expr(target, ctx).as_entities();
                let heroes = heroes
                    .as_ref()
                    .map(|heroes| match self.eval_expr(heroes, ctx) {
                        WorkshopValue::Array(items) => items
                            .into_iter()
                            .filter_map(|item| match item {
                                WorkshopValue::String(name) => Some(name),
                                _ => None,
                            })
                            .collect(),
                        WorkshopValue::String(name) => vec![name],
                        _ => Vec::new(),
                    });
                for entity in entities {
                    effects.push(WorkshopEffect::SetAllowedHeroes {
                        entity,
                        heroes: heroes.clone(),
                    });
                }
                true
            }
            WorkshopAction::SetDamageDealt { target, percent } => {
                let entities = self.eval_expr(target, ctx).as_entities();
                let pct = self.eval_expr(percent, ctx).as_f64().max(0.0);
                for entity in entities {
                    effects.push(WorkshopEffect::SetDamageDealtPercent {
                        entity,
                        percent: pct,
                    });
                }
                true
            }
            WorkshopAction::SetDamageReceived { target, percent } => {
                let entities = self.eval_expr(target, ctx).as_entities();
                let pct = self.eval_expr(percent, ctx).as_f64().max(0.0);
                for entity in entities {
                    effects.push(WorkshopEffect::SetDamageReceivedPercent {
                        entity,
                        percent: pct,
                    });
                }
                true
            }
            WorkshopAction::SetAmmo { target, clip, ammo } => {
                let entities = self.eval_expr(target, ctx).as_entities();
                let clip_idx = self.eval_expr(clip, ctx).as_f64().round().clamp(0.0, 1.0) as u8;
                let amt = self.eval_expr(ammo, ctx).as_f64().max(0.0);
                for entity in entities {
                    effects.push(WorkshopEffect::SetAmmo {
                        entity,
                        clip: clip_idx,
                        ammo: amt,
                    });
                }
                true
            }
            WorkshopAction::SetMaxAmmo { target, clip, ammo } => {
                let entities = self.eval_expr(target, ctx).as_entities();
                let clip_idx = self.eval_expr(clip, ctx).as_f64().round().clamp(0.0, 1.0) as u8;
                let amt = self.eval_expr(ammo, ctx).as_f64().max(0.0);
                for entity in entities {
                    effects.push(WorkshopEffect::SetMaxAmmo {
                        entity,
                        clip: clip_idx,
                        ammo: amt,
                    });
                }
                true
            }
            WorkshopAction::SetAbilityCooldown {
                target,
                button,
                cooldown,
            } => {
                let entities = self.eval_expr(target, ctx).as_entities();
                let btn = self.expr_label_or_eval(Some(button), ctx);
                let mask = workshop_button_mask(&btn);
                let secs = self.eval_expr(cooldown, ctx).as_f64().max(0.0);
                if mask != 0 {
                    for entity in entities {
                        effects.push(WorkshopEffect::SetAbilityCooldown {
                            entity,
                            button_mask: mask,
                            cooldown: secs,
                        });
                    }
                }
                true
            }
            WorkshopAction::AllowButton { target, button } => {
                let entities = self.eval_expr(target, ctx).as_entities();
                let btn = self.expr_label_or_eval(Some(button), ctx);
                let mask = workshop_button_mask(&btn);
                if mask != 0 {
                    for entity in entities {
                        effects.push(WorkshopEffect::AllowButton {
                            entity,
                            button_mask: mask,
                        });
                    }
                }
                true
            }
            WorkshopAction::DisallowButton { target, button } => {
                let entities = self.eval_expr(target, ctx).as_entities();
                let btn = self.expr_label_or_eval(Some(button), ctx);
                let mask = workshop_button_mask(&btn);
                if mask != 0 {
                    for entity in entities {
                        effects.push(WorkshopEffect::DisallowButton {
                            entity,
                            button_mask: mask,
                        });
                    }
                }
                true
            }
            _ => false,
        }
    }

    pub(crate) fn reevaluate_continuous_controls(
        &mut self,
        world: &WorkshopWorldSnapshot,
        effects: &mut Vec<WorkshopEffect>,
    ) {
        // Entity ids are reused: a control must not outlive the player it was given to.
        self.active_facings
            .retain(|&entity, _| world.player(entity).is_some());
        self.active_throttles
            .retain(|&entity, _| world.player(entity).is_some());
        let facing_keys: Vec<u32> = self.active_facings.keys().copied().collect();
        for entity in facing_keys {
            if world.player(entity).is_none() {
                continue;
            }
            let Some(active) = self.active_facings.get(&entity).cloned() else {
                continue;
            };
            if !active.reeval_direction && !active.reeval_turn_rate {
                continue;
            }
            let ctx = EvalContext {
                world,
                event_player: active.event_player.or(Some(entity)),
                attacker: None,
                victim: None,
                healer: None,
                critical: false,
                damage: 0.0,
                current_array_element: None,
                current_array_index: None,
            };
            let dir = if active.reeval_direction {
                resolve_direction(&self.eval_expr(&active.direction, &ctx))
            } else {
                active.cached_direction
            };
            let rate = if active.reeval_turn_rate {
                self.eval_expr(&active.turn_rate, &ctx).as_f64().max(0.0)
            } else {
                active.cached_turn_rate
            };
            if let Some(slot) = self.active_facings.get_mut(&entity) {
                slot.cached_direction = dir;
                slot.cached_turn_rate = rate;
            }
            effects.push(WorkshopEffect::SetFacingControl {
                entity,
                direction: dir,
                turn_rate: rate,
                to_player: active.to_player,
            });
        }

        let throttle_keys: Vec<u32> = self.active_throttles.keys().copied().collect();
        for entity in throttle_keys {
            if world.player(entity).is_none() {
                continue;
            }
            let Some(active) = self.active_throttles.get(&entity).cloned() else {
                continue;
            };
            if !active.reeval_direction && !active.reeval_magnitude {
                continue;
            }
            let ctx = EvalContext {
                world,
                event_player: active.event_player.or(Some(entity)),
                attacker: None,
                victim: None,
                healer: None,
                critical: false,
                damage: 0.0,
                current_array_element: None,
                current_array_index: None,
            };
            let dir = if active.reeval_direction {
                resolve_direction(&self.eval_expr(&active.direction, &ctx))
            } else {
                active.cached_direction
            };
            let mag = if active.reeval_magnitude {
                self.eval_expr(&active.magnitude, &ctx)
                    .as_f64()
                    .clamp(0.0, 1.0)
            } else {
                active.cached_magnitude
            };
            if let Some(slot) = self.active_throttles.get_mut(&entity) {
                slot.cached_direction = dir;
                slot.cached_magnitude = mag;
            }
            effects.push(WorkshopEffect::SetThrottleControl {
                entity,
                direction: dir,
                magnitude: mag,
                to_player: active.to_player,
                add_to_existing: active.add_to_existing,
            });
        }
    }
}
