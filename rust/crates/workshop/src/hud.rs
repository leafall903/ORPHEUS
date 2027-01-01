//! Live `Create HUD Text` entries: re-evaluation, audience and colours for the overlay.

use crate::{
    ast::WorkshopExpr,
    vm::{EvalContext, WorkshopValue, WorkshopVm},
    world::WorkshopWorldSnapshot,
};
use serde::Serialize;

/// Ticks between two evaluations: about ten a second.
const REFRESH_TICKS: u32 = 6;
/// The three lines of one text must fit a single packet.
const MAX_TEXT_BYTES: usize = 340;
const WHITE: [u8; 4] = [255, 255, 255, 255];

/// One HUD text as the local player sees it now.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WorkshopHudView {
    pub id: u32,
    /// Entities of the players who see it.
    #[serde(skip)]
    pub audience: Vec<u32>,
    pub location: String,
    pub sort: f64,
    pub header: String,
    pub subheader: String,
    pub text: String,
    pub header_color: [u8; 4],
    pub subheader_color: [u8; 4],
    pub text_color: [u8; 4],
}

/// Arguments of `Create HUD Text` with the players of the rule that made it. Parts that are not
/// re-evaluated are already constants.
#[derive(Clone, Debug)]
pub(crate) struct HudSource {
    visible_to: WorkshopExpr,
    strings: [WorkshopExpr; 3],
    colors: [WorkshopExpr; 3],
    sort: WorkshopExpr,
    location: String,
    pub(crate) event_player: Option<u32>,
    pub(crate) attacker: Option<u32>,
    pub(crate) victim: Option<u32>,
    pub(crate) healer: Option<u32>,
    critical: bool,
    damage: f64,
}

/// Borrowed action arguments, in the game's order.
pub(crate) struct HudArgs<'a> {
    pub visible_to: &'a WorkshopExpr,
    pub strings: [&'a WorkshopExpr; 3],
    pub location: &'a str,
    pub sort: &'a WorkshopExpr,
    pub colors: &'a [WorkshopExpr; 3],
    pub reevaluation: &'a str,
}

impl WorkshopVm {
    pub(crate) fn track_hud(&mut self, id: u32, args: &HudArgs<'_>, ctx: &EvalContext<'_>) {
        let mode = args.reevaluation.to_ascii_lowercase();
        let mut part = |expr: &WorkshopExpr, live: bool| {
            if live {
                self.freeze_once(expr, ctx)
            } else {
                WorkshopExpr::Const(Box::new(self.eval_expr(expr, ctx)))
            }
        };
        let source = HudSource {
            visible_to: part(args.visible_to, mode.contains("visible to")),
            strings: args.strings.map(|e| part(e, mode.contains("string"))),
            colors: args
                .colors
                .each_ref()
                .map(|e| part(e, mode.contains("color"))),
            sort: part(args.sort, mode.contains("sort order")),
            location: args.location.to_owned(),
            event_player: ctx.event_player,
            attacker: ctx.attacker,
            victim: ctx.victim,
            healer: ctx.healer,
            critical: ctx.critical,
            damage: ctx.damage,
        };
        self.hud_sources.insert(id, source);
    }

    /// Texts somebody sees, by location and sort order.
    pub fn hud_views(&self) -> &[WorkshopHudView] {
        &self.hud_views
    }

    pub(crate) fn refresh_hud(&mut self, world: &WorkshopWorldSnapshot) {
        self.refresh_eye(world);
        if world.tick % REFRESH_TICKS != 0 {
            return;
        }
        self.hud_views.clear();
        self.mark_views.clear();
        let humans: Vec<u32> = world
            .players
            .iter()
            .filter(|p| !p.is_dummy_bot)
            .map(|p| p.entity)
            .collect();
        let sources = std::mem::take(&mut self.hud_sources);
        let mut views = Vec::new();
        for (id, source) in &sources {
            let ctx = EvalContext {
                world,
                event_player: source.event_player,
                attacker: source.attacker,
                victim: source.victim,
                healer: source.healer,
                critical: source.critical,
                damage: source.damage,
                current_array_element: None,
                current_array_index: None,
            };
            let mut audience = self.eval_expr(&source.visible_to, &ctx).as_entities();
            audience.retain(|entity| humans.contains(entity));
            if audience.is_empty() {
                continue;
            }
            let [header, subheader, text] = source
                .strings
                .each_ref()
                .map(|e| shown(&self.eval_expr(e, &ctx)));
            let [header_color, subheader_color, text_color] = source
                .colors
                .each_ref()
                .map(|e| rgba(&self.eval_expr(e, &ctx)));
            views.push(WorkshopHudView {
                id: *id,
                audience,
                location: source.location.clone(),
                sort: self.eval_expr(&source.sort, &ctx).as_f64(),
                header,
                subheader,
                text,
                header_color,
                subheader_color,
                text_color,
            });
        }
        self.hud_sources = sources;
        views.sort_by(|a, b| {
            a.location
                .cmp(&b.location)
                .then(a.sort.total_cmp(&b.sort))
                .then(a.id.cmp(&b.id))
        });
        self.hud_views = views;
        self.refresh_marks(world, &humans);
    }

    /// Copies an expression with every `Evaluate Once(x)` replaced by its value now.
    pub(crate) fn freeze_once(
        &mut self,
        expr: &WorkshopExpr,
        ctx: &EvalContext<'_>,
    ) -> WorkshopExpr {
        match expr {
            WorkshopExpr::Call { name, .. } if name == "evaluate once" => {
                WorkshopExpr::Const(Box::new(self.eval_expr(expr, ctx)))
            }
            WorkshopExpr::Call { name, args } => WorkshopExpr::Call {
                name: name.clone(),
                args: args.iter().map(|a| self.freeze_once(a, ctx)).collect(),
            },
            WorkshopExpr::PlayerVar { target, name } => WorkshopExpr::PlayerVar {
                target: Box::new(self.freeze_once(target, ctx)),
                name: name.clone(),
            },
            WorkshopExpr::Vector { x, y, z } => WorkshopExpr::Vector {
                x: Box::new(self.freeze_once(x, ctx)),
                y: Box::new(self.freeze_once(y, ctx)),
                z: Box::new(self.freeze_once(z, ctx)),
            },
            WorkshopExpr::Unary { op, expr } => WorkshopExpr::Unary {
                op: *op,
                expr: Box::new(self.freeze_once(expr, ctx)),
            },
            WorkshopExpr::Binary { op, left, right } => WorkshopExpr::Binary {
                op: *op,
                left: Box::new(self.freeze_once(left, ctx)),
                right: Box::new(self.freeze_once(right, ctx)),
            },
            other => other.clone(),
        }
    }
}

pub(crate) fn shown(value: &WorkshopValue) -> String {
    match value {
        WorkshopValue::Null => String::new(),
        other => {
            let mut text = other.as_display_string();
            crate::values::cut_to_bytes(&mut text, MAX_TEXT_BYTES);
            text
        }
    }
}

/// Colours reach here as the label or as `Custom Color(r, g, b, a)`; anything else is white.
pub(crate) fn rgba(value: &WorkshopValue) -> [u8; 4] {
    let WorkshopValue::String(name) = value else {
        return WHITE;
    };
    let lower = name.trim().to_ascii_lowercase();
    if let Some(parts) = lower
        .strip_prefix("custom color(")
        .and_then(|rest| rest.strip_suffix(')'))
    {
        let mut color = WHITE;
        for (slot, part) in color.iter_mut().zip(parts.split(',')) {
            *slot = part
                .trim()
                .parse::<f64>()
                .unwrap_or(255.0)
                .clamp(0.0, 255.0) as u8;
        }
        return color;
    }
    let [r, g, b] = match lower.as_str() {
        "yellow" => [255, 255, 0],
        "green" => [0, 200, 0],
        "lime green" => [160, 232, 27],
        "red" => [230, 30, 30],
        "team 2" => [234, 35, 61],
        "blue" => [60, 110, 255],
        "team 1" => [41, 183, 255],
        "sky blue" => [108, 190, 244],
        "aqua" => [0, 234, 234],
        "turquoise" => [0, 230, 151],
        "purple" => [161, 73, 197],
        "violet" => [100, 50, 255],
        "rose" => [255, 0, 126],
        "orange" => [255, 135, 0],
        "gray" | "grey" => [127, 127, 127],
        "black" => [0, 0, 0],
        _ => return WHITE,
    };
    [r, g, b, 255]
}
