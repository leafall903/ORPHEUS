use super::*;
use crate::script_init::component_ops::SubscriptionScope;
use crate::script_init::{RoomPublication, machine::RoomSubscription};

impl Vm<'_, '_, '_> {
    pub(in crate::script_init) fn reconcile_room_publications(
        &mut self,
        scope: SubscriptionScope<'_>,
        publications: &[RoomPublication],
    ) -> Result<bool, InitFault> {
        let entity = self.machine.snapshot.entity;
        let mut sources = BTreeMap::<u64, Vec<&RoomPublication>>::new();
        for publication in publications {
            if matches!(scope, SubscriptionScope::Topics(ids) if !ids.contains(&publication.message.id))
            {
                continue;
            }
            self.spend("room publication route")?;
            if !publication.is_valid()
                || publication
                    .recipients
                    .as_ref()
                    .is_some_and(|targets| !targets.contains(&entity))
                || self
                    .graphs
                    .is_projected_message_topic(publication.message.id)
            {
                continue;
            }
            sources
                .entry(publication.message.id)
                .or_default()
                .push(publication);
        }
        for candidates in sources.values_mut() {
            candidates.sort_by_key(|publication| (publication.started_ms, publication.source));
        }

        let mut matched = false;
        let mut receivers = Vec::new();
        for (&instance, root) in &self.machine.snapshot.instances {
            for (&raw, state) in &root.states {
                let key = StateKey { instance, raw };
                if matches!(scope, SubscriptionScope::Receiver(receiver) if key != receiver) {
                    continue;
                }
                // An idle pause receiver is still an authored message entry.
                // A compatibility pause already driving its branch owns it until release.
                if !state.active
                    || state.ending
                    || !matches!(
                        state.kind,
                        StateKind::MessageIdle
                            | StateKind::PersistentReceive { sender: 0 }
                            | StateKind::BossPauseReceiver { receiving: false }
                    )
                {
                    continue;
                }
                let Some(node) = self.graph(instance).state(usize::from(raw)) else {
                    continue;
                };
                if node.class != "STUStatescriptStateGameMessageEntry" || !node.runs_on_server() {
                    continue;
                }
                let topic = node.literal_game_message_id();
                if matches!(scope, SubscriptionScope::Topics(ids) if !topic.is_some_and(|id| ids.contains(&id)))
                {
                    continue;
                }
                matched = true;
                let candidates = topic
                    .and_then(|topic| sources.get(&topic))
                    .map_or(&[][..], Vec::as_slice);
                if !candidates.is_empty() || self.machine.room_subscriptions.contains_key(&key) {
                    receivers.push((key, node, candidates));
                }
            }
        }
        // Withdraw absent providers before starting other branches that can
        // contribute to the same variable in this sample.
        receivers.sort_by_key(|(_, _, candidates)| !candidates.is_empty());
        for (key, node, candidates) in receivers {
            self.spend("room subscription")?;
            if self
                .state(key)
                .is_some_and(|state| state.active && !state.ending)
            {
                let publications = self.select_room_publications(key, node, candidates)?;
                self.reconcile_room_subscription(key, node, &publications)?;
            }
        }
        Ok(matched)
    }

    fn select_room_publications<'a>(
        &mut self,
        key: StateKey,
        node: &Node,
        candidates: &[&'a RoomPublication],
    ) -> Result<Vec<&'a RoomPublication>, InitFault> {
        if candidates.is_empty() {
            return Ok(Vec::new());
        }
        let collects = collects_providers(node);
        let filter = field(&node.fields, "m_filter");
        if filter.is_null() {
            return Ok(if collects {
                candidates.to_vec()
            } else {
                vec![candidates[0]]
            });
        }
        let condition = field(filter, "m_condition");
        // The condition-only form evaluates against each message's parameters.
        // Entity-category, tag and ranking filters have different operands.
        let supported = filter.get("$").and_then(Json::as_str) == Some("STUConfigVarFilter")
            && !condition.is_null()
            && filter.as_object().is_some_and(|fields| {
                fields.iter().all(|(name, value)| {
                    matches!(name.as_str(), "$" | "m_condition")
                        || value.is_null()
                        || value.as_u64() == Some(0)
                })
            });
        if !supported {
            let site = self.site(key.instance, node);
            self.report(site, Issue::UnsupportedMessageRegistration);
            return Ok(Vec::new());
        }
        let mut selected = Vec::new();
        for &candidate in candidates {
            self.spend("room subscription filter")?;
            let previous = self
                .parameters
                .replace(Arc::new(candidate.message.parameters.clone()));
            let accepted = self.evaluate(key.instance, node, condition, None);
            self.parameters = previous;
            if accepted.as_ref().is_some_and(script_expr::truthy) {
                selected.push(candidate);
                if !collects {
                    break;
                }
            }
        }
        Ok(selected)
    }

    fn reconcile_room_subscription(
        &mut self,
        key: StateKey,
        node: &Node,
        publications: &[&RoomPublication],
    ) -> Result<(), InitFault> {
        let id = key.instance;
        let site = self.site(id, node);
        let previous = self.machine.room_subscriptions.get(&key);
        let Some(first) = publications.first() else {
            if previous.is_some() {
                self.exit_subgraph(id, node, crate::schema::fields::PRESENTER_BINDING_OUTPUT, 1)?;
                self.restore_room_subscription(key)?;
                self.follow(
                    id,
                    node,
                    crate::schema::fields::ASSEMBLY_PICKER_OPTION,
                    Some(key),
                    0,
                )?;
            }
            return Ok(());
        };

        let collects = collects_providers(node);
        let sender_change_flag = field(&node.fields, crate::schema::fields::VM_FIELD_586B4905);
        let restart_on_sender_change = !collects
            && (sender_change_flag.as_bool() == Some(true)
                || sender_change_flag
                    .as_u64()
                    .is_some_and(|flag| (1..=u64::from(u8::MAX)).contains(&flag)));
        let sender = script_expr::dynamic(field(
            &node.fields,
            crate::schema::fields::CAPTURE_SETUP_PARAM,
        ));
        if [
            crate::schema::fields::GRAPH_FIELD_FF703F20,
            crate::schema::fields::GRAPH_FIELD_44D0D060,
            crate::schema::fields::VM_FIELD_82B03EC1,
        ]
        .iter()
        .any(|name| configured(node, name))
            || (configured(node, crate::schema::fields::VM_FIELD_586B4905)
                && !restart_on_sender_change)
            || (configured(node, crate::schema::fields::SCENE_SUBSCRIBER_FLAG) && !collects)
            || (collects && sender.as_ref().is_ok_and(Option::is_some))
        {
            self.report(site, Issue::UnsupportedMessageRegistration);
            return Ok(());
        }
        let mut writes = Vec::new();
        for parameter in array_field(&node.fields, "m_params") {
            match script_expr::lvalue(field(parameter, "m_out_Var")) {
                Ok(Some(variable)) => {
                    let target = source_key(id, variable);
                    let slot = message_parameter_id(parameter);
                    let value = if collects {
                        Some(Value::Array(
                            publications
                                .iter()
                                .filter_map(|publication| publication.message.parameters.get(&slot))
                                .cloned()
                                .collect(),
                        ))
                    } else {
                        first.message.parameters.get(&slot).cloned()
                    };
                    writes.push((target, value));
                }
                Ok(None) => {}
                Err(error) => {
                    self.report(site, Issue::Expression(error));
                    return Ok(());
                }
            }
        }
        match sender {
            Ok(Some(variable)) => writes.push((
                source_key(id, variable),
                Some(Value::Entity(first.source.entity)),
            )),
            Ok(None) => {}
            Err(error) => {
                self.report(site, Issue::Expression(error));
                return Ok(());
            }
        }
        let sources: Vec<_> = publications
            .iter()
            .map(|publication| (publication.source, publication.started_ms))
            .collect();
        let defaults = previous.map_or_else(
            || {
                writes
                    .iter()
                    .map(|(target, _)| (*target, stored(&self.machine.snapshot, *target)))
                    .collect()
            },
            |binding| binding.defaults.clone(),
        );
        let writes: Vec<_> = writes
            .into_iter()
            .zip(&defaults)
            .map(|((target, value), (_, default))| {
                (target, value.unwrap_or_else(|| default.clone()))
            })
            .collect();
        if previous.is_some_and(|binding| {
            binding.sources == sources
                && writes
                    .iter()
                    .all(|(target, value)| stored(&self.machine.snapshot, *target) == *value)
        }) {
            return Ok(());
        }

        // The authored flag compares the provider entity. Its publication
        // can change state or parameters while the receive branch stays active.
        let keep_receive = restart_on_sender_change
            && previous
                .and_then(|binding| binding.sources.first())
                .is_some_and(|(source, _)| source.entity == first.source.entity);
        if !keep_receive {
            let exit = if previous.is_some() {
                crate::schema::fields::PRESENTER_BINDING_OUTPUT
            } else {
                crate::schema::fields::ASSEMBLY_PICKER_OPTION
            };
            self.exit_subgraph(id, node, exit, 1)?;
        }
        self.machine
            .room_subscriptions
            .insert(key, RoomSubscription { sources, defaults });
        for (target, value) in writes {
            self.write(target, value)?;
        }
        if !keep_receive {
            self.follow(
                id,
                node,
                crate::schema::fields::PRESENTER_BINDING_OUTPUT,
                Some(key),
                0,
            )?;
        }
        Ok(())
    }

    pub(in crate::script_init) fn restore_room_subscription(
        &mut self,
        key: StateKey,
    ) -> Result<(), InitFault> {
        if let Some(binding) = self.machine.room_subscriptions.remove(&key) {
            for (target, value) in binding.defaults {
                self.write(target, value)?;
            }
        }
        Ok(())
    }
}

fn collects_providers(node: &Node) -> bool {
    field(&node.fields, crate::schema::fields::SCENE_SUBSCRIBER_FLAG).as_u64() == Some(1)
}
