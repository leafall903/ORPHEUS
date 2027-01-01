//! Workshop texts and effects, drawn by the presenters the game ships for them.
//!
//! In-world and HUD texts are root instances on the game mode entity. An effect is an entity of
//! its own with one instance. The scripts re-evaluate on the server, so the client only gets the
//! evaluated values.

use super::*;
use crate::bits::BitWriter;
use crate::game_combat::WorkshopMessage;
use crate::script_graph::{Graph, GraphStore};
use crate::script_snapshot_wire::{PresenterChange, presenter_delta};
use crate::script_wire::{self, Instance, Layout, Value, Variables};
use orpheus_workshop::{WorkshopHudView, WorkshopMarkView, WorkshopVm};

const NOTICE_PRESENTER: &str = "STUStatescriptStateUXPresenter";
const EFFECT_DEFINITION: u64 = 0x0400_0000_0000_304A;
/// Entity numbers below the first player's, free in every room.
const EFFECT_WIRES: std::ops::Range<u32> = 0xa000_0010..0xa000_00e0;
/// Instance numbers above the mode's own scripts.
const FIRST_TEXT: u16 = 1000;
const TEXT_COUNT: u16 = 4096;
/// Instance numbers for messages, after the texts.
const FIRST_NOTICE: u16 = FIRST_TEXT + TEXT_COUNT;
const NOTICE_COUNT: u16 = 64;
/// The feed's own limits: lines at once, time on screen, and the fade at the end of it.
const NOTICES_SHOWN: usize = 4;
const NOTICE_TIME: Duration = Duration::from_secs(3);
const NOTICE_FADE: Duration = Duration::from_millis(200);
/// Rough size of one update, in characters, that still fits an entity record.
const UPDATE_BUDGET: usize = 700;
/// Texts taken away in one update.
const MAX_REMOVALS: usize = 32;

const IDENTIFIER: u64 = 0x0D80_0000_0000_0000;
/// The effect is not re-evaluated by the client.
const REEVALUATE_NONE: u64 = 0x506A;
const CLIP: u64 = 0x51F1;
const DO_NOT_CLIP: u64 = 0x51F2;

// Variables with values the server already evaluated.
const VIEWERS: u32 = 29765;
const TEXT: u32 = 29766;
const TEXT_COLOR: u32 = 32711;
const HEADER: u32 = 29776;
const SUBHEADER: u32 = 29777;
const HEADER_COLOR: u32 = 32712;
const SUBHEADER_COLOR: u32 = 32713;
const SORT_ORDER: u32 = 29775;
const LOCATION: u32 = 18316;
const TEXT_POSITION: u32 = 29769;
const CLIPPING: u32 = 20991;
/// Text scale and effect radius.
const SIZE: u32 = 2101;
const NOTICE_TEXT: u32 = 2464;
const NOTICE_LEAVING: u32 = 22752;
const NOTICE_HAS_SCORE: u32 = 22753;
const EFFECT_VIEWERS: u32 = 20176;
const EFFECT_KIND: u32 = 20641;
const EFFECT_COLOR: u32 = 145;
const EFFECT_POSITION: u32 = 1629;
const REEVALUATION: u32 = 20640;

/// The script that takes these variables. Each set below belongs to one script of the game.
fn presenter_with<'a>(graphs: &'a GraphStore, variables: &[u32]) -> Option<&'a Graph> {
    graphs.find_graph(|graph| {
        variables
            .iter()
            .all(|wanted| graph.sync_vars.iter().any(|var| var.0 == Some(*wanted)))
    })
}

/// The game's named colours with the values the Workshop VM gives them.
const COLORS: [([u8; 3], u64); 17] = [
    ([255, 255, 255], 0x50AD),
    ([255, 255, 0], 0x50AB),
    ([0, 200, 0], 0x50AC),
    ([161, 73, 197], 0x534F),
    ([230, 30, 30], 0x50A7),
    ([60, 110, 255], 0x50A8),
    ([41, 183, 255], 0x4D4F),
    ([234, 35, 61], 0x4D50),
    ([0, 234, 234], 0x5B37),
    ([255, 135, 0], 0x5B38),
    ([108, 190, 244], 0x5B39),
    ([0, 230, 151], 0x5B3A),
    ([160, 232, 27], 0x5B3B),
    ([0, 0, 0], 0x81E2),
    ([255, 0, 126], 0x81E3),
    ([100, 50, 255], 0x81E4),
    ([127, 127, 127], 0x81E5),
];

fn identifier(id: u64) -> Value {
    Value::Asset(IDENTIFIER | id)
}

/// The nearest named colour: `Custom Color` has no known wire form yet.
fn color([r, g, b, _]: [u8; 4]) -> Value {
    let distance = |other: [u8; 3]| -> u32 {
        [r, g, b]
            .into_iter()
            .zip(other)
            .map(|(a, b)| u32::from(a.abs_diff(b)).pow(2))
            .sum()
    };
    let nearest = COLORS.iter().min_by_key(|(rgb, _)| distance(*rgb));
    identifier(nearest.map_or(0x50AD, |&(_, id)| id))
}

fn effect_kind(name: &str) -> Option<u64> {
    Some(match name {
        "sphere" => 0x50A3,
        "light shaft" => 0x50A4,
        "orb" => 0x50A5,
        "ring" => 0x5346,
        "cloud" => 0x5347,
        "sparkles" => 0x5348,
        "good aura" => 0x5349,
        "bad aura" => 0x534A,
        "energy sound" => 0x55AA,
        "pick-up sound" => 0x55FA,
        "good aura sound" => 0x55FB,
        "bad aura sound" => 0x55FC,
        "sparkles sound" => 0x55FD,
        "smoke sound" => 0x55FE,
        "decal sound" => 0x55FF,
        "beacon sound" => 0x5600,
        _ => return None,
    })
}

fn hud_variables(view: &WorkshopHudView, viewers: &Value) -> Variables {
    let location = match view.location.to_ascii_lowercase().as_str() {
        "top" => 0x51F5,
        "right" => 0x51F6,
        _ => 0x51F4,
    };
    Variables::from([
        (VIEWERS, viewers.clone()),
        (HEADER, Value::String(view.header.clone())),
        (SUBHEADER, Value::String(view.subheader.clone())),
        (TEXT, Value::String(view.text.clone())),
        (HEADER_COLOR, color(view.header_color)),
        (SUBHEADER_COLOR, color(view.subheader_color)),
        (TEXT_COLOR, color(view.text_color)),
        (SORT_ORDER, Value::Float(view.sort)),
        (LOCATION, identifier(location)),
    ])
}

fn text_variables(view: &WorkshopMarkView, viewers: &Value) -> Variables {
    Variables::from([
        (VIEWERS, viewers.clone()),
        (TEXT, Value::String(view.text.clone())),
        (TEXT_COLOR, color(view.color)),
        (TEXT_POSITION, Value::Vector(view.position)),
        (SIZE, Value::Float(view.scale)),
        (
            CLIPPING,
            identifier(if view.clipped { CLIP } else { DO_NOT_CLIP }),
        ),
    ])
}

fn effect_variables(view: &WorkshopMarkView, viewers: &Value) -> Option<Variables> {
    Some(Variables::from([
        (EFFECT_VIEWERS, viewers.clone()),
        (EFFECT_KIND, identifier(effect_kind(&view.effect)?)),
        (EFFECT_COLOR, color(view.color)),
        (EFFECT_POSITION, Value::Vector(view.position)),
        (SIZE, Value::Float(view.radius)),
        (REEVALUATION, identifier(REEVALUATE_NONE)),
    ]))
}

/// Payloads of the replicated states that start the client's drawing chain, by remote slot.
fn running_states(graph: &Graph) -> io::Result<BTreeMap<usize, BitWriter>> {
    let mut states = BTreeMap::new();
    for (slot, node) in graph.remote_nodes.iter().enumerate() {
        let Some(node) = node.and_then(|position| graph.node(position)) else {
            continue;
        };
        let mut payload = BitWriter::new();
        match node.class.as_str() {
            crate::schema::classes::OPENING_GUIDANCE_STATE => {
                payload.bit(true); // a pulse the client has not seen
                payload.bits(1, 8).map_err(invalid)?;
            }
            crate::schema::classes::MODE_ASSET_DESCRIPTOR
            | crate::schema::classes::OBJECTIVE_OVERLAY_STATE
            | crate::schema::classes::STATE_CLASS_1B2CD7F2
            | "STUStatescriptStateDataFlowMapping" => {}
            _ => continue,
        }
        states.insert(slot, payload);
    }
    Ok(states)
}

/// Values of `now` that differ from `before`; the two always hold the same variables.
fn changed(before: &Variables, now: &Variables) -> Variables {
    now.iter()
        .filter(|(id, value)| before.get(*id) != Some(*value))
        .map(|(&id, value)| (id, value.clone()))
        .collect()
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum TextKey {
    Hud(u32),
    World(u32),
}

struct SentText {
    instance: u16,
    variables: Variables,
}

struct SentEffect {
    wire: u32,
    stream: Stream,
    /// Empty until the first script frame.
    variables: Variables,
}

struct Notice {
    instance: u16,
    ends: Duration,
    leaving: bool,
}

/// What this viewer has been sent.
#[derive(Default)]
pub(in crate::game_replication) struct WorkshopUi {
    texts: BTreeMap<TextKey, SentText>,
    next_text: u16,
    clock: u64,
    effects: BTreeMap<u32, SentEffect>,
    /// Entities to destroy once their create has arrived.
    retired: Vec<u32>,
    next_effect: u32,
    /// Messages on screen, oldest first.
    notices: Vec<Notice>,
    next_notice: u16,
    /// The newest message this viewer was sent or came too late for.
    last_message: Option<u64>,
}

impl WorkshopUi {
    /// A whole mode frame replaced every instance on the mode entity.
    pub(super) fn forget_texts(&mut self) {
        self.texts.clear();
        self.notices.clear();
    }

    pub(super) fn effect_stream(&self, wire: u32) -> Option<&Stream> {
        self.effects
            .values()
            .find(|effect| effect.wire == wire)
            .map(|effect| &effect.stream)
    }

    pub(super) fn effect_arrived(&mut self, wire: u32, last: u32) {
        if let Some(effect) = self.effects.values_mut().find(|e| e.wire == wire) {
            effect.stream.arrived(last);
        }
    }

    fn free_text(&mut self) -> u16 {
        loop {
            let id = FIRST_TEXT + self.next_text;
            self.next_text = (self.next_text + 1) % TEXT_COUNT;
            if self.texts.values().all(|text| text.instance != id) {
                return id;
            }
        }
    }

    fn free_notice(&mut self) -> u16 {
        let id = FIRST_NOTICE + self.next_notice;
        self.next_notice = (self.next_notice + 1) % NOTICE_COUNT;
        id
    }

    /// Shows new messages as lines of the client's feed and takes the old ones away.
    fn notices_delta(
        &mut self,
        graphs: &GraphStore,
        messages: &[WorkshopMessage],
        viewer: u32,
        now: Duration,
    ) -> io::Result<Option<BitWriter>> {
        let newest = messages.last().map_or(0, |message| message.id);
        let seen = *self.last_message.get_or_insert(newest);
        self.last_message = Some(newest.max(seen));
        let Some(graph) = presenter_with(graphs, &[NOTICE_TEXT, NOTICE_LEAVING]) else {
            return Ok(None);
        };
        let mut texts: Vec<_> = messages
            .iter()
            .filter(|message| message.id > seen && message.audience.contains(&viewer))
            .map(|message| &message.text)
            .collect();
        texts.drain(..texts.len().saturating_sub(NOTICES_SHOWN));

        let leaving = Variables::from([(NOTICE_LEAVING, Value::Bool(true))]);
        let mut changes = BTreeMap::new();
        let crowded = (self.notices.len() + texts.len()).saturating_sub(NOTICES_SHOWN);
        let mut position = 0;
        self.notices.retain_mut(|notice| {
            position += 1;
            if position <= crowded || notice.ends <= now {
                changes.insert(notice.instance, PresenterChange::Remove);
                return false;
            }
            if !notice.leaving && notice.ends <= now + NOTICE_FADE {
                notice.leaving = true;
                changes.insert(notice.instance, PresenterChange::Update(graph, &leaving));
            }
            true
        });
        let lines: Vec<_> = texts
            .into_iter()
            .map(|text| {
                Variables::from([
                    (NOTICE_TEXT, Value::String(text.clone())),
                    (NOTICE_LEAVING, Value::Bool(false)),
                    (NOTICE_HAS_SCORE, Value::Bool(false)),
                ])
            })
            .collect();
        for variables in &lines {
            let instance = self.free_notice();
            self.notices.push(Notice {
                instance,
                ends: now + NOTICE_TIME,
                leaving: false,
            });
            let states = graph
                .remote_nodes
                .iter()
                .position(|node| {
                    node.and_then(|position| graph.node(position))
                        .is_some_and(|node| node.class == NOTICE_PRESENTER)
                })
                .map(|slot| (slot, BitWriter::new()));
            changes.insert(
                instance,
                PresenterChange::Mount(graph, variables, states.into_iter().collect()),
            );
        }
        if changes.is_empty() {
            return Ok(None);
        }
        presenter_delta(&Variables::new(), &changes)
            .map(Some)
            .map_err(invalid)
    }

    fn texts_delta(
        &mut self,
        graphs: &GraphStore,
        wanted: &BTreeMap<TextKey, Variables>,
        clock: u64,
    ) -> io::Result<Option<BitWriter>> {
        let (Some(hud), Some(world)) = (
            presenter_with(graphs, &[HEADER, SUBHEADER]),
            presenter_with(graphs, &[TEXT, TEXT_POSITION]),
        ) else {
            return Ok(None);
        };
        // Removals first: a script that redraws its menu must not show both.
        let gone: Vec<_> = self
            .texts
            .keys()
            .filter(|key| !wanted.contains_key(key))
            .take(MAX_REMOVALS)
            .copied()
            .collect();
        // The rest go with the next update, and nothing new is shown before they are gone.
        let mut spent = if gone.len() == MAX_REMOVALS {
            UPDATE_BUDGET
        } else {
            0
        };
        let mut updates = Vec::new();
        for key in gone {
            if let Some(text) = self.texts.remove(&key) {
                updates.push((text.instance, None));
            }
        }
        for (&key, variables) in wanted {
            let graph = match key {
                TextKey::Hud(_) => hud,
                TextKey::World(_) => world,
            };
            let (instance, mount, difference) = match self.texts.get(&key) {
                Some(sent) => (sent.instance, false, changed(&sent.variables, variables)),
                None => (self.free_text(), true, variables.clone()),
            };
            if difference.is_empty() {
                continue;
            }
            let cost = difference
                .values()
                .map(|value| match value {
                    Value::String(text) => 4 + text.len(),
                    _ => 10,
                })
                .sum::<usize>();
            if spent > 0 && spent + cost > UPDATE_BUDGET {
                break;
            }
            spent += cost;
            self.texts.insert(
                key,
                SentText {
                    instance,
                    variables: variables.clone(),
                },
            );
            updates.push((instance, Some((graph, mount, difference))));
        }
        let mut entity = Variables::new();
        if self.clock != clock {
            self.clock = clock;
            entity.insert(
                crate::match_scene::MATCH_ELAPSED_VAR,
                Value::Float(clock as f64),
            );
        }
        if updates.is_empty() && entity.is_empty() {
            return Ok(None);
        }
        let mut changes = BTreeMap::new();
        for (instance, update) in &updates {
            let change = match update {
                None => PresenterChange::Remove,
                Some((graph, true, variables)) => {
                    PresenterChange::Mount(graph, variables, running_states(graph)?)
                }
                Some((graph, false, variables)) => PresenterChange::Update(graph, variables),
            };
            changes.insert(*instance, change);
        }
        presenter_delta(&entity, &changes)
            .map(Some)
            .map_err(invalid)
    }
}

impl WorldDelivery {
    pub(super) fn step_workshop_ui(
        &mut self,
        scene: &PreparedScene,
        now: Duration,
    ) -> io::Result<()> {
        let Some((graphs, vm)) = scene.simulation().workshop_presentation() else {
            return Ok(());
        };
        if scene.has_objective_presenter() {
            return Ok(());
        }
        // The client names a viewer by its own controller or by the entity it plays as.
        let viewers = Value::Array(vec![Value::Entity(self.owner)]);
        if self.mode_ready() && !self.mode.data_in_flight() {
            let messages = scene.simulation().recent_workshop_messages();
            let mut delta = self
                .workshop_ui
                .notices_delta(graphs, messages, self.owner, now)?;
            if delta.is_none() {
                let wanted = self.wanted_texts(vm, &viewers);
                delta = self
                    .workshop_ui
                    .texts_delta(graphs, &wanted, now.as_secs())?;
            }
            if let Some(delta) = delta {
                let chunk = self.mode.reliable_delta(&delta).map_err(invalid)?;
                self.push(Record::script(chunk, false));
            }
        }
        self.step_workshop_effects(graphs, vm, &viewers)
    }

    fn wanted_texts(&self, vm: &WorkshopVm, viewers: &Value) -> BTreeMap<TextKey, Variables> {
        let hud = vm
            .hud_views()
            .iter()
            .filter(|view| view.audience.contains(&self.owner))
            .map(|view| (TextKey::Hud(view.id), hud_variables(view, viewers)));
        let world = vm
            .mark_views()
            .iter()
            .filter(|view| view.effect.is_empty() && view.audience.contains(&self.owner))
            .map(|view| (TextKey::World(view.id), text_variables(view, viewers)));
        hud.chain(world).collect()
    }

    fn step_workshop_effects(
        &mut self,
        graphs: &GraphStore,
        vm: &WorkshopVm,
        viewers: &Value,
    ) -> io::Result<()> {
        let Some(graph) = presenter_with(graphs, &[EFFECT_KIND, EFFECT_VIEWERS]) else {
            return Ok(());
        };
        let wanted: BTreeMap<u32, Variables> = vm
            .mark_views()
            .iter()
            .filter(|view| view.audience.contains(&self.owner))
            .filter_map(|view| Some((view.id, effect_variables(view, viewers)?)))
            .collect();
        let retired = &mut self.workshop_ui.retired;
        self.workshop_ui.effects.retain(|id, effect| {
            let keep = wanted.contains_key(id);
            if !keep {
                retired.push(effect.wire);
            }
            keep
        });
        for wire in std::mem::take(&mut self.workshop_ui.retired) {
            if self.objective_placements.contains_key(&wire) || !self.created.contains(&wire) {
                self.workshop_ui.retired.push(wire); // its create is still on the way
                continue;
            }
            self.place_effect(wire, None);
        }
        for (id, variables) in wanted {
            let Some(effect) = self.workshop_ui.effects.get_mut(&id) else {
                let Some(wire) = self.free_effect_wire() else {
                    continue;
                };
                self.workshop_ui.effects.insert(
                    id,
                    SentEffect {
                        wire,
                        stream: Stream::new(wire),
                        variables: Variables::new(),
                    },
                );
                self.place_effect(
                    wire,
                    Some(crate::world::Create::new(EFFECT_DEFINITION, vec![])),
                );
                continue;
            };
            if !self.created.contains(&effect.wire) || effect.stream.data_in_flight() {
                continue;
            }
            let chunk = if effect.variables.is_empty() {
                let mut instance =
                    Instance::new(1, Layout::try_from(graph).map_err(invalid)?, None);
                instance.variables = variables.clone();
                for (slot, payload) in running_states(graph)? {
                    let mut state = BitWriter::new();
                    state.bits(3, 2).map_err(invalid)?; // present and active
                    state.append(&payload);
                    instance.states.insert(slot, state);
                }
                let full =
                    script_wire::remote_full(&[instance], &Variables::new()).map_err(invalid)?;
                effect.stream.full(&full).map_err(invalid)?
            } else {
                let difference = changed(&effect.variables, &variables);
                if difference.is_empty() {
                    continue;
                }
                let changes = BTreeMap::from([(1, PresenterChange::Update(graph, &difference))]);
                let delta = presenter_delta(&Variables::new(), &changes).map_err(invalid)?;
                effect.stream.reliable_delta(&delta).map_err(invalid)?
            };
            effect.variables = variables;
            self.push(Record {
                update: chunk.update,
                delivery: Delivery::ObjectiveScript { last: chunk.last },
            });
        }
        Ok(())
    }

    fn free_effect_wire(&mut self) -> Option<u32> {
        let count = EFFECT_WIRES.end - EFFECT_WIRES.start;
        (0..count).find_map(|_| {
            let wire = EFFECT_WIRES.start + self.workshop_ui.next_effect;
            self.workshop_ui.next_effect = (self.workshop_ui.next_effect + 1) % count;
            let busy = self.created.contains(&wire)
                || self.objective_placements.contains_key(&wire)
                || self.workshop_ui.effect_stream(wire).is_some();
            (!busy).then_some(wire)
        })
    }

    /// Creates or destroys an effect entity; the acknowledgement updates `created`.
    fn place_effect(&mut self, wire: u32, create: Option<crate::world::Create>) {
        let appearing = create.is_some();
        self.objective_placements.insert(wire, appearing);
        self.push(Record {
            update: EntityUpdate {
                entity: wire,
                operation: Some(match create {
                    Some(create) => Operation::Create(Box::new(create)),
                    None => Operation::Destroy,
                }),
                ..Default::default()
            },
            delivery: Delivery::ObjectivePlacement { appearing },
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_map_to_the_nearest_name() {
        assert_eq!(color([230, 30, 30, 255]), identifier(0x50A7));
        assert_eq!(color([250, 250, 250, 255]), identifier(0x50AD));
        assert_eq!(color([10, 0, 5, 255]), identifier(0x81E2));
    }

    #[test]
    fn only_differences_are_sent() {
        let before = Variables::from([
            (TEXT, Value::String("KILLS: 1".into())),
            (SORT_ORDER, Value::Float(1.0)),
        ]);
        let mut now = before.clone();
        assert!(changed(&before, &now).is_empty());
        now.insert(TEXT, Value::String("KILLS: 2".into()));
        assert_eq!(
            changed(&before, &now).keys().copied().collect::<Vec<_>>(),
            [TEXT]
        );
    }

    #[test]
    fn text_instances_are_not_reused_while_shown() {
        let mut ui = WorkshopUi::default();
        let first = ui.free_text();
        ui.texts.insert(
            TextKey::Hud(1),
            SentText {
                instance: first,
                variables: Variables::new(),
            },
        );
        ui.next_text = 0;
        assert_ne!(ui.free_text(), first);
        ui.forget_texts();
        ui.next_text = 0;
        assert_eq!(ui.free_text(), first);
    }

    fn notice_graphs() -> GraphStore {
        let bundle = serde_json::json!({
            "version": 1, "bodies": {}, "missing": [],
            "graphs": [{
                "index": 1, "items": 1,
                "nodes": [{
                    "pos": 0, "uid": 0, "rid": 0, "state": 0, "remote": 0,
                    "client_only": 0, "server_only": 0,
                    "class": NOTICE_PRESENTER, "fields": {},
                }],
                "states": [0], "entries": [], "remote": [0],
                "sync_vars": [[NOTICE_TEXT, 0, 0], [NOTICE_LEAVING, 0, 1]],
                "unknown_nodes": [], "fields": {}, "containers": {},
                "header": {
                    "m_nodesBitCount": 1, "m_statesBitCount": 1,
                    "m_remoteSyncNodesBitCount": 1, "m_syncVarsBitCount": 1,
                },
            }],
        });
        GraphStore::from_json(&serde_json::to_vec(&bundle).unwrap()).unwrap()
    }

    fn message(id: u64, viewer: u32) -> WorkshopMessage {
        WorkshopMessage {
            id,
            audience: vec![viewer],
            text: format!("MESSAGE {id}"),
        }
    }

    #[test]
    fn messages_are_shown_once_and_expire() {
        let graphs = notice_graphs();
        let mut ui = WorkshopUi::default();
        let at = Duration::from_millis;
        let mut messages = vec![message(1, 7)];
        // Sent before this viewer arrived.
        assert!(
            ui.notices_delta(&graphs, &messages, 7, at(0))
                .unwrap()
                .is_none()
        );

        messages.push(message(2, 7));
        messages.push(message(3, 8));
        assert!(
            ui.notices_delta(&graphs, &messages, 7, at(0))
                .unwrap()
                .is_some()
        );
        assert_eq!(ui.notices.len(), 1);
        assert!(
            ui.notices_delta(&graphs, &messages, 7, at(1000))
                .unwrap()
                .is_none()
        );

        assert!(
            ui.notices_delta(&graphs, &messages, 7, at(2800))
                .unwrap()
                .is_some()
        );
        assert!(ui.notices[0].leaving);
        assert!(
            ui.notices_delta(&graphs, &messages, 7, at(3000))
                .unwrap()
                .is_some()
        );
        assert!(ui.notices.is_empty());
        assert!(
            ui.notices_delta(&graphs, &messages, 7, at(4000))
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn new_messages_push_out_the_oldest() {
        let graphs = notice_graphs();
        let mut ui = WorkshopUi::default();
        ui.notices_delta(&graphs, &[], 7, Duration::ZERO).unwrap();
        let mut messages: Vec<_> = (1..=3).map(|id| message(id, 7)).collect();
        ui.notices_delta(&graphs, &messages, 7, Duration::ZERO)
            .unwrap();
        let oldest = ui.notices[0].instance;
        messages.extend((4..=5).map(|id| message(id, 7)));
        ui.notices_delta(&graphs, &messages, 7, Duration::from_secs(1))
            .unwrap();
        assert_eq!(ui.notices.len(), NOTICES_SHOWN);
        assert!(ui.notices.iter().all(|notice| notice.instance != oldest));
    }
}
