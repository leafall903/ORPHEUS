//! The mod is used only to prepare the round. It is removed before the
//! baseline so that no script can pin a moving target or top up a health bar.
use super::observe::{self, Observed, Owned};
use super::*;
use crate::{control::LockstepClient, l3_client::hero_guid_hex, roster::hero_guid};
use orpheus_launcher::p5_input::WindowInputGuard;

#[derive(Deserialize)]
struct Snapshot {
    rooms: Vec<Room>,
    truncated: bool,
    #[serde(default)]
    faults: Vec<serde_json::Value>,
}

#[derive(Deserialize)]
struct Room {
    actors: Vec<serde_json::Value>,
    #[serde(default)]
    pets: Vec<Owned>,
    #[serde(default)]
    barriers: Vec<Owned>,
}

impl Room {
    fn load(rig: &HybridLiveRig) -> Result<Self, String> {
        let state = LockstepClient::get_rust_state(rig.debug_addr()?)?;
        let mut s: Snapshot =
            serde_json::from_value(state).map_err(|e| format!("debug state: {e}"))?;
        if s.truncated || !s.faults.is_empty() || s.rooms.len() != 1 {
            return Err(format!(
                "invalid debug state (truncated={}, faults={}, rooms={})",
                s.truncated,
                s.faults.len(),
                s.rooms.len()
            ));
        }
        s.rooms.pop().ok_or_else(|| "missing room".into())
    }

    fn objects(&self) -> impl Iterator<Item = &Owned> {
        // A barrier can also appear as a pet without its visibility flag.
        self.pets
            .iter()
            .filter(|pet| !self.barriers.iter().any(|b| b.entity == pet.entity))
            .chain(&self.barriers)
    }

    fn actors(&self) -> Result<Vec<Actor>, String> {
        self.actors
            .iter()
            .filter(|a| a["kind"] == "player")
            .map(|v| serde_json::from_value(v.clone()).map_err(|e| format!("debug player: {e}")))
            .collect()
    }
}

fn possession(w: &WireTelemetry) -> Option<u32> {
    let body = w.entities.get(&w.local_controller?)?.possessed_body?;
    (!w.entities.get(&body)?.destroyed).then_some(body)
}

#[derive(Clone, Copy)]
struct Seats {
    caster: Option<usize>,
    ally: usize,
    enemy: usize,
}

impl Seats {
    fn players(self, rig: &HybridLiveRig, room: &Room) -> Result<Option<View>, String> {
        let actors = room.actors()?;
        let Some(bodies) = rig
            .wire_peers
            .iter()
            .map(|slot| possession(&slot.game.telemetry))
            .collect::<Option<Vec<_>>>()
        else {
            return Ok(None);
        };
        let actor = |i: usize| actors.iter().find(|a| a.entity == bodies[i]).copied();
        let caster = match self.caster {
            Some(i) => actor(i),
            None => {
                let mut originals = actors.iter().filter(|a| !bodies.contains(&a.entity));
                let first = originals.next().copied();
                if originals.next().is_some() {
                    return Ok(None);
                }
                first
            }
        };
        Ok(match (caster, actor(self.ally), actor(self.enemy)) {
            (Some(caster), Some(ally), Some(enemy)) => Some(View {
                caster,
                ally,
                enemy,
            }),
            _ => None,
        })
    }

    fn owner(self, rig: &HybridLiveRig, view: View) -> [u32; 2] {
        let body = view.caster.entity;
        let controller = self
            .caster
            .and_then(|i| rig.wire_peers[i].game.telemetry.local_controller);
        [body, controller.unwrap_or(body)]
    }
}

fn assign(rig: &mut HybridLiveRig) -> Result<(Seats, Seats), String> {
    let original = rig.wait_for_protagonist_entity(Duration::from_secs(30))?;
    let actors = Room::load(rig)?.actors()?;
    let team = |body| {
        actors
            .iter()
            .find(|a| a.entity == body)
            .map(|a| a.team)
            .ok_or("missing team")
    };
    let human = team(original)?;
    let mut same = Vec::new();
    let mut opposite = Vec::new();
    for (index, p) in rig.wire_peers.iter().enumerate() {
        let id = possession(&p.game.telemetry).ok_or("missing wire player")?;
        if team(id)? == human {
            same.push(index)
        } else {
            opposite.push(index)
        }
    }
    // The lobby balances actual teams. The labels passed to start() are
    // requested roles and are insufficient evidence of team assignment.
    match (same.as_slice(), opposite.as_slice()) {
        (&[friendly], &[caster, partner]) => Ok((
            Seats {
                caster: None,
                ally: friendly,
                enemy: caster,
            },
            Seats {
                caster: Some(caster),
                ally: partner,
                enemy: friendly,
            },
        )),
        _ => Err("a balanced 2v2 room with three wire players is required".into()),
    }
}

fn pump(rig: &mut HybridLiveRig, input: impl Fn(usize) -> (u16, u16, i16)) -> Result<(), String> {
    for (i, p) in rig.wire_peers.iter_mut().enumerate() {
        let (buttons, yaw, pitch) = input(i);
        p.game.send_frame_with_messages(buttons, 0, 0, yaw, pitch)?;
    }
    std::thread::sleep(Duration::from_millis(14));
    for p in &mut rig.wire_peers {
        p.game.poll_drain()?;
        p.entity_wire = possession(&p.game.telemetry);
    }
    Ok(())
}

fn wait_for(
    rig: &mut HybridLiveRig,
    seats: Seats,
    stage: &str,
    ready: impl Fn(View, &Room) -> bool,
) -> Result<View, String> {
    let deadline = Instant::now() + Duration::from_secs(18);
    while Instant::now() < deadline {
        pump(rig, |_| (0, 0, 0))?;
        let room = Room::load(rig)?;
        if let Some(v) = seats.players(rig, &room)? {
            if v.caster.alive && v.ally.alive && v.enemy.alive && ready(v, &room) {
                return Ok(v);
            }
        }
    }
    Err(format!("timeout waiting for {stage}"))
}

fn once(rig: &HybridLiveRig, actions: &[String]) -> Result<(), String> {
    let lua = format!(
        "local done=false\nreturn {{abi=2,info={{name='HeroRounds',version='1.0'}},
        on_tick=function(ctx,dt) if done then return {{}} end
        done=true return {{{}}} end}}",
        actions.join(",")
    );
    rig.apply_lua_mod(&lua)?;
    Ok(())
}

fn switch(rig: &mut HybridLiveRig, seats: Seats, heroes: [u64; 3]) -> Result<View, String> {
    let current = wait_for(rig, seats, "living players", |_, _| true)?;
    let actors = [current.caster, current.ally, current.enemy];
    let actions: Vec<_> = actors
        .into_iter()
        .zip(heroes)
        .filter(|(actor, id)| actor.hero_guid != *id)
        .map(|(a, h)| {
            format!(
                "{{kind='set_hero',entity={},hero='{}'}}",
                a.entity,
                hero_guid_hex(h)
            )
        })
        .collect();
    if !actions.is_empty() {
        once(rig, &actions)?;
    }
    let changed = wait_for(rig, seats, "requested hero GUIDs and scripts", |v, _| {
        [v.caster, v.ally, v.enemy]
            .into_iter()
            .zip(heroes)
            .all(|(a, h)| a.hero_guid == h && a.script_active)
    })?;
    rig.clear_lua_mod()?;
    changed.validate(heroes[0])?;
    Ok(changed)
}

fn teleport(entity: u32, p: [f32; 3]) -> String {
    format!(
        "{{kind='teleport',entity={entity},position={{{:.4},{:.4},{:.4}}}}}",
        p[0], p[1], p[2]
    )
}

fn health(entity: u32, hp: f32) -> String {
    format!("{{kind='set_health',entity={entity},health={hp:.1}}}")
}

#[derive(Clone, Copy)]
pub(super) struct Lane {
    from: [f32; 3],
    target: [f32; 3],
    waiting: [f32; 3],
}

impl Lane {
    pub(super) fn new(
        rig: &HybridLiveRig,
        from: [f32; 3],
        target: [f32; 3],
    ) -> Result<Self, String> {
        // Reuse a known spawn away from the test lane. Without this, the
        // original client can overlap the wire caster after the first shot.
        let distance = |p| horizontal(p, from).min(horizontal(p, target));
        let waiting = Room::load(rig)?
            .actors()?
            .into_iter()
            .map(|a| a.position)
            .filter(|p| distance(*p) > 15.)
            .max_by(|a, b| distance(*a).total_cmp(&distance(*b)))
            .ok_or("missing a separate waiting spawn")?;
        Ok(Self {
            from,
            target,
            waiting,
        })
    }
}

fn arrange(
    rig: &mut HybridLiveRig,
    seats: Seats,
    cast: Cast,
    v: View,
    lane: Lane,
) -> Result<View, String> {
    let Lane {
        from,
        mut target,
        waiting,
    } = lane;
    let Cast(key, effect, _) = cast;
    let participants = [v.caster.entity, v.ally.entity, v.enemy.entity];
    let others: Vec<_> = Room::load(rig)?
        .actors()?
        .into_iter()
        .filter(|a| !participants.contains(&a.entity))
        .collect();
    let [idle] = others.as_slice() else {
        return Err("expected one idle player".into());
    };
    let mut actions = vec![format!(
        "{{kind='reset_cooldowns',entity={}}}",
        v.caster.entity
    )];
    actions.push(teleport(idle.entity, waiting));
    if key == Key::Ultimate {
        actions.push(format!(
            "{{kind='set_ult_charge',entity={},percent=100.0}}",
            v.caster.entity
        ));
    }
    if seats.caster.is_none() {
        let yaw = v.caster.yaw as f32 * std::f32::consts::TAU / 65536.;
        let pitch = v.caster.pitch as f32 * std::f32::consts::TAU / 65536.;
        if pitch.abs() > 0.18 {
            return Err("retail aim is too steep for the grounded lane".into());
        }
        target = [from[0] + 4. * yaw.sin(), from[1], from[2] + 4. * yaw.cos()];
    }
    let fraction = if matches!(effect, Effect::Regenerate | Effect::Aura | Effect::Primal) {
        0.45
    } else {
        1.
    };
    let forward = |axis: usize| from[axis] + fraction * (target[axis] - from[axis]);
    let front = [forward(0), target[1], forward(2)];
    let back = [
        from[0] - 0.42 * (target[0] - from[0]),
        from[1],
        from[2] - 0.42 * (target[2] - from[2]),
    ];
    let (ally, enemy) = if effect == Effect::Field {
        // The enemy has a direct shot at the wounded ally, clear of the caster.
        (
            [
                (from[0] + front[0]) * 0.5,
                front[1],
                (from[2] + front[2]) * 0.5,
            ],
            front,
        )
    } else if effect.targets_ally() {
        (front, back)
    } else {
        (back, front)
    };
    let wounded = matches!(
        effect,
        Effect::Leech | Effect::Repair | Effect::Stasis | Effect::Regenerate
    );
    let mut setup = Vec::new();
    for (actor, point, hurt) in [
        (v.caster, from, wounded),
        (v.ally, ally, effect.targets_ally()),
        (v.enemy, enemy, false),
    ] {
        let hp = if hurt {
            actor.max_health * 0.5
        } else {
            actor.max_health
        };
        actions.push(teleport(actor.entity, point));
        actions.push(health(actor.entity, hp));
        setup.push((point, hp));
    }
    once(rig, &actions)?;
    wait_for(rig, seats, "placement, health and charge", |v, _| {
        [v.caster, v.ally, v.enemy]
            .into_iter()
            .zip(&setup)
            .all(|(actor, (p, hp))| {
                horizontal(actor.position, *p) < 0.6
                    && (actor.position[1] - p[1]).abs() < 0.85
                    && (actor.health - hp).abs() < 1.
            })
            && (key != Key::Ultimate || v.caster.ult_charge.is_some_and(|n| n >= 99.))
    })?;
    rig.clear_lua_mod()?;
    // Drain setup packets before measuring the action. Require two clean
    // samples to exclude spawn protection and transient input from a swap.
    for _ in 0..5 {
        pump(rig, |_| (0, 0, 0))?;
    }
    let ready = |v: View, _: &Room| {
        !v.caster.invulnerable
            && !v.enemy.invulnerable
            && !v.ally.invulnerable
            && v.caster.buttons == 0
            && !v.enemy.sleeping
            && !v.enemy.stunned
            && !v.enemy.anti_heal
    };
    wait_for(rig, seats, "protection to expire", ready)?;
    let baseline = wait_for(rig, seats, "stable baseline", ready)?;
    if !Room::load(rig)?.actors()?.iter().any(|a| {
        a.entity == idle.entity
            && horizontal(a.position, from) > 12.
            && horizontal(a.position, target) > 12.
    }) {
        return Err("idle player remains in the test lane".into());
    }
    baseline.validate(v.caster.hero_guid)?;
    for (actor, (p, hp)) in [baseline.caster, baseline.ally, baseline.enemy]
        .into_iter()
        .zip(&setup)
    {
        if horizontal(actor.position, *p) > 0.75 || (actor.health - hp).abs() > 1. {
            return Err("setup drifted before cast".into());
        }
    }
    Ok(baseline)
}

/// One shot from the same independent marksman before and after deployment.
/// Neither a critical hit nor an extra bullet is a valid damage comparison.
#[derive(Clone, Copy)]
struct TestShot {
    shooter: usize,
    victim: u32,
    aim: (u16, i16),
    normal: f32,
}

impl TestShot {
    fn measured(self, rig: &HybridLiveRig) -> Result<f32, String> {
        let events = &rig.wire_peers[self.shooter].game.telemetry.hits;
        match events.as_slice() {
            [hit] if hit.target == self.victim && !hit.critical && !hit.killed && hit.dealt > 0 => {
                Ok(hit.dealt as f32)
            }
            _ => Err(format!(
                "expected one confirmed nonlethal body shot against {}, got {events:?}",
                self.victim
            )),
        }
    }

    fn calibrate(
        rig: &mut HybridLiveRig,
        seats: Seats,
        effect: Effect,
        before: View,
    ) -> Result<(View, Self), String> {
        let (shooter, source, victim) = if effect == Effect::Matrix {
            (seats.ally, before.ally, before.enemy)
        } else {
            (seats.enemy, before.enemy, before.ally)
        };
        let mut chest = victim.position;
        chest[1] += 1.;
        let aim = aim_angles(source.position, chest);
        let mut shot = Self {
            shooter,
            victim: victim.entity,
            aim,
            normal: 0.,
        };
        rig.wire_peers[shooter].game.telemetry.clear_events();
        for i in 0..24 {
            pump(rig, |peer| {
                if peer == shooter {
                    (if i < 6 { Key::Primary.mask() } else { 0 }, aim.0, aim.1)
                } else {
                    (0, 0, 0)
                }
            })?;
        }
        let after = wait_for(rig, seats, "body-shot calibration", |v, _| {
            let target = if effect == Effect::Matrix {
                v.enemy
            } else {
                v.ally
            };
            target.entity == victim.entity && target.health < victim.health
        })?;
        shot.normal = shot.measured(rig)?;
        let target = if effect == Effect::Matrix {
            after.enemy
        } else {
            after.ally
        };
        if (victim.health - target.health - shot.normal).abs() >= 1.
            || (effect == Effect::Field && target.health > shot.normal)
        {
            return Err("invalid calibration damage or insufficient pressure for field".into());
        }
        after.validate(before.caster.hero_guid)?;
        Ok((after, shot))
    }
}

fn fire(
    rig: &mut HybridLiveRig,
    seats: Seats,
    cast: Cast,
    before: View,
    comparison: Option<TestShot>,
) -> Result<Observed, String> {
    let observer = seats.ally;
    let c = before.caster;
    let owner = seats.owner(rig, before);
    let mut prior: BTreeSet<_> = Room::load(rig)?.objects().map(|p| p.entity).collect();
    let mut target = if cast.1.targets_ally() {
        before.ally.position
    } else {
        before.enemy.position
    };
    if cast.1 == Effect::Matrix {
        // Put the plane between the allied marksman and the target.
        target[0] = (c.position[0] + target[0]) * 0.5;
        target[2] = (c.position[2] + target[2]) * 0.5;
    }
    if !cast.1.floor_aim() {
        target[1] += 1.;
    }
    let (yaw, pitch) = aim_angles(c.position, target);
    let mut reverse = c.position;
    reverse[1] += 1.;
    let counter_aim = aim_angles(before.enemy.position, reverse);
    let actor_wire = |rig: &HybridLiveRig| rig.wire_peers[observer].game.telemetry.server_tick;
    for p in &mut rig.wire_peers {
        p.game.poll_drain()?;
        p.game.telemetry.clear_events();
    }
    let baseline = observe::counters(&rig.wire_peers[observer].game.telemetry, c.entity);
    let mut input = WindowInputGuard::new(rig.client_pid());
    let mut held = false;
    let mut seen = Observed::default();
    let start = actor_wire(rig);
    let deadline = Instant::now() + Duration::from_millis(3000 + u64::from(cast.2) * 65);
    let mut last = None;
    let mut observed_input = false;
    while Instant::now() < deadline {
        let tick = actor_wire(rig).saturating_sub(start);
        let buttons = cast.buttons(tick);
        if seats.caster.is_none() && held != (buttons != 0) {
            held = buttons != 0;
            let changed = if held {
                input.press_mouse(false)
            } else {
                input.release_mouse(false)
            };
            changed.map_err(|e| format!("original client primary: {e}"))?;
        }
        pump(rig, |i| {
            if Some(i) == seats.caster {
                return (buttons, yaw, pitch);
            }
            if let Some(shot) = comparison.filter(|shot| i == shot.shooter) {
                let trigger = if (98..106).contains(&tick) {
                    Key::Primary.mask()
                } else {
                    0
                };
                return (trigger, shot.aim.0, shot.aim.1);
            }
            if i == seats.enemy
                && matches!(cast.1, Effect::Dome | Effect::Panel)
                && (60..76).contains(&tick)
            {
                return (Key::Primary.mask(), counter_aim.0, counter_aim.1);
            }
            (0, 0, 0)
        })?;
        if last == Some(tick) {
            continue;
        }
        last = Some(tick);
        let room = Room::load(rig)?;
        let current = seats
            .players(rig, &room)?
            .ok_or("lost participant during input")?;
        seen.samples.push(current);
        observed_input |= current.caster.buttons & u32::from(cast.0.mask()) != 0;
        if !observed_input {
            prior.extend(room.objects().map(|obj| obj.entity));
        }
        seen.record_objects(
            room.objects(),
            &prior,
            owner,
            &rig.wire_peers[observer].game.telemetry,
        );
        if tick >= cast.2 {
            break;
        }
    }
    if last.is_none_or(|tick| tick < cast.2) {
        return Err("wire frame clock stalled".into());
    }
    for _ in 0..4 {
        pump(rig, |_| (0, 0, 0))?;
    }
    if let Some(shot) = comparison {
        seen.test_shots = Some([shot.normal, shot.measured(rig)?]);
    }
    seen.delivery = observe::delivery(
        before,
        seats.caster.map(|i| &rig.wire_peers[i].game.telemetry),
        &rig.wire_peers[observer].game.telemetry,
        &rig.wire_peers[seats.enemy].game.telemetry,
        baseline,
    );
    let (side0, side1) = if c.team == 0 {
        (c.entity, before.enemy.entity)
    } else {
        (before.enemy.entity, c.entity)
    };
    for viewer in [observer, seats.enemy] {
        rig.assert_team_coloring(viewer, &[side0], &[side1])?;
    }
    Ok(seen)
}

fn cleanup(rig: &mut HybridLiveRig, seats: Seats, seen: &Observed) -> Result<(), String> {
    let replacement = hero_guid("soldier");
    switch(
        rig,
        seats,
        [replacement, hero_guid("cassidy"), hero_guid("roadhog")],
    )?;
    wait_for(rig, seats, "old deployables to retire", |_, room| {
        !room
            .objects()
            .any(|obj| seen.created.contains_key(&obj.entity))
    })?;
    for _ in 0..8 {
        pump(rig, |_| (0, 0, 0))?;
    }
    let view = &rig.wire_peers[seats.ally].game.telemetry;
    if seen
        .visible
        .iter()
        .any(|id| view.entities.get(id).is_some_and(|e| !e.destroyed))
    {
        return Err("observer retained an old deployment after hero swap".into());
    }
    rig.assert_zero_vm_kills()
}

pub(super) fn play(
    rig: &mut HybridLiveRig,
    round: &Round,
    lane: Lane,
    report: &mut Vec<String>,
) -> Result<(), String> {
    let (original, wire) = assign(rig)?;
    let primary = Cast(Key::Primary, round.primary, 75);
    let sequence = std::iter::once((original, primary))
        .chain(round.casts.iter().copied().map(|cast| (wire, cast)));
    let mut errors = Vec::new();
    for (seats, cast) in sequence {
        let label = format!("{} {:?} {:?}", round.id(), cast.0, cast.1);
        let v = switch(
            rig,
            seats,
            [
                hero_guid(&round.hero),
                hero_guid("cassidy"),
                if cast.1 == Effect::Field {
                    hero_guid("cassidy")
                } else {
                    hero_guid("roadhog")
                },
            ],
        )
        .map_err(|e| format!("{label} hero setup: {e}"))?;
        let baseline =
            arrange(rig, seats, cast, v, lane).map_err(|e| format!("{label} setup: {e}"))?;
        let (baseline, comparison) = if cast.1.test_shot() {
            let (view, shot) = TestShot::calibrate(rig, seats, cast.1, baseline)
                .map_err(|e| format!("{label} calibration: {e}"))?;
            (view, Some(shot))
        } else {
            (baseline, None)
        };
        let mut seen = fire(rig, seats, cast, baseline, comparison)
            .map_err(|e| format!("{label} input: {e}"))?;
        let mut verdict = seen.check(baseline, cast);
        let mut observation = seen.summary(baseline);
        if verdict.is_ok() && matches!(cast.1, Effect::Phase | Effect::Stasis | Effect::Transform) {
            // No Lua reset or swap between exit and the next actual attack.
            let after = *seen.samples.last().ok_or("missing exit state")?;
            let attack = Cast(Key::Primary, Effect::Damage, 75);
            let restored =
                fire(rig, seats, attack, after, None).map_err(|e| format!("{label} exit: {e}"))?;
            verdict = restored
                .check(after, attack)
                .map_err(|e| format!("exit fire: {e}"));
            observation.push_str(&format!(" exit=[{}]", restored.summary(after)));
        }
        if verdict.is_ok() && matches!(cast.1, Effect::Dome | Effect::Wall) {
            // Retain the same body. Old deployments belong to the new baseline.
            let after = *seen.samples.last().ok_or("missing deployment state")?;
            let steady = arrange(rig, seats, cast, after, lane)
                .map_err(|e| format!("{label} repeat setup: {e}"))?;
            if steady.caster.entity != baseline.caster.entity
                || steady.caster.generation != baseline.caster.generation
            {
                return Err(format!("{label} caster changed before repeat"));
            }
            let recast =
                fire(rig, seats, cast, steady, None).map_err(|e| format!("{label} repeat: {e}"))?;
            verdict = recast
                .check(steady, cast)
                .map_err(|e| format!("repeat: {e}"));
            observation.push_str(&format!(" recast=[{}]", recast.summary(steady)));
            seen.created.extend(recast.created);
            seen.visible.extend(recast.visible);
        }
        cleanup(rig, seats, &seen).map_err(|e| format!("{label} cleanup: {e}"))?;
        match verdict {
            Ok(()) => report.push(format!("{label} PASS {observation}")),
            Err(reason) => {
                report.push(format!("{label} FAIL {reason} {observation}"));
                errors.push(format!("{label} {reason}"));
            }
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}
