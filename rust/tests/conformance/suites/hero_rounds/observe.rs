//! Observe only changes made after setup. A live room, an input bit or a
//! generic script update on its own cannot satisfy a combat expectation.
use super::*;

#[derive(Deserialize, Debug, Clone)]
pub(super) struct Owned {
    pub entity: u32,
    pub owner: u32,
    pub definition: u64,
    #[serde(alias = "center")]
    pub position: [f32; 3],
    #[serde(default)]
    pub solid_wall: bool,
    #[serde(default)]
    pub hidden_by_script: bool,
    pub health: Option<f32>,
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Delivery {
    pub launches: usize,
    pub animation: usize,
    pub hit: bool,
    pub healed: bool,
    pub false_elimination: bool,
    pub voices: [usize; 3],
}

fn voices(wire: &WireTelemetry, speaker: u32, listener: u32) -> usize {
    wire.voices
        .iter()
        .filter(|v| {
            v.speaker == speaker && v.listener == listener && v.stimulus != 0 && v.line != 0
        })
        .count()
}

pub(super) fn counters(observer: &WireTelemetry, entity: u32) -> (usize, usize) {
    observer
        .entities
        .get(&entity)
        .map(|body| (body.projectile_launches, body.anim_chunks))
        .unwrap_or_default()
}

pub(super) fn delivery(
    before: View,
    caster: Option<&WireTelemetry>,
    ally: &WireTelemetry,
    enemy: &WireTelemetry,
    baseline: (usize, usize),
) -> Delivery {
    let (c, a, e) = (
        before.caster.entity,
        before.ally.entity,
        before.enemy.entity,
    );
    let (launches, animation) = counters(ally, c);
    Delivery {
        launches: launches.saturating_sub(baseline.0),
        animation: animation.saturating_sub(baseline.1),
        hit: enemy
            .damage_received
            .iter()
            .any(|h| h.source == c && h.victim == e && h.dealt > 0.)
            || caster.is_some_and(|w| w.hits.iter().any(|h| h.target == e && h.dealt > 0)),
        healed: caster.is_some_and(|w| {
            w.heal_confirms
                .iter()
                .any(|h| h.target == a && h.amount > 0)
                && w.heal_events
                    .iter()
                    .any(|h| h.target == a && h.healer == c && h.amount > 0)
        }),
        false_elimination: [Some(ally), Some(enemy), caster]
            .into_iter()
            .flatten()
            .any(|w| {
                w.eliminations
                    .iter()
                    .any(|n| n.victim == a || n.victim == c)
            }),
        voices: [
            caster.map_or(0, |w| voices(w, c, c)),
            voices(ally, c, a),
            voices(enemy, c, e),
        ],
    }
}

#[derive(Default)]
pub(super) struct Observed {
    pub samples: Vec<View>,
    pub delivery: Delivery,
    pub created: BTreeMap<u32, [f32; 3]>,
    pub visible: BTreeSet<u32>,
    pub visible_pair: bool,
    pub distinct_pads: bool,
    pub test_shots: Option<[f32; 2]>,
    pub solid: usize,
    pub companion_travel: f32,
    pub barrier_damaged: bool,
    pub shield_hp: BTreeMap<u32, f32>,
}

impl Observed {
    pub fn record_objects<'a>(
        &mut self,
        objects: impl Iterator<Item = &'a Owned>,
        baseline: &BTreeSet<u32>,
        owner: [u32; 2],
        observer: &WireTelemetry,
    ) {
        let mut live = BTreeMap::new();
        let mut columns = BTreeSet::new();
        for obj in objects {
            if obj.entity == 0
                || obj.definition == 0
                || obj.hidden_by_script
                || baseline.contains(&obj.entity)
                || !owner.contains(&obj.owner)
            {
                continue;
            }
            let start = self.created.entry(obj.entity).or_insert(obj.position);
            self.companion_travel = self.companion_travel.max(horizontal(*start, obj.position));
            if let Some(hp) = obj.health {
                let original = self.shield_hp.entry(obj.entity).or_insert(hp);
                self.barrier_damaged |= hp < *original;
            }
            if observer
                .entities
                .get(&obj.entity)
                .is_some_and(|e| !e.destroyed)
            {
                self.visible.insert(obj.entity);
                if obj.solid_wall {
                    columns.insert(obj.entity);
                }
                live.insert(obj.entity, obj);
            }
        }
        for (id, obj) in &live {
            for other in live.range(..id).map(|(_, p)| p) {
                if obj.definition == other.definition && obj.owner == other.owner {
                    self.visible_pair = true;
                    self.distinct_pads |= horizontal(obj.position, other.position) > 2.;
                }
            }
        }
        self.solid = self.solid.max(columns.len());
    }

    pub fn summary(&self, before: View) -> String {
        let mut low = before.enemy.health;
        let mut high = before.ally.health;
        let mut buttons = 0;
        for v in &self.samples {
            low = low.min(v.enemy.health);
            high = high.max(v.ally.health);
            buttons |= v.caster.buttons;
        }
        format!(
            "samples={} buttons={buttons:#x} enemy_hp={:.1}/{low:.1} ally_hp={:.1}/{high:.1} owned={} visible={} comparison={:?} wire={:?}",
            self.samples.len(),
            before.enemy.health,
            before.ally.health,
            self.created.len(),
            self.visible.len(),
            self.test_shots,
            self.delivery
        )
    }

    pub fn check(&self, before: View, cast: Cast) -> Result<(), String> {
        let Cast(key, effect, _) = cast;
        let mut active = false;
        let mut presses = 0;
        let mut follow_up = false;
        let mut saw_release = false;
        let mut action = Vec::new();
        for v in &self.samples {
            let same_body = |a: Actor, b: Actor| {
                a.entity == b.entity
                    && a.generation == b.generation
                    && a.hero_guid == b.hero_guid
                    && a.team == b.team
            };
            if !same_body(v.caster, before.caster)
                || !same_body(v.ally, before.ally)
                || !same_body(v.enemy, before.enemy)
                || !v.caster.alive
                || !v.caster.script_active
            {
                return Err("player identity, team or caster script lost during cast".into());
            }
            let pressed = v.caster.buttons & u32::from(key.mask()) != 0;
            if pressed && !active {
                presses += 1;
            }
            if active && !pressed {
                saw_release = true;
            }
            active = pressed;
            if presses == 0 {
                if v.enemy.health != before.enemy.health
                    || v.ally.health != before.ally.health
                    || v.caster.health != before.caster.health
                {
                    return Err("health changed before observed input".into());
                }
                continue;
            }
            if v.caster.buttons & 1 != 0 && (saw_release || key == Key::Secondary) {
                follow_up = true;
            }
            if (effect != Effect::Field && v.ally.health + 0.01 < before.ally.health)
                || !v.ally.alive
            {
                return Err("friendly health loss during cast".into());
            }
            action.push(*v);
        }
        if presses == 0 || !saw_release || active {
            return Err(format!("missing press or release for {key:?}"));
        }
        if (effect.needs_confirm()
            || matches!(
                effect,
                Effect::Scoped
                    | Effect::ScopedHeal
                    | Effect::Transform
                    | Effect::Tank
                    | Effect::Primal
            ))
            && !follow_up
        {
            return Err("follow-up fire was not observed".into());
        }
        if matches!(effect, Effect::Turret | Effect::Transform) && presses < 2 {
            return Err(format!("missing second {effect:?} input"));
        }
        if self.delivery.false_elimination {
            return Err("unexpected friendly elimination notice".into());
        }
        if key == Key::Ultimate {
            if !before.caster.ult_charge.is_some_and(|v| v >= 99.)
                || !action
                    .iter()
                    .any(|v| v.caster.ult_charge.is_some_and(|n| n < 99.))
            {
                return Err("ultimate charge did not transition".into());
            }
            if self.delivery.voices.contains(&0) {
                return Err("missing caster, ally or enemy voice delivery for ultimate".into());
            }
        }
        self.check_effect(before, effect, &action)
    }

    fn check_effect(&self, b: View, effect: Effect, action: &[View]) -> Result<(), String> {
        use Effect::*;
        let end = action.last().ok_or("missing action samples")?;
        let d = self.delivery;
        let damage = action.iter().any(|v| v.enemy.health < b.enemy.health - 0.1);
        let heal = action.iter().any(|v| v.ally.health > b.ally.health + 0.1);
        let self_heal = action
            .iter()
            .any(|v| v.caster.health > b.caster.health + 0.1);
        let immune = action.iter().any(|v| v.caster.invulnerable);
        let spawn = !self.visible.is_empty();
        let controlled = action.iter().any(|v| v.enemy.stunned);
        let displace = action.iter().any(|v| {
            horizontal(v.enemy.position, b.enemy.position) > 0.4
                || v.enemy.position[1] - b.enemy.position[1] > 0.4
        });
        let moved = |min| {
            action
                .iter()
                .any(|v| horizontal(v.caster.position, b.caster.position) > min)
        };
        let hit = damage && d.hit;
        let ok = match effect {
            Damage | Scoped => hit,
            Leech => hit && self_heal,
            Phase => {
                action
                    .iter()
                    .any(|v| v.caster.invulnerable && v.caster.cc_immune)
                    && !end.caster.invulnerable
                    && !end.caster.cc_immune
            }
            Stasis => immune && self_heal && !end.caster.invulnerable,
            Relocate => moved(2.) && !end.caster.invulnerable,
            AreaDamage => hit,
            Rise => action
                .iter()
                .any(|v| v.caster.position[1] > b.caster.position[1] + 1.),
            Dome => spawn && self.barrier_damaged && end.caster.health >= b.caster.health,
            Primal => {
                action
                    .iter()
                    .any(|v| v.caster.max_health > b.caster.max_health)
                    && hit
                    && displace
                    && end.caster.max_health == b.caster.max_health
            }
            Recoil => hit && moved(0.4) && displace,
            FusedBlast => damage && d.launches > 0,
            Companion => spawn && self.companion_travel > 0.3 && damage,
            Repair => self_heal && !damage,
            Transform => {
                action
                    .iter()
                    .any(|v| v.caster.incoming_damage_mult < b.caster.incoming_damage_mult)
                    && hit
                    && end.caster.incoming_damage_mult == b.caster.incoming_damage_mult
            }
            Tank => {
                hit && d.launches > 0
                    && action
                        .iter()
                        .any(|v| v.caster.incoming_damage_mult < b.caster.incoming_damage_mult)
                    && end.caster.incoming_damage_mult == b.caster.incoming_damage_mult
            }
            ProjectileHit | ChargedOrb => hit && d.launches > 0,
            Wall => spawn && self.solid >= 2,
            Freeze => controlled && damage,
            Displace => displace && !damage,
            Salvo => hit && d.launches >= 2,
            Turret => self.visible_pair,
            Pads => self.distinct_pads,
            Panel => spawn && self.barrier_damaged,
            Heal | ScopedHeal => heal && d.healed && !damage && !d.hit,
            Sleep => action.iter().any(|v| v.enemy.sleeping),
            AntiHeal => damage && action.iter().any(|v| v.enemy.anti_heal),
            Boost => action
                .iter()
                .any(|v| v.ally.incoming_damage_mult < b.ally.incoming_damage_mult),
            Amplify => action
                .iter()
                .any(|v| v.enemy.incoming_damage_mult > b.enemy.incoming_damage_mult),
            Aura => heal && immune && !action.iter().any(|v| v.ally.invulnerable),
            Regenerate => heal && self_heal && !damage,
            Field => {
                spawn
                    && self.test_shots.is_some_and(|[normal, protected]| {
                        // The same unmitigated shot would have killed the ally.
                        normal >= b.ally.health
                            && protected > 0.
                            && protected < normal
                            && end.ally.health > 0.
                            && !end.ally.invulnerable
                            && (b.ally.health - end.ally.health - protected).abs() < 1.
                    })
            }
            Matrix => {
                spawn
                    && self.test_shots.is_some_and(|[normal, boosted]| {
                        normal > 0.
                            && boosted > normal
                            && (b.enemy.health - end.enemy.health - boosted).abs() < 1.
                    })
            }
        };
        if !ok {
            return Err(format!("missing {effect:?} outcome"));
        }
        if d.animation == 0 && d.launches == 0 && !spawn {
            return Err("observer received no caster script, projectile or owned entity".into());
        }
        Ok(())
    }
}
