//! World-space `Create Effect` and `Create In-World Text` entries as each player sees them.

use crate::{
    ast::WorkshopExpr,
    hud::{WorkshopHudView, rgba, shown},
    vm::{EvalContext, WorkshopVm},
    world::WorkshopWorldSnapshot,
};
use serde::Serialize;

/// One mark as its audience sees it now. A text has no effect name and radius zero.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WorkshopMarkView {
    pub id: u32,
    /// Entities of the players who see it.
    #[serde(skip)]
    pub audience: Vec<u32>,
    /// Lower-case effect name, `sphere` for one.
    pub effect: String,
    pub position: [f64; 3],
    pub radius: f64,
    /// Text size; one for effects.
    pub scale: f64,
    /// Whether walls hide the text.
    pub clipped: bool,
    pub text: String,
    pub color: [u8; 4],
}

/// The local player's eye; `forward` is a unit vector.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct WorkshopEyeView {
    pub position: [f64; 3],
    pub forward: [f64; 3],
}

/// Everything the overlay draws.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct WorkshopOverlay {
    pub texts: Vec<WorkshopHudView>,
    pub eye: Option<WorkshopEyeView>,
    pub marks: Vec<WorkshopMarkView>,
}

/// Arguments of the creating action, frozen where its reevaluation mode says so.
#[derive(Clone, Debug)]
pub(crate) struct MarkSource {
    visible_to: WorkshopExpr,
    effect: String,
    scale: f64,
    clipped: bool,
    position: WorkshopExpr,
    radius: Option<WorkshopExpr>,
    text: Option<WorkshopExpr>,
    color: WorkshopExpr,
    pub(crate) event_player: Option<u32>,
}

impl WorkshopVm {
    /// Remembers an effect or an in-world text; beams are not drawn yet.
    pub(crate) fn track_mark(
        &mut self,
        id: u32,
        name: &str,
        args: &[WorkshopExpr],
        ctx: &EvalContext<'_>,
    ) {
        let mut effect = String::new();
        let (mut scale, mut clipped) = (1.0, false);
        let (visible_to, position, radius, text, color, mode) = match (name, args) {
            ("create effect", [visible, kind, color, position, radius, mode]) => {
                effect = self
                    .eval_expr(kind, ctx)
                    .as_display_string()
                    .to_ascii_lowercase();
                (visible, position, Some(radius), None, color, mode)
            }
            ("create in-world text", [visible, text, position, size, clip, mode, color, ..]) => {
                scale = self.eval_expr(size, ctx).as_f64();
                clipped = self
                    .eval_expr(clip, ctx)
                    .as_display_string()
                    .eq_ignore_ascii_case("clip against surfaces");
                (visible, position, None, Some(text), color, mode)
            }
            _ => return,
        };
        let mode = self
            .eval_expr(mode, ctx)
            .as_display_string()
            .to_ascii_lowercase();
        let mut part = |expr: &WorkshopExpr, live: bool| {
            if live {
                self.freeze_once(expr, ctx)
            } else {
                WorkshopExpr::Const(Box::new(self.eval_expr(expr, ctx)))
            }
        };
        let source = MarkSource {
            visible_to: part(visible_to, mode.contains("visible to")),
            effect,
            scale,
            clipped,
            position: part(position, mode.contains("position")),
            radius: radius.map(|e| part(e, mode.contains("radius"))),
            text: text.map(|e| part(e, mode.contains("string"))),
            color: part(color, mode.contains("color")),
            event_player: ctx.event_player,
        };
        self.mark_sources.insert(id, source);
    }

    /// Effects and in-world texts somebody sees.
    pub fn mark_views(&self) -> &[WorkshopMarkView] {
        &self.mark_views
    }

    /// Everything drawn now, for the debug port.
    pub fn overlay(&self) -> WorkshopOverlay {
        WorkshopOverlay {
            texts: self.hud_views.clone(),
            eye: self.eye_view,
            marks: self.mark_views.clone(),
        }
    }

    pub(crate) fn refresh_eye(&mut self, world: &WorkshopWorldSnapshot) {
        self.eye_view = world
            .players
            .iter()
            .filter(|p| !p.is_dummy_bot)
            .min_by_key(|p| p.slot)
            .filter(|p| p.alive)
            .map(|p| WorkshopEyeView {
                position: p.eye_position,
                forward: p.facing,
            });
    }

    pub(crate) fn refresh_marks(&mut self, world: &WorkshopWorldSnapshot, humans: &[u32]) {
        let sources = std::mem::take(&mut self.mark_sources);
        self.mark_views.clear();
        for (&id, source) in &sources {
            let ctx = EvalContext {
                world,
                event_player: source.event_player,
                attacker: None,
                victim: None,
                healer: None,
                critical: false,
                damage: 0.0,
                current_array_element: None,
                current_array_index: None,
            };
            let mut audience = self.eval_expr(&source.visible_to, &ctx).as_entities();
            audience.retain(|entity| humans.contains(entity));
            if audience.is_empty() {
                continue;
            }
            let place = self.eval_expr(&source.position, &ctx);
            let position = match place.as_entity() {
                Some(entity) => world
                    .players
                    .iter()
                    .find(|p| p.entity == entity)
                    .map(|p| p.position)
                    .unwrap_or_default(),
                None => place.as_vec3(),
            };
            let radius = match &source.radius {
                Some(e) => self.eval_expr(e, &ctx).as_f64(),
                None => 0.0,
            };
            let text = match &source.text {
                Some(e) => shown(&self.eval_expr(e, &ctx)),
                None => String::new(),
            };
            let color = rgba(&self.eval_expr(&source.color, &ctx));
            self.mark_views.push(WorkshopMarkView {
                id,
                audience,
                effect: source.effect.clone(),
                position,
                radius,
                scale: source.scale,
                clipped: source.clipped,
                text,
                color,
            });
        }
        self.mark_sources = sources;
    }
}
