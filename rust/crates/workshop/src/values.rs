//! Deterministic value evaluation and seeded PRNG for `orpheus-workshop`.

use crate::{
    ast::{WorkshopBinOp, WorkshopExpr},
    control_flow::parse_team_index,
    vm::{
        EvalContext, MAX_ACTIONS_PER_STEP, MAX_ARRAY_LEN, WorkshopPlayerState, WorkshopValue,
        WorkshopVm, bounded_array, values_equal, workshop_button_mask,
    },
};

/// Longest text a value may hold: `{0}{0}` in a loop would otherwise double it without end.
const MAX_STRING_BYTES: usize = 4096;

/// Shorten `text` to at most `limit` bytes without splitting a letter.
pub(crate) fn cut_to_bytes(text: &mut String, limit: usize) {
    if text.len() > limit {
        let cut = (0..=limit).rev().find(|&at| text.is_char_boundary(at));
        text.truncate(cut.unwrap_or(0));
    }
}

pub(crate) const DEFAULT_WORKSHOP_SEED: u64 = 0x9E37_79B9_7F4A_7C15;

/// Deterministic SplitMix64 PRNG embedded inside `WorkshopVm` (no OS randomness).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct WorkshopRng {
    state: u64,
}

impl WorkshopRng {
    pub(crate) fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    pub(crate) fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform f64 in `[0.0, 1.0)`.
    pub(crate) fn next_unit_f64(&mut self) -> f64 {
        let bits = self.next_u64() >> 11;
        (bits as f64) * (1.0 / ((1u64 << 53) as f64))
    }

    pub(crate) fn range_real(&mut self, min: f64, max: f64) -> f64 {
        if !min.is_finite() || !max.is_finite() {
            return 0.0;
        }
        let (lo, hi) = if min <= max { (min, max) } else { (max, min) };
        lo + self.next_unit_f64() * (hi - lo)
    }

    pub(crate) fn range_int(&mut self, min: f64, max: f64) -> f64 {
        if !min.is_finite() || !max.is_finite() {
            return 0.0;
        }
        let a = min.round() as i64;
        let b = max.round() as i64;
        let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
        let span = (i128::from(hi) - i128::from(lo) + 1) as u128;
        let pick = (u128::from(self.next_u64()) % span) as i128;
        (i128::from(lo) + pick) as f64
    }

    pub(crate) fn shuffle<T>(&mut self, items: &mut [T]) {
        let len = items.len();
        if len <= 1 {
            return;
        }
        for i in (1..len).rev() {
            let j = (self.next_u64() as usize) % (i + 1);
            items.swap(i, j);
        }
    }
}

pub(crate) fn normalize_vec3(v: [f64; 3]) -> [f64; 3] {
    if !v.iter().all(|c| c.is_finite()) {
        return [0.0; 3];
    }
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if len > 1e-9 {
        [v[0] / len, v[1] / len, v[2] / len]
    } else {
        [0.0; 3]
    }
}

/// Maps a Workshop team expression to `None` (All Teams), `Some(0)` (Team 1), or `Some(1)` (Team 2).
pub(crate) fn parse_team_filter(val: &WorkshopValue) -> Option<u8> {
    match val {
        WorkshopValue::Number(n) if n.is_finite() => match n.round() as i64 {
            1 => Some(0),
            2 => Some(1),
            _ => None,
        },
        WorkshopValue::String(s) => match s.trim().to_ascii_lowercase().as_str() {
            "team 1" | "team1" | "1" => Some(0),
            "team 2" | "team2" | "2" => Some(1),
            _ => None,
        },
        _ => None,
    }
}

fn team_matches(player: &WorkshopPlayerState, filter: Option<u8>) -> bool {
    filter.is_none_or(|team| player.team == team)
}

/// Orthonormal horizontal basis `(left, up, forward)` matching OW1 Workshop local space.
pub(crate) fn player_local_basis(facing: [f64; 3]) -> ([f64; 3], [f64; 3], [f64; 3]) {
    let horiz_len = facing[0].hypot(facing[2]);
    let (fx, fz) = if horiz_len > 1e-9 && facing[0].is_finite() && facing[2].is_finite() {
        (facing[0] / horiz_len, facing[2] / horiz_len)
    } else {
        (0.0, 1.0)
    };
    let forward = [fx, 0.0, fz];
    let up = [0.0, 1.0, 0.0];
    // Right-handed cross(Up, Forward) gives +X = Left when Forward = +Z.
    let left = [fz, 0.0, -fx];
    (left, up, forward)
}

fn transform_world_vector(
    local: [f64; 3],
    player: &WorkshopPlayerState,
    with_translation: bool,
) -> [f64; 3] {
    let (left, _up, forward) = player_local_basis(player.facing);
    let mut out = [
        local[0] * left[0] + local[2] * forward[0],
        local[1],
        local[0] * left[2] + local[2] * forward[2],
    ];
    if with_translation {
        out[0] += player.position[0];
        out[1] += player.position[1];
        out[2] += player.position[2];
    }
    out
}

fn transform_local_vector(
    world: [f64; 3],
    player: &WorkshopPlayerState,
    with_translation: bool,
) -> [f64; 3] {
    let (left, _up, forward) = player_local_basis(player.facing);
    let v = if with_translation {
        [
            world[0] - player.position[0],
            world[1] - player.position[1],
            world[2] - player.position[2],
        ]
    } else {
        world
    };
    [
        v[0] * left[0] + v[2] * left[2],
        v[1],
        v[0] * forward[0] + v[2] * forward[2],
    ]
}

fn round_to_integer(value: f64, mode_lower: &str) -> f64 {
    if !value.is_finite() {
        return 0.0;
    }
    match mode_lower {
        "up" => value.ceil(),
        "down" => value.floor(),
        _ => value.round(),
    }
}

fn dist_sq(a: [f64; 3], b: [f64; 3]) -> f64 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    dx * dx + dy * dy + dz * dz
}

fn non_zero_or(primary: [f64; 3], fallback: [f64; 3]) -> [f64; 3] {
    if primary[0] != 0.0 || primary[1] != 0.0 || primary[2] != 0.0 {
        primary
    } else {
        fallback
    }
}

impl WorkshopVm {
    pub(crate) fn expr_label_or_eval(
        &mut self,
        expr: Option<&WorkshopExpr>,
        ctx: &EvalContext<'_>,
    ) -> String {
        match expr {
            Some(WorkshopExpr::Ident(s) | WorkshopExpr::String(s)) => s.trim().to_ascii_lowercase(),
            Some(other) => self
                .eval_expr(other, ctx)
                .as_display_string()
                .trim()
                .to_ascii_lowercase(),
            None => String::new(),
        }
    }

    pub(crate) fn server_load_value(&self, ctx: &EvalContext<'_>) -> f64 {
        if ctx.world.server_load > 0.0 && ctx.world.server_load.is_finite() {
            ctx.world.server_load.clamp(0.0, 255.0)
        } else {
            ((self.last_step_actions as f64 / MAX_ACTIONS_PER_STEP as f64) * 100.0)
                .clamp(0.0, 255.0)
        }
    }

    pub(crate) fn eval_player<'a>(
        &mut self,
        expr: Option<&WorkshopExpr>,
        ctx: &EvalContext<'a>,
    ) -> Option<&'a WorkshopPlayerState> {
        let entity = expr.and_then(|e| self.eval_expr(e, ctx).as_entity())?;
        ctx.world.player(entity)
    }

    pub(crate) fn eval_call(
        &mut self,
        name: &str,
        args: &[WorkshopExpr],
        ctx: &EvalContext<'_>,
    ) -> WorkshopValue {
        match name {
            "add" | "subtract" | "multiply" | "divide" => {
                let op = match name {
                    "add" => WorkshopBinOp::Add,
                    "subtract" => WorkshopBinOp::Sub,
                    "multiply" => WorkshopBinOp::Mul,
                    _ => WorkshopBinOp::Div,
                };
                let [left, right] = args else {
                    return WorkshopValue::Null;
                };
                self.eval_expr(
                    &WorkshopExpr::Binary {
                        op,
                        left: Box::new(left.clone()),
                        right: Box::new(right.clone()),
                    },
                    ctx,
                )
            }
            // --- Deterministic RNG & evaluation control ---
            "random real" => {
                let min = args
                    .first()
                    .map_or(0.0, |e| self.eval_expr(e, ctx).as_f64());
                let max = args.get(1).map_or(1.0, |e| self.eval_expr(e, ctx).as_f64());
                WorkshopValue::Number(self.rng.range_real(min, max))
            }
            "random integer" => {
                let min = args
                    .first()
                    .map_or(0.0, |e| self.eval_expr(e, ctx).as_f64());
                let max = args.get(1).map_or(0.0, |e| self.eval_expr(e, ctx).as_f64());
                WorkshopValue::Number(self.rng.range_int(min, max))
            }
            "random value in array" => {
                let arr = args
                    .first()
                    .map(|e| self.eval_expr(e, ctx).as_array())
                    .unwrap_or_default();
                if arr.is_empty() {
                    WorkshopValue::Null
                } else {
                    let idx = (self.rng.next_u64() as usize) % arr.len();
                    arr[idx].clone()
                }
            }
            "randomized array" => {
                let mut arr = args
                    .first()
                    .map(|e| self.eval_expr(e, ctx).as_array())
                    .unwrap_or_default();
                self.rng.shuffle(&mut arr);
                WorkshopValue::Array(arr)
            }
            "evaluate once" => args
                .first()
                .map_or(WorkshopValue::Null, |e| self.eval_expr(e, ctx)),

            // --- Player state queries ---
            "position of" => self
                .eval_player(args.first(), ctx)
                .map_or(WorkshopValue::Vector([0.0; 3]), |p| {
                    WorkshopValue::Vector(p.position)
                }),
            "eye position" => self
                .eval_player(args.first(), ctx)
                .map_or(WorkshopValue::Vector([0.0; 3]), |p| {
                    WorkshopValue::Vector(p.eye_position)
                }),
            "facing direction of" => self.eval_player(args.first(), ctx).map_or(
                WorkshopValue::Vector([0.0, 0.0, 1.0]),
                |p| {
                    let dir = normalize_vec3(p.facing);
                    if dir == [0.0; 3] {
                        WorkshopValue::Vector([0.0, 0.0, 1.0])
                    } else {
                        WorkshopValue::Vector(dir)
                    }
                },
            ),
            "velocity of" => self
                .eval_player(args.first(), ctx)
                .map_or(WorkshopValue::Vector([0.0; 3]), |p| {
                    WorkshopValue::Vector(p.velocity)
                }),
            "speed of" => {
                self.eval_player(args.first(), ctx)
                    .map_or(WorkshopValue::Number(0.0), |p| {
                        let v = p.velocity;
                        WorkshopValue::Number((v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt())
                    })
            }
            "vertical speed of" => self
                .eval_player(args.first(), ctx)
                .map_or(WorkshopValue::Number(0.0), |p| {
                    WorkshopValue::Number(p.velocity[1])
                }),
            "altitude of" => self
                .eval_player(args.first(), ctx)
                .map_or(WorkshopValue::Number(0.0), |p| {
                    WorkshopValue::Number(if p.grounded { 0.0 } else { p.altitude.max(0.0) })
                }),
            "health" => self
                .eval_player(args.first(), ctx)
                .map_or(WorkshopValue::Number(0.0), |p| {
                    WorkshopValue::Number(p.health)
                }),
            "max health" => self
                .eval_player(args.first(), ctx)
                .map_or(WorkshopValue::Number(0.0), |p| {
                    WorkshopValue::Number(p.max_health)
                }),
            "normalized health" => {
                self.eval_player(args.first(), ctx)
                    .map_or(WorkshopValue::Number(0.0), |p| {
                        let ratio = if p.max_health > 1e-9 {
                            (p.health / p.max_health).clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        WorkshopValue::Number(ratio)
                    })
            }
            "slot of" => self
                .eval_player(args.first(), ctx)
                .map_or(WorkshopValue::Number(-1.0), |p| {
                    WorkshopValue::Number(f64::from(p.slot))
                }),
            "is dummy bot" => self
                .eval_player(args.first(), ctx)
                .map_or(WorkshopValue::Bool(false), |p| {
                    WorkshopValue::Bool(p.is_dummy_bot)
                }),
            "is using ultimate" => self
                .eval_player(args.first(), ctx)
                .map_or(WorkshopValue::Bool(false), |p| {
                    WorkshopValue::Bool(p.using_ultimate)
                }),
            "is using ability 1" => self
                .eval_player(args.first(), ctx)
                .map_or(WorkshopValue::Bool(false), |p| {
                    WorkshopValue::Bool(p.using_ability_1)
                }),
            "is using ability 2" => self
                .eval_player(args.first(), ctx)
                .map_or(WorkshopValue::Bool(false), |p| {
                    WorkshopValue::Bool(p.using_ability_2)
                }),
            "is in alternate form" => self
                .eval_player(args.first(), ctx)
                .map_or(WorkshopValue::Bool(false), |p| {
                    WorkshopValue::Bool(p.in_alternate_form)
                }),
            "ultimate charge percent" => self
                .eval_player(args.first(), ctx)
                .map_or(WorkshopValue::Number(0.0), |p| {
                    WorkshopValue::Number(p.ult_charge)
                }),
            "is alive" => self
                .eval_player(args.first(), ctx)
                .map_or(WorkshopValue::Bool(false), |p| WorkshopValue::Bool(p.alive)),
            "is dead" => self
                .eval_player(args.first(), ctx)
                .map_or(WorkshopValue::Bool(false), |p| {
                    WorkshopValue::Bool(!p.alive)
                }),
            "has spawned" => self
                .eval_player(args.first(), ctx)
                .map_or(WorkshopValue::Bool(false), |p| {
                    WorkshopValue::Bool(p.has_spawned)
                }),
            "is on ground" => self
                .eval_player(args.first(), ctx)
                .map_or(WorkshopValue::Bool(false), |p| {
                    WorkshopValue::Bool(p.grounded)
                }),
            "is crouching" => self
                .eval_player(args.first(), ctx)
                .map_or(WorkshopValue::Bool(false), |p| {
                    WorkshopValue::Bool(p.crouching)
                }),
            "ammo" => {
                let entity = args
                    .first()
                    .and_then(|e| self.eval_expr(e, ctx).as_entity());
                let clip = args.get(1).map_or(0usize, |e| {
                    self.eval_expr(e, ctx).as_f64().round().max(0.0) as usize
                });
                let amount = entity
                    .and_then(|id| ctx.world.player(id))
                    .and_then(|p| p.ammo.get(clip).copied())
                    .unwrap_or(0.0);
                WorkshopValue::Number(amount)
            }
            "max ammo" => {
                let entity = args
                    .first()
                    .and_then(|e| self.eval_expr(e, ctx).as_entity());
                let clip = args.get(1).map_or(0usize, |e| {
                    self.eval_expr(e, ctx).as_f64().round().max(0.0) as usize
                });
                let amount = entity
                    .and_then(|id| ctx.world.player(id))
                    .and_then(|p| p.max_ammo.get(clip).copied())
                    .unwrap_or(0.0);
                WorkshopValue::Number(amount)
            }
            "is button held" => {
                let entity = args
                    .first()
                    .and_then(|e| self.eval_expr(e, ctx).as_entity());
                let btn = self.expr_label_or_eval(args.get(1), ctx);
                let mask = workshop_button_mask(&btn);
                let held = entity
                    .and_then(|id| ctx.world.player(id))
                    .is_some_and(|p| (p.held_buttons & mask) != 0);
                WorkshopValue::Bool(held)
            }
            "has status" => {
                let entity = args
                    .first()
                    .and_then(|e| self.eval_expr(e, ctx).as_entity());
                let status = self.expr_label_or_eval(args.get(1), ctx);
                let has = entity
                    .and_then(|id| ctx.world.player(id))
                    .is_some_and(|p| p.statuses.iter().any(|s| s.eq_ignore_ascii_case(&status)));
                WorkshopValue::Bool(has)
            }

            // --- Roster & spatial player queries ---
            "all players" => {
                let team = args
                    .first()
                    .map(|e| self.eval_expr(e, ctx))
                    .as_ref()
                    .and_then(parse_team_filter);
                let items = ctx
                    .world
                    .players
                    .iter()
                    .filter(|p| team_matches(p, team))
                    .take(MAX_ARRAY_LEN)
                    .map(|p| WorkshopValue::Entity(p.entity))
                    .collect();
                WorkshopValue::Array(items)
            }
            "all living players" => {
                let team = args
                    .first()
                    .map(|e| self.eval_expr(e, ctx))
                    .as_ref()
                    .and_then(parse_team_filter);
                let items = ctx
                    .world
                    .players
                    .iter()
                    .filter(|p| p.alive && team_matches(p, team))
                    .take(MAX_ARRAY_LEN)
                    .map(|p| WorkshopValue::Entity(p.entity))
                    .collect();
                WorkshopValue::Array(items)
            }
            "all dead players" => {
                let team = args
                    .first()
                    .map(|e| self.eval_expr(e, ctx))
                    .as_ref()
                    .and_then(parse_team_filter);
                let items = ctx
                    .world
                    .players
                    .iter()
                    .filter(|p| !p.alive && team_matches(p, team))
                    .take(MAX_ARRAY_LEN)
                    .map(|p| WorkshopValue::Entity(p.entity))
                    .collect();
                WorkshopValue::Array(items)
            }
            "number of players" => {
                let team = args
                    .first()
                    .map(|e| self.eval_expr(e, ctx))
                    .as_ref()
                    .and_then(parse_team_filter);
                let count = ctx
                    .world
                    .players
                    .iter()
                    .filter(|p| team_matches(p, team))
                    .count();
                WorkshopValue::Number(count as f64)
            }
            "number of living players" => {
                let team = args
                    .first()
                    .map(|e| self.eval_expr(e, ctx))
                    .as_ref()
                    .and_then(parse_team_filter);
                let count = ctx
                    .world
                    .players
                    .iter()
                    .filter(|p| p.alive && team_matches(p, team))
                    .count();
                WorkshopValue::Number(count as f64)
            }
            "players in slot" => {
                let slot = args
                    .first()
                    .map_or(-1.0, |e| self.eval_expr(e, ctx).as_f64());
                let team = args
                    .get(1)
                    .map(|e| self.eval_expr(e, ctx))
                    .as_ref()
                    .and_then(parse_team_filter);
                if !slot.is_finite() || slot < 0.0 {
                    return if team.is_some() {
                        WorkshopValue::Null
                    } else {
                        WorkshopValue::Array(Vec::new())
                    };
                }
                let target_slot = slot.round() as i64;
                if let Some(team_idx) = team {
                    ctx.world
                        .players
                        .iter()
                        .find(|p| p.team == team_idx && i64::from(p.slot) == target_slot)
                        .map_or(WorkshopValue::Null, |p| WorkshopValue::Entity(p.entity))
                } else {
                    let items = ctx
                        .world
                        .players
                        .iter()
                        .filter(|p| i64::from(p.slot) == target_slot)
                        .take(MAX_ARRAY_LEN)
                        .map(|p| WorkshopValue::Entity(p.entity))
                        .collect();
                    WorkshopValue::Array(items)
                }
            }
            "players within radius" => {
                let center = args
                    .first()
                    .map_or([0.0; 3], |e| self.resolve_point(e, ctx));
                let radius = args
                    .get(1)
                    .map_or(0.0, |e| self.eval_expr(e, ctx).as_f64())
                    .max(0.0);
                let team = args
                    .get(2)
                    .map(|e| self.eval_expr(e, ctx))
                    .as_ref()
                    .and_then(parse_team_filter);
                // Note: LOS check (arg 3) is distance-only in the pure-data VM snapshot.
                let r2 = radius * radius;
                let items = ctx
                    .world
                    .players
                    .iter()
                    .filter(|p| team_matches(p, team) && dist_sq(p.position, center) <= r2)
                    .take(MAX_ARRAY_LEN)
                    .map(|p| WorkshopValue::Entity(p.entity))
                    .collect();
                WorkshopValue::Array(items)
            }
            "closest player to" => {
                let center = args
                    .first()
                    .map_or([0.0; 3], |e| self.resolve_point(e, ctx));
                let team = args
                    .get(1)
                    .map(|e| self.eval_expr(e, ctx))
                    .as_ref()
                    .and_then(parse_team_filter);
                ctx.world
                    .players
                    .iter()
                    .filter(|p| team_matches(p, team))
                    .min_by(|a, b| {
                        dist_sq(a.position, center)
                            .total_cmp(&dist_sq(b.position, center))
                            .then_with(|| a.entity.cmp(&b.entity))
                    })
                    .map_or(WorkshopValue::Null, |p| WorkshopValue::Entity(p.entity))
            }
            "farthest player from" => {
                let center = args
                    .first()
                    .map_or([0.0; 3], |e| self.resolve_point(e, ctx));
                let team = args
                    .get(1)
                    .map(|e| self.eval_expr(e, ctx))
                    .as_ref()
                    .and_then(parse_team_filter);
                ctx.world
                    .players
                    .iter()
                    .filter(|p| team_matches(p, team))
                    .max_by(|a, b| {
                        dist_sq(a.position, center)
                            .total_cmp(&dist_sq(b.position, center))
                            .then_with(|| b.entity.cmp(&a.entity))
                    })
                    .map_or(WorkshopValue::Null, |p| WorkshopValue::Entity(p.entity))
            }
            "player closest to reticle" => {
                let viewer_id = args
                    .first()
                    .and_then(|e| self.eval_expr(e, ctx).as_entity());
                let team = args
                    .get(1)
                    .map(|e| self.eval_expr(e, ctx))
                    .as_ref()
                    .and_then(parse_team_filter);
                let Some(viewer) = viewer_id.and_then(|id| ctx.world.player(id)) else {
                    return WorkshopValue::Null;
                };
                let origin = non_zero_or(viewer.eye_position, viewer.position);
                let raw_dir = normalize_vec3(viewer.facing);
                let dir = if raw_dir == [0.0; 3] {
                    [0.0, 0.0, 1.0]
                } else {
                    raw_dir
                };
                ctx.world
                    .players
                    .iter()
                    .filter(|p| p.entity != viewer.entity && team_matches(p, team))
                    .map(|p| {
                        let target = non_zero_or(p.eye_position, p.position);
                        let delta = [
                            target[0] - origin[0],
                            target[1] - origin[1],
                            target[2] - origin[2],
                        ];
                        let to_target = normalize_vec3(delta);
                        if to_target == [0.0; 3] {
                            return (1.0_f64, p.entity);
                        }
                        let dot =
                            dir[0] * to_target[0] + dir[1] * to_target[1] + dir[2] * to_target[2];
                        (dot, p.entity)
                    })
                    .max_by(|(da, ea), (db, eb)| da.total_cmp(db).then_with(|| eb.cmp(ea)))
                    .map_or(WorkshopValue::Null, |(_, entity)| {
                        WorkshopValue::Entity(entity)
                    })
            }

            // --- Vector, coordinate-space & math values ---
            "distance between" => {
                if args.len() < 2 {
                    return WorkshopValue::Number(0.0);
                }
                let a = self.resolve_point(&args[0], ctx);
                let b = self.resolve_point(&args[1], ctx);
                WorkshopValue::Number(dist_sq(a, b).sqrt())
            }
            "direction towards" => {
                if args.len() < 2 {
                    return WorkshopValue::Vector([0.0; 3]);
                }
                let a = self.resolve_point(&args[0], ctx);
                let b = self.resolve_point(&args[1], ctx);
                WorkshopValue::Vector(normalize_vec3([b[0] - a[0], b[1] - a[1], b[2] - a[2]]))
            }
            "dot product" => {
                let a = args
                    .first()
                    .map_or([0.0; 3], |e| self.eval_expr(e, ctx).as_vec3());
                let b = args
                    .get(1)
                    .map_or([0.0; 3], |e| self.eval_expr(e, ctx).as_vec3());
                WorkshopValue::Number(a[0] * b[0] + a[1] * b[1] + a[2] * b[2])
            }
            "cross product" => {
                let a = args
                    .first()
                    .map_or([0.0; 3], |e| self.eval_expr(e, ctx).as_vec3());
                let b = args
                    .get(1)
                    .map_or([0.0; 3], |e| self.eval_expr(e, ctx).as_vec3());
                WorkshopValue::Vector([
                    a[1] * b[2] - a[2] * b[1],
                    a[2] * b[0] - a[0] * b[2],
                    a[0] * b[1] - a[1] * b[0],
                ])
            }
            "normalize" => {
                let v = args
                    .first()
                    .map_or([0.0; 3], |e| self.eval_expr(e, ctx).as_vec3());
                WorkshopValue::Vector(normalize_vec3(v))
            }
            "square root" => {
                let v = args
                    .first()
                    .map_or(0.0, |e| self.eval_expr(e, ctx).as_f64());
                WorkshopValue::Number(if v >= 0.0 { v.sqrt() } else { 0.0 })
            }
            "sine from degrees" => {
                let deg = args
                    .first()
                    .map_or(0.0, |e| self.eval_expr(e, ctx).as_f64());
                WorkshopValue::Number(deg.to_radians().sin())
            }
            "cosine from degrees" => {
                let deg = args
                    .first()
                    .map_or(0.0, |e| self.eval_expr(e, ctx).as_f64());
                WorkshopValue::Number(deg.to_radians().cos())
            }
            "sine from radians" => {
                let rad = args
                    .first()
                    .map_or(0.0, |e| self.eval_expr(e, ctx).as_f64());
                WorkshopValue::Number(rad.sin())
            }
            "cosine from radians" => {
                let rad = args
                    .first()
                    .map_or(0.0, |e| self.eval_expr(e, ctx).as_f64());
                WorkshopValue::Number(rad.cos())
            }
            "absolute value" => {
                let v = args
                    .first()
                    .map_or(0.0, |e| self.eval_expr(e, ctx).as_f64());
                WorkshopValue::Number(v.abs())
            }
            "round to integer" => {
                let v = args
                    .first()
                    .map_or(0.0, |e| self.eval_expr(e, ctx).as_f64());
                let mode = self.expr_label_or_eval(args.get(1), ctx);
                WorkshopValue::Number(round_to_integer(v, &mode))
            }
            "x component of" => {
                let v = args
                    .first()
                    .map_or([0.0; 3], |e| self.resolve_point(e, ctx));
                WorkshopValue::Number(v[0])
            }
            "y component of" => {
                let v = args
                    .first()
                    .map_or([0.0; 3], |e| self.resolve_point(e, ctx));
                WorkshopValue::Number(v[1])
            }
            "z component of" => {
                let v = args
                    .first()
                    .map_or([0.0; 3], |e| self.resolve_point(e, ctx));
                WorkshopValue::Number(v[2])
            }
            "local vector of" => {
                let world_vec = args
                    .first()
                    .map_or([0.0; 3], |e| self.resolve_point(e, ctx));
                let player_id = args.get(1).and_then(|e| self.eval_expr(e, ctx).as_entity());
                let xform = self.expr_label_or_eval(args.get(2), ctx);
                let with_translation = xform.contains("translation");
                let Some(player) = player_id.and_then(|id| ctx.world.player(id)) else {
                    return WorkshopValue::Vector([0.0; 3]);
                };
                WorkshopValue::Vector(transform_local_vector(world_vec, player, with_translation))
            }
            "world vector of" => {
                let local_vec = args
                    .first()
                    .map_or([0.0; 3], |e| self.eval_expr(e, ctx).as_vec3());
                let player_id = args.get(1).and_then(|e| self.eval_expr(e, ctx).as_entity());
                let xform = self.expr_label_or_eval(args.get(2), ctx);
                let with_translation = xform.contains("translation");
                let Some(player) = player_id.and_then(|id| ctx.world.player(id)) else {
                    return WorkshopValue::Vector([0.0; 3]);
                };
                WorkshopValue::Vector(transform_world_vector(local_vec, player, with_translation))
            }

            // --- Direction, team & match-state constants ---
            "up" => WorkshopValue::Vector([0.0, 1.0, 0.0]),
            "down" => WorkshopValue::Vector([0.0, -1.0, 0.0]),
            "forward" => WorkshopValue::Vector([0.0, 0.0, 1.0]),
            "backward" => WorkshopValue::Vector([0.0, 0.0, -1.0]),
            "left" => WorkshopValue::Vector([1.0, 0.0, 0.0]),
            "right" => WorkshopValue::Vector([-1.0, 0.0, 0.0]),
            "is game in progress" => WorkshopValue::Bool(ctx.world.game_in_progress),
            "total time elapsed" => WorkshopValue::Number(ctx.world.elapsed_seconds_or_ticks()),
            "server load" => WorkshopValue::Number(self.server_load_value(ctx)),
            "team" => {
                let raw = args
                    .first()
                    .map(|e| self.eval_expr(e, ctx))
                    .unwrap_or(WorkshopValue::Null);
                let label = match raw {
                    WorkshopValue::Number(n) if n.is_finite() => match n.round() as i64 {
                        1 => "Team 1",
                        2 => "Team 2",
                        _ => "All Teams",
                    },
                    WorkshopValue::String(s) => match s.trim().to_ascii_lowercase().as_str() {
                        "team 1" | "team1" | "1" => "Team 1",
                        "team 2" | "team2" | "2" => "Team 2",
                        _ => "All Teams",
                    },
                    _ => "All Teams",
                };
                WorkshopValue::String(String::from(label))
            }
            "team of" => self
                .eval_player(args.first(), ctx)
                .map_or(WorkshopValue::Null, |p| {
                    WorkshopValue::String(String::from(if p.team == 0 {
                        "Team 1"
                    } else {
                        "Team 2"
                    }))
                }),
            "opposite team of" => {
                let raw = args
                    .first()
                    .map(|e| self.eval_expr(e, ctx))
                    .unwrap_or(WorkshopValue::Null);
                if matches!(raw, WorkshopValue::Null) {
                    return WorkshopValue::Null;
                }
                match parse_team_index(&raw) {
                    0 => WorkshopValue::String(String::from("Team 2")),
                    _ => WorkshopValue::String(String::from("Team 1")),
                }
            }

            // --- Array operations ---
            "empty array" => WorkshopValue::Array(Vec::new()),
            "array" => bounded_array(
                args.iter()
                    .take(MAX_ARRAY_LEN)
                    .map(|e| self.eval_expr(e, ctx))
                    .collect(),
            ),
            "append to array" => {
                let mut arr = args
                    .first()
                    .map(|e| self.eval_expr(e, ctx).as_array())
                    .unwrap_or_default();
                if let Some(val_expr) = args.get(1) {
                    if arr.len() < MAX_ARRAY_LEN {
                        arr.push(self.eval_expr(val_expr, ctx));
                    }
                }
                WorkshopValue::Array(arr)
            }
            "remove from array" => {
                let mut arr = args
                    .first()
                    .map(|e| self.eval_expr(e, ctx).as_array())
                    .unwrap_or_default();
                if let Some(val_expr) = args.get(1) {
                    let needle = self.eval_expr(val_expr, ctx);
                    arr.retain(|item| !values_equal(item, &needle));
                }
                WorkshopValue::Array(arr)
            }
            "filtered array" => {
                let arr = args
                    .first()
                    .map(|e| self.eval_expr(e, ctx).as_array())
                    .unwrap_or_default();
                let Some(cond_expr) = args.get(1) else {
                    return WorkshopValue::Array(arr);
                };
                let mut filtered = Vec::new();
                for (index, item) in arr.into_iter().enumerate() {
                    let elem_ctx = EvalContext {
                        current_array_element: Some(&item),
                        current_array_index: Some(index),
                        ..*ctx
                    };
                    if self.eval_expr(cond_expr, &elem_ctx).as_bool() {
                        filtered.push(item);
                    }
                }
                WorkshopValue::Array(filtered)
            }
            "mapped array" => {
                let arr = args
                    .first()
                    .map(|e| self.eval_expr(e, ctx).as_array())
                    .unwrap_or_default();
                let Some(map_expr) = args.get(1) else {
                    return WorkshopValue::Array(arr);
                };
                let mut mapped = Vec::with_capacity(arr.len().min(MAX_ARRAY_LEN));
                for (index, item) in arr.into_iter().take(MAX_ARRAY_LEN).enumerate() {
                    let elem_ctx = EvalContext {
                        current_array_element: Some(&item),
                        current_array_index: Some(index),
                        ..*ctx
                    };
                    mapped.push(self.eval_expr(map_expr, &elem_ctx));
                }
                WorkshopValue::Array(mapped)
            }
            "sorted array" => {
                let arr = args
                    .first()
                    .map(|e| self.eval_expr(e, ctx).as_array())
                    .unwrap_or_default();
                let Some(rank_expr) = args.get(1) else {
                    return WorkshopValue::Array(arr);
                };
                let mut keyed: Vec<(f64, usize, WorkshopValue)> =
                    Vec::with_capacity(arr.len().min(MAX_ARRAY_LEN));
                for (index, item) in arr.into_iter().take(MAX_ARRAY_LEN).enumerate() {
                    let elem_ctx = EvalContext {
                        current_array_element: Some(&item),
                        current_array_index: Some(index),
                        ..*ctx
                    };
                    let rank = self.eval_expr(rank_expr, &elem_ctx).as_f64();
                    keyed.push((rank, index, item));
                }
                keyed.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
                WorkshopValue::Array(keyed.into_iter().map(|(_, _, item)| item).collect())
            }
            "index of array value" => {
                let arr = args
                    .first()
                    .map(|e| self.eval_expr(e, ctx).as_array())
                    .unwrap_or_default();
                let Some(needle_expr) = args.get(1) else {
                    return WorkshopValue::Number(-1.0);
                };
                let needle = self.eval_expr(needle_expr, ctx);
                let found = arr
                    .iter()
                    .position(|item| values_equal(item, &needle))
                    .map_or(-1.0, |idx| idx as f64);
                WorkshopValue::Number(found)
            }
            "is true for any" => {
                let arr = args
                    .first()
                    .map(|e| self.eval_expr(e, ctx).as_array())
                    .unwrap_or_default();
                let Some(cond_expr) = args.get(1) else {
                    return WorkshopValue::Bool(false);
                };
                let mut any = false;
                for (index, item) in arr.into_iter().enumerate() {
                    let elem_ctx = EvalContext {
                        current_array_element: Some(&item),
                        current_array_index: Some(index),
                        ..*ctx
                    };
                    if self.eval_expr(cond_expr, &elem_ctx).as_bool() {
                        any = true;
                        break;
                    }
                }
                WorkshopValue::Bool(any)
            }
            "is true for all" => {
                let arr = args
                    .first()
                    .map(|e| self.eval_expr(e, ctx).as_array())
                    .unwrap_or_default();
                let Some(cond_expr) = args.get(1) else {
                    return WorkshopValue::Bool(true);
                };
                let mut all = true;
                for (index, item) in arr.into_iter().enumerate() {
                    let elem_ctx = EvalContext {
                        current_array_element: Some(&item),
                        current_array_index: Some(index),
                        ..*ctx
                    };
                    if !self.eval_expr(cond_expr, &elem_ctx).as_bool() {
                        all = false;
                        break;
                    }
                }
                WorkshopValue::Bool(all)
            }
            "count of" => {
                let len = args
                    .first()
                    .map(|e| self.eval_expr(e, ctx).as_array().len())
                    .unwrap_or(0);
                WorkshopValue::Number(len as f64)
            }
            "value in array" => {
                let arr = args
                    .first()
                    .map(|e| self.eval_expr(e, ctx).as_array())
                    .unwrap_or_default();
                let idx = args
                    .get(1)
                    .map(|e| self.eval_expr(e, ctx).as_f64().floor())
                    .unwrap_or(-1.0);
                if idx >= 0.0 && (idx as usize) < arr.len() {
                    arr[idx as usize].clone()
                } else {
                    WorkshopValue::Null
                }
            }
            "first of" => args
                .first()
                .map(|e| self.eval_expr(e, ctx).as_array())
                .and_then(|arr| arr.into_iter().next())
                .unwrap_or(WorkshopValue::Null),
            "last of" => args
                .first()
                .map(|e| self.eval_expr(e, ctx).as_array())
                .and_then(|arr| arr.into_iter().last())
                .unwrap_or(WorkshopValue::Null),
            "array contains" => {
                let arr = args
                    .first()
                    .map(|e| self.eval_expr(e, ctx).as_array())
                    .unwrap_or_default();
                let found = args.get(1).is_some_and(|e| {
                    let needle = self.eval_expr(e, ctx);
                    arr.iter().any(|item| values_equal(item, &needle))
                });
                WorkshopValue::Bool(found)
            }
            "custom string" | "string" => {
                let Some(template_expr) = args.first() else {
                    return WorkshopValue::Null;
                };
                let mut out = self.eval_expr(template_expr, ctx).as_display_string();
                for (idx, arg) in args.iter().skip(1).enumerate() {
                    let placeholder = format!("{{{idx}}}");
                    if out.contains(&placeholder) {
                        let rendered = self.eval_expr(arg, ctx).as_display_string();
                        out = out.replace(&placeholder, &rendered);
                        cut_to_bytes(&mut out, MAX_STRING_BYTES);
                    }
                }
                WorkshopValue::String(out)
            }
            _ => self.eval_missing_call(name, args, ctx),
        }
    }
}
