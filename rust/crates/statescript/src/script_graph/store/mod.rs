use super::*;
pub mod profiles;

#[derive(Debug)]
pub struct GraphBinding {
    pub graph: Option<u32>,
    pub sync: Option<Vec<Value>>,
    pub flags: i64,
}

impl<'de> Deserialize<'de> for GraphBinding {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let map = serde_json::Map::<String, Value>::deserialize(deserializer)?;
        let graph = map
            .get("graph")
            .filter(|v| !v.is_null())
            .map(|v| u32::deserialize(v).map_err(serde::de::Error::custom))
            .transpose()?;
        let sync = map
            .get(crate::schema::fields::HEALTH_POOL_CAPACITY)
            .filter(|v| !v.is_null())
            .map(|v| Vec::<Value>::deserialize(v).map_err(serde::de::Error::custom))
            .transpose()?;
        let flags = map
            .get(crate::schema::fields::OWNER_WIRE_PARAM_C)
            .ok_or_else(|| {
                serde::de::Error::missing_field(crate::schema::fields::OWNER_WIRE_PARAM_C)
            })
            .and_then(|v| i64::deserialize(v).map_err(serde::de::Error::custom))?;
        Ok(Self { graph, sync, flags })
    }
}

/// A persistent volley's landed entity definition from its .003 component map.
#[derive(Debug, Deserialize)]
pub struct ProjectileDefinition {
    pub graphs: Vec<GraphBinding>,
    pub components: BTreeSet<String>,
    #[serde(default)]
    pub raycast_receiver: Option<RaycastReceiver>,
}

/// Authored configuration for a model with a single root-attached rigid sphere.
#[derive(Debug, Deserialize)]
pub struct RigidSphere {
    pub model: u64,
    pub contact_set: Option<u64>,
    pub collision_mask: u16,
    pub center: [f64; 3],
    pub radius: f64,
    /// Raw holder values keyed by their STU field hash.
    pub holder: BTreeMap<String, f64>,
    pub root_hardpoints: BTreeMap<u64, [f64; 3]>,
}

#[derive(Debug, Deserialize)]
pub struct Body {
    pub hero: Option<String>,
    pub name: String,
    pub graphs: Vec<GraphBinding>,
    /// Server roots mounted without consuming the body's projected IDs.
    #[serde(default)]
    pub server_graphs: Vec<GraphBinding>,
    /// Private root that handles the player's authored charge route.
    #[serde(default, deserialize_with = "optional_graph_index")]
    pub authored_charge_graph: Option<u32>,
    /// Public charge receiver for modes that still use synchronous damage credit.
    #[serde(default)]
    pub charge_compatibility: Option<ChargeCompatibility>,
    pub manager: Option<u32>,
    pub weapons: Vec<Option<u32>>,
    #[serde(default)]
    pub ai_weapon_buttons: Map<String, Value>,
    #[serde(default)]
    pub ai_association: Option<u64>,
    #[serde(default)]
    pub ai_weapon_identifiers: Map<String, Value>,
    /// None means the local entity definition was unavailable.
    #[serde(default)]
    pub component92_present: Option<bool>,
    /// An omitted list means the source definition was unavailable.
    #[serde(default, deserialize_with = "body_target_tags")]
    pub target_tags: Option<BTreeSet<u64>>,
    /// Sorted STU component class names from `.003` `m_componentMap`.
    #[serde(default)]
    pub components: BTreeSet<String>,
    /// Native character mover was extracted alongside this definition.
    #[serde(default)]
    pub character_mover: bool,
    /// Native model receiver geometry, independent of health and script roots.
    #[serde(default)]
    pub raycast_receiver: Option<RaycastReceiver>,
    #[serde(default)]
    pub rigid_sphere: Option<RigidSphere>,
    #[serde(default, deserialize_with = "body_model_hardpoints")]
    model_hardpoints: ModelHardpointsBySkin,
    #[serde(default, deserialize_with = "profiles::deserialize_u32_bool_map")]
    pub boolean_settings: BTreeMap<u32, bool>,
    #[serde(default, deserialize_with = "profiles::deserialize_u32_f64_map")]
    pub numeric_settings: BTreeMap<u32, f64>,
    #[serde(default)]
    pub critical_profile: Option<String>,
    #[serde(default)]
    pub default_scale: Option<f64>,
    #[serde(default)]
    pub skin_override_supported: bool,
    #[serde(default)]
    pub mover_capsule: Option<[f64; 2]>,
    #[serde(default)]
    pub model_flags: u8,
    #[serde(default)]
    pub pet_component_absent: Option<bool>,
}

impl Body {
    /// Complete authored launch-model inventory for the exact skin. Skin zero is stock.
    pub fn model_hardpoints(&self, skin: u64) -> Option<Arc<BTreeSet<u64>>> {
        Some(Arc::clone(&self.model_hardpoints.get(&skin)?.ids))
    }

    pub fn model_geometry(&self, skin: u64) -> Option<Arc<ModelHardpoints>> {
        self.model_hardpoints.get(&skin).cloned()
    }

    pub fn has_model_hardpoints(&self) -> bool {
        !self.model_hardpoints.is_empty()
    }

    pub fn has_only_stock_model_hardpoints(&self) -> bool {
        self.model_hardpoints.len() == 1 && self.model_hardpoints.contains_key(&0)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ModeValue {
    Bool(bool),
    Integer(i64),
    Float(u32),
    Asset(u64),
}

#[derive(Debug, Deserialize)]
pub struct ModeScripts {
    pub pve: bool,
    pub scripted_loading: bool,
    #[serde(default, deserialize_with = "optional_graph_index")]
    pub graph: Option<u32>,
    #[serde(default, deserialize_with = "optional_graph_index")]
    pub shared_graph: Option<u32>,
    pub teams: BTreeMap<u8, TeamScripts>,
}

impl ModeScripts {
    /// Whether this mode is an asymmetric PvE encounter (e.g. Junkenstein or
    /// Archives), where team 0 has an authored defender body graph and team 1
    /// has no player body graph. Excludes Practice Range / Play vs AI, which
    /// set `pve: true` with symmetric team body graphs.
    pub fn is_pve_encounter(&self) -> bool {
        self.pve
            && self.teams.get(&0).and_then(|team| team.body).is_some()
            && self.teams.get(&1).and_then(|team| team.body).is_none()
    }
}

#[derive(Debug, Deserialize)]
pub struct TeamScripts {
    #[serde(default, deserialize_with = "optional_graph_index")]
    pub controller: Option<u32>,
    #[serde(default, deserialize_with = "optional_graph_index")]
    pub body: Option<u32>,
}

pub(super) fn optional_graph_index<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<u32>, D::Error> {
    Option::<Value>::deserialize(deserializer)?
        .map(|value| {
            asset_guid(&value)
                .and_then(graph_asset_index)
                .ok_or_else(|| serde::de::Error::custom("invalid StateScript graph GUID"))
        })
        .transpose()
}

/// Resolve an authored StateScript resource to the graph bundle's index.
pub fn graph_asset_index(guid: u64) -> Option<u32> {
    (guid >> 48 == GRAPH_TYPE)
        .then(|| u32::try_from(guid & 0x0000_ffff_ffff_ffff).ok())
        .flatten()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EnemyPair {
    pub body: u64,
    pub controller: u64,
}

#[derive(Debug, Deserialize)]
pub(super) struct RawEnemyPair {
    body: String,
    controller: String,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct EnemyCatalog {
    #[serde(default)]
    pub(super) pairs: BTreeMap<String, RawEnemyPair>,
    #[serde(default)]
    pub(super) entities: BTreeMap<String, Body>,
}

impl EnemyCatalog {
    fn validate(mut self) -> io::Result<Self> {
        let asset = |text: &str, kind| {
            parse_guid(text).filter(|guid| guid >> 48 == kind && guid & 0x0000_ffff_ffff_ffff != 0)
        };
        for (key, body) in std::mem::take(&mut self.entities) {
            let guid = asset(&key, 0x0400)
                .ok_or_else(|| invalid("invalid Junkenstein entity definition"))?;
            if self
                .entities
                .insert(format!("0x{guid:016X}"), body)
                .is_some()
            {
                return Err(invalid("duplicate Junkenstein entity definition"));
            }
        }
        for (hero, mut pair) in std::mem::take(&mut self.pairs) {
            if asset(&hero, 0x02e0).is_none()
                || asset(&pair.body, 0x0400).is_none()
                || asset(&pair.controller, 0x0400).is_none()
                || parse_guid(&pair.body) == parse_guid(&pair.controller)
            {
                return Err(invalid("invalid Junkenstein body/controller pair"));
            }
            let body_guid =
                parse_guid(&pair.body).ok_or_else(|| invalid("invalid Junkenstein body GUID"))?;
            let controller_guid = parse_guid(&pair.controller)
                .ok_or_else(|| invalid("invalid Junkenstein controller GUID"))?;
            pair.body = format!("0x{body_guid:016X}");
            pair.controller = format!("0x{controller_guid:016X}");
            let body = self
                .entities
                .get(&pair.body)
                .ok_or_else(|| invalid("missing Junkenstein enemy body"))?;
            let controller = self
                .entities
                .get(&pair.controller)
                .ok_or_else(|| invalid("missing Junkenstein enemy controller"))?;
            if body.hero.as_deref().and_then(parse_guid) != parse_guid(&hero)
                || body
                    .ai_association
                    .is_some_and(|association| Some(association) != parse_guid(&pair.controller))
                || body.graphs.is_empty()
                || controller.graphs.is_empty()
            {
                return Err(invalid("inconsistent Junkenstein body/controller binding"));
            }
            let hero_guid =
                parse_guid(&hero).ok_or_else(|| invalid("invalid Junkenstein hero GUID"))?;
            if self
                .pairs
                .insert(format!("0x{hero_guid:016X}"), pair)
                .is_some()
            {
                return Err(invalid("duplicate Junkenstein hero pair"));
            }
        }
        Ok(self)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AuthoredClass {
    class: String,
    behavior: AuthoredClassBehavior,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum AuthoredClassBehavior {
    PlainState,
    ObserveState,
    IntervalState,
    ButtonLockState,
    HeldInputState,
    MovementScaleState,
    StackClaimState,
    FacingClaimState,
    TrackEntitiesState,
    ForwardAction,
    BranchAction,
    LocalMessageAction,
    RoomMessageAction,
    RoomCueAction,
    HealthChangeAction,
    RadialHealthAction,
    SweptDisplacementAction,
    RelocationAction,
    ClientOnly,
}

impl AuthoredClassBehavior {
    fn apply(self, graph: u32, node: &mut Node) -> io::Result<()> {
        let (client_only, state, action) = match self {
            Self::PlainState => (false, Some(StateBehavior::Plain), None),
            Self::ObserveState => (false, Some(StateBehavior::Observe), None),
            Self::IntervalState => (false, Some(StateBehavior::Interval), None),
            Self::ButtonLockState => (false, Some(StateBehavior::ButtonLock), None),
            Self::HeldInputState => (false, Some(StateBehavior::HeldInput), None),
            Self::MovementScaleState => (false, Some(StateBehavior::MovementScale), None),
            Self::StackClaimState => (false, Some(StateBehavior::StackClaim), None),
            Self::FacingClaimState => (false, Some(StateBehavior::FacingClaim), None),
            Self::TrackEntitiesState => (false, Some(StateBehavior::TrackEntities), None),
            Self::ForwardAction => (false, None, Some(ActionBehavior::Forward)),
            Self::BranchAction => (false, None, Some(ActionBehavior::Branch)),
            Self::LocalMessageAction => (false, None, Some(ActionBehavior::LocalMessage)),
            Self::RoomMessageAction => (false, None, Some(ActionBehavior::RoomMessage)),
            Self::RoomCueAction => (false, None, Some(ActionBehavior::RoomCue)),
            Self::HealthChangeAction => (false, None, Some(ActionBehavior::HealthChange)),
            Self::RadialHealthAction => (false, None, Some(ActionBehavior::RadialHealth)),
            Self::SweptDisplacementAction => (false, None, Some(ActionBehavior::SweptDisplacement)),
            Self::RelocationAction => (false, None, Some(ActionBehavior::Relocation)),
            Self::ClientOnly => (true, None, None),
        };
        if (node.client_only && !client_only)
            || (node.server_only && client_only)
            || (node.state_behavior.is_some() && node.state_behavior != state)
            || (node.action_behavior.is_some() && node.action_behavior != action)
        {
            return Err(invalid(format!(
                "authored class {} conflicts with scope or behavior in graph {graph} at node {}",
                node.class, node.pos
            )));
        }
        node.client_only = client_only;
        node.server_only = !client_only;
        node.state_behavior = state;
        node.action_behavior = action;
        Ok(())
    }
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RuntimeStateMetadata {
    #[serde(default)]
    pub(super) plain_classes: Vec<String>,
    #[serde(default)]
    pub(super) client_states: Vec<RuntimeClientState>,
    #[serde(default)]
    pub(super) projected_message_topics: Vec<String>,
    #[serde(default)]
    pub(super) directed_numeric_messages: Vec<RuntimeDirectedNumericMessage>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RuntimeDirectedNumericMessage {
    pub(super) topic: String,
    pub(super) parameter: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RuntimeClientState {
    pub(super) graph: u32,
    pub(super) state: u16,
    pub(super) rid: u16,
    pub(super) class: String,
}

pub(super) fn valid_runtime_class_name(class: &str) -> bool {
    (1..=128).contains(&class.len())
        && class.as_bytes()[0].is_ascii_alphabetic()
        && class
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

pub(super) fn validate_projected_message_topics(
    declarations: Vec<String>,
    graphs: &BTreeMap<u32, Graph>,
) -> io::Result<BTreeSet<u64>> {
    let mut topics = BTreeSet::new();
    for declaration in declarations {
        let id = asset_guid(&Value::String(declaration))
            .filter(|&id| id != 0)
            .ok_or_else(|| invalid("invalid projected message topic"))?;
        if !topics.insert(id) {
            return Err(invalid(format!(
                "duplicate projected message topic {id:#018X}"
            )));
        }
    }
    if topics.is_empty() {
        return Ok(topics);
    }
    let mut unmatched = topics.clone();
    for graph in graphs.values() {
        for node in &graph.nodes {
            let stateful = node.class == "STUStatescriptStateGameMessageEntry";
            if !stateful && !node.is_message_entry() {
                continue;
            }
            let Some(id) = node.game_message_id().filter(|id| topics.contains(id)) else {
                continue;
            };
            if node.runs_on_server() || node.server_only {
                return Err(invalid(format!(
                    "projected message topic {id:#018X} has a server receiver in graph {} at node {}",
                    graph.index, node.pos
                )));
            }
            let valid_receiver = if stateful {
                node.is_state()
                    && node
                        .state
                        .and_then(|slot| graph.state(usize::from(slot)))
                        .is_some_and(|state| state.pos == node.pos)
            } else {
                node.state.is_none() && !node.is_state()
            };
            if valid_receiver && !node.is_action() && node.literal_game_message_id() == Some(id) {
                unmatched.remove(&id);
            }
        }
    }
    if let Some(id) = unmatched.first() {
        return Err(invalid(format!(
            "projected message topic {id:#018X} has no client receiver"
        )));
    }
    Ok(topics)
}

pub(super) fn directed_numeric_shape(node: &Node, parameter: u64) -> Option<DirectedNumericRoute> {
    let sender = match node.class.as_str() {
        "STUStatescriptActionSendGameMessage" if node.is_action() => true,
        "STUStatescriptEntryGameMessage" if node.server_only && !node.is_action() => false,
        _ => return None,
    };
    let output = node.field("m_outPlug")?;
    if !node.runs_on_server()
        || node.remote != -1
        || node.state.is_some()
        || node.is_state()
        || node.declares_room_message_entry()
        || !valid_output_plug(output)
        || !node
            .fields
            .as_object()?
            .iter()
            .all(|(key, value)| match key.as_str() {
                "m_gameMessage" | "m_outPlug" | "m_params" => true,
                crate::schema::fields::MINE_END_STATE_FIELD if sender => {
                    value.as_bool() == Some(true) || value.as_u64() == Some(1)
                }
                crate::schema::fields::MINE_END_STATE_FIELD
                | crate::schema::fields::OWNER_WIRE_PARAM_B
                | crate::schema::fields::GRAPH_FIELD_A2287776
                | crate::schema::fields::GRAPH_FIELD_AED90719 => neutral_flag(value),
                crate::schema::fields::PRESENTER_BINDING_VAR
                | crate::schema::fields::ENCOUNTER_BINDING_FALLBACK => value.is_null(),
                "m_targets" | "m_inPlug" if sender => true,
                crate::schema::fields::GRAPH_FIELD_8B34E9C3 if sender => value.is_null(),
                crate::schema::fields::GRAPH_FIELD_44D0D060
                | crate::schema::fields::CAPTURE_SETUP_PARAM
                | crate::schema::fields::GRAPH_FIELD_FF703F20
                | "m_filter"
                    if !sender =>
                {
                    value.is_null()
                }
                crate::schema::fields::GRAPH_FIELD_5AEA0A51
                | crate::schema::fields::GRAPH_FIELD_FDBDCB70
                    if !sender =>
                {
                    neutral_flag(value)
                }
                _ => false,
            })
    {
        return None;
    }
    let [row] = node.field("m_params")?.as_array()?.as_slice() else {
        return None;
    };
    let (class, value_field) = if sender {
        (crate::schema::classes::GRAPH_CLASS_814D595E, "m_value")
    } else {
        (crate::schema::classes::GRAPH_CLASS_EF930FD7, "m_out_Var")
    };
    if !native_fields(
        row,
        &[crate::schema::fields::MODE_PLACEMENT_BINDING, value_field],
    ) || row.get("$").and_then(Value::as_str) != Some(class)
        || row
            .get(crate::schema::fields::MODE_PLACEMENT_BINDING)
            .and_then(asset_guid)
            != Some(parameter)
    {
        return None;
    }
    let value = row.get(value_field)?;
    let slot = u32::from(parameter as u16);
    if !sender {
        return directed_variable(value, Scope::Instance)
            .then_some(DirectedNumericRoute::Receiver(slot));
    }
    let target = node.field("m_targets")?;
    let valid_sender = if node.server_only {
        // These senders terminate after forwarding an instance value to one body.
        raw_plug_links(output).next().is_none()
            && directed_variable(value, Scope::Instance)
            && (directed_variable(target, Scope::Entity)
                || native_entity_operand(target, crate::schema::classes::EXPR_CLASS_0AC15F78)
                    .is_some_and(|owner| {
                        native_shape(owner, crate::schema::classes::TARGET_ARRAY_FILTER, None)
                    }))
    } else {
        !value.is_null() && directed_variable(target, Scope::Instance)
    };
    valid_sender.then_some(DirectedNumericRoute::Sender(slot))
}

pub(super) fn compile_directed_numeric_messages(
    declarations: Vec<RuntimeDirectedNumericMessage>,
    graphs: &mut BTreeMap<u32, Graph>,
) -> io::Result<()> {
    let mut topics = BTreeMap::new();
    for declaration in declarations {
        let topic = asset_guid(&Value::String(declaration.topic))
            .filter(|&id| id >> 48 == 0x0240 && id as u16 != 0)
            .ok_or_else(|| invalid("invalid directed numeric message topic"))?;
        let parameter = asset_guid(&Value::String(declaration.parameter))
            .filter(|&id| id >> 16 == 0x0a40_0000_0000 && id as u16 != 0)
            .ok_or_else(|| invalid("invalid directed numeric message parameter"))?;
        if topics.insert(topic, (parameter, false, false)).is_some() {
            return Err(invalid(format!(
                "duplicate directed numeric message topic {topic:#018X}"
            )));
        }
    }
    if topics.is_empty() {
        return Ok(());
    }
    for node in graphs.values_mut().flat_map(|graph| &mut graph.nodes) {
        let Some((parameter, found_sender, found_receiver)) = node
            .literal_game_message_id()
            .and_then(|topic| topics.get_mut(&topic))
        else {
            continue;
        };
        let route = directed_numeric_shape(node, *parameter);
        match route {
            Some(DirectedNumericRoute::Sender(_)) => *found_sender = true,
            Some(DirectedNumericRoute::Receiver(_)) => *found_receiver = true,
            None => (),
        }
        node.directed_numeric_route = route;
    }
    if let Some((topic, _)) = topics
        .iter()
        .find(|(_, (_, sender, receiver))| !sender || !receiver)
    {
        return Err(invalid(format!(
            "directed numeric message topic {topic:#018X} requires a matching native sender and receiver",
        )));
    }
    Ok(())
}

/// Effects continued by an authored projectile definition after its initial flight.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ProjectileField {
    Reveal {
        duration: f64,
        radius: f64,
        effect: u64,
    },
    Travel {
        duration: f64,
        radius: f64,
        entity: u64,
        graph: u32,
        speed: f64,
        segments: u8,
        spacing: f64,
        core_scale: f64,
        forward_gate: f64,
        core_damage: f64,
        outer_damage: f64,
    },
}

#[derive(Deserialize)]
pub(super) struct Bundle {
    version: u32,
    #[serde(default)]
    authored_classes: Vec<AuthoredClass>,
    #[serde(default)]
    runtime_state_metadata: RuntimeStateMetadata,
    #[serde(default)]
    asset_categories: Option<BTreeMap<String, Vec<AssetCategoryRow>>>,
    #[serde(default)]
    asset_textures: Option<BTreeMap<String, String>>,
    #[serde(default)]
    view_sight_profiles: BTreeMap<String, crate::script_init::ViewSightProfile>,
    graphs: Vec<Graph>,
    bodies: BTreeMap<String, Body>,
    #[serde(default)]
    persistent_projectiles: BTreeMap<String, ProjectileDefinition>,
    #[serde(default)]
    projectile_fields: BTreeMap<String, ProjectileField>,
    #[serde(default)]
    entities: BTreeMap<String, Body>,
    #[serde(default)]
    entity_mirror_components: BTreeMap<String, [bool; 2]>,
    #[serde(default)]
    entity_component_flags: BTreeMap<String, u8>,
    #[serde(default)]
    mode_variables: BTreeMap<String, BTreeMap<u32, Value>>,
    #[serde(default)]
    preset_mode_variables: BTreeMap<String, BTreeMap<String, BTreeMap<u32, Value>>>,
    #[serde(default)]
    mode_scripts: BTreeMap<String, ModeScripts>,
    #[serde(default)]
    mode_rulesets: ModeRulesets,
    #[serde(default)]
    hero_ruleset_defaults: HeroRulesetDefaults,
    #[serde(default)]
    static_ray_profiles: BTreeMap<String, u16>,
    #[serde(default)]
    critical_profiles: BTreeMap<String, profiles::CriticalProfile>,
    #[serde(default)]
    tuning_floats: BTreeMap<String, f64>,
    #[serde(default)]
    static_sight_masks: BTreeMap<String, u16>,
    #[serde(default)]
    ray_receiver_catalog: ray_receivers::RawRayReceiverCatalog,
    #[serde(default)]
    junkenstein: EnemyCatalog,
    missing: Vec<u32>,
}

#[derive(Deserialize)]
pub(super) struct AssetCategoryRow {
    id: String,
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
pub enum RoomSpatialNeeds {
    #[default]
    None,
    Queries,
    EntityFacts,
    EntityTags,
}

pub(super) fn may_query_foreign_entity(mut entity: &Value) -> bool {
    while entity.get("$").and_then(Value::as_str) == Some("ClientOnly") {
        let Ok(Some(fallback)) = client_only_fallback(entity) else {
            return false;
        };
        entity = fallback;
    }
    entity.get("$").and_then(Value::as_str).is_some()
        && !native_shape(entity, crate::schema::classes::TARGET_ARRAY_FILTER, None)
}

#[derive(Clone, Copy, Default)]
pub(super) struct RoomSpatialRequirements {
    needs: RoomSpatialNeeds,
    actor_rays: bool,
}

impl RoomSpatialRequirements {
    fn merge(self, other: Self) -> Self {
        Self {
            needs: self.needs.max(other.needs),
            actor_rays: self.actor_rays || other.actor_rays,
        }
    }
}

pub(super) fn room_spatial_requirements(value: &Value) -> RoomSpatialRequirements {
    use RoomSpatialNeeds::{EntityFacts, EntityTags, None as NoQueries, Queries};

    if value.get("$").and_then(Value::as_str) == Some("ClientOnly") {
        return client_only_fallback(value)
            .ok()
            .flatten()
            .map_or_else(RoomSpatialRequirements::default, room_spatial_requirements);
    }
    match value {
        Value::Object(fields) => {
            let filter = fields.get("filter").and_then(Value::as_object);
            let tags = filter.is_some_and(|filter| filter.contains_key("tags"));
            let class = fields.get("$").and_then(Value::as_str);
            let needs = match class {
                Some("EntityMatches" | "EntitiesInRadius" | "EntityRayCast") if tags => EntityTags,
                Some("EntityMatches") => EntityFacts,
                Some("EntitiesInRadius" | "EntityRayCast")
                    if filter.is_some_and(|filter| filter.contains_key("alive")) =>
                {
                    EntityFacts
                }
                Some(
                    "EntitiesInRadius" | "SegmentClear" | "RayCast" | "EntityRayCast"
                    | "EntityPosition" | "EntityDirection",
                ) => Queries,
                Some(
                    class @ (crate::schema::classes::EXPR_CLASS_21A13145
                    | crate::schema::classes::EXPR_CLASS_2200A66D),
                ) if native_entity_operand(value, class).is_some_and(may_query_foreign_entity) => {
                    Queries
                }
                Some(crate::schema::classes::EXPR_CLASS_25ECB55F)
                    if native_target_tag_operand(value)
                        .is_some_and(|(_, entity)| may_query_foreign_entity(entity)) =>
                {
                    EntityTags
                }
                _ => NoQueries,
            };
            fields.values().map(room_spatial_requirements).fold(
                RoomSpatialRequirements {
                    needs,
                    actor_rays: class == Some("EntityRayCast"),
                },
                RoomSpatialRequirements::merge,
            )
        }
        Value::Array(values) => values.iter().map(room_spatial_requirements).fold(
            RoomSpatialRequirements::default(),
            RoomSpatialRequirements::merge,
        ),
        _ => RoomSpatialRequirements::default(),
    }
}

#[derive(Clone, Debug)]
pub struct GraphStore(pub(super) Arc<GraphStoreInner>);

impl std::ops::Deref for GraphStore {
    type Target = GraphStoreInner;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

/// CASC `.003` component flags that govern generic `OP_CREATE` movement and
/// attachment policy without any entity-GUID hardcoding.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct EntityCreateComponents {
    pub has_50ba775c: bool,
    pub has_character_mover: bool,
    pub has_contact_set: bool,
    pub has_pet: bool,
    pub has_skin_override: bool,
}

impl EntityCreateComponents {
    pub const BIT_50BA775C: u8 = 1 << 0;
    pub const BIT_CHARACTER_MOVER: u8 = 1 << 1;
    pub const BIT_CONTACT_SET: u8 = 1 << 2;
    pub const BIT_PET: u8 = 1 << 3;
    pub const BIT_SKIN_OVERRIDE: u8 = 1 << 4;

    pub const fn from_bits(bits: u8) -> Self {
        Self {
            has_50ba775c: bits & Self::BIT_50BA775C != 0,
            has_character_mover: bits & Self::BIT_CHARACTER_MOVER != 0,
            has_contact_set: bits & Self::BIT_CONTACT_SET != 0,
            has_pet: bits & Self::BIT_PET != 0,
            has_skin_override: bits & Self::BIT_SKIN_OVERRIDE != 0,
        }
    }

    pub const fn to_bits(self) -> u8 {
        (if self.has_50ba775c {
            Self::BIT_50BA775C
        } else {
            0
        }) | (if self.has_character_mover {
            Self::BIT_CHARACTER_MOVER
        } else {
            0
        }) | (if self.has_contact_set {
            Self::BIT_CONTACT_SET
        } else {
            0
        }) | (if self.has_pet { Self::BIT_PET } else { 0 })
            | (if self.has_skin_override {
                Self::BIT_SKIN_OVERRIDE
            } else {
                0
            })
    }

    pub fn from_component_names<'a>(names: impl IntoIterator<Item = &'a str>) -> Self {
        let mut out = Self::default();
        for name in names {
            match name {
                crate::schema::classes::GRAPH_CLASS_50BA775C => out.has_50ba775c = true,
                "STUCharacterMoverComponent" => out.has_character_mover = true,
                "STUContactSetComponent" => out.has_contact_set = true,
                "STUPetComponent" => out.has_pet = true,
                crate::schema::classes::OWNER_WIRE_DESCRIPTOR => out.has_skin_override = true,
                _ => {}
            }
        }
        out
    }

    pub const fn merge(self, other: Self) -> Self {
        Self {
            has_50ba775c: self.has_50ba775c || other.has_50ba775c,
            has_character_mover: self.has_character_mover || other.has_character_mover,
            has_contact_set: self.has_contact_set || other.has_contact_set,
            has_pet: self.has_pet || other.has_pet,
            has_skin_override: self.has_skin_override || other.has_skin_override,
        }
    }

    /// Entities carrying `STU_50BA775C` or `STUCharacterMoverComponent` require
    /// `OP_CREATE` `WITH_MOVEMENT` (anchored to the current tick) so the retail
    /// client initializes their mover/physics timeline at the spawn transform
    /// rather than world origin `(0, 0, 0)`. Entities without either component
    /// must not receive `WITH_MOVEMENT` when unattached.
    pub const fn requires_create_movement(self) -> bool {
        self.has_50ba775c || self.has_character_mover
    }

    /// Solid mover-driven deployables (`STUContactSetComponent` with
    /// `STUPetComponent` and a mover/physics component) must spawn in world
    /// space with Component 72 (`pet_owner`) instead of `movement_parent = owner`,
    /// avoiding 62.5 Hz parent-child collision repulsion jitter while keeping
    /// non-mover held barriers attached to their bearer.
    pub const fn forbids_parent_attachment(self) -> bool {
        self.has_contact_set && self.has_pet && self.requires_create_movement()
    }
}

#[derive(Debug)]
pub struct GraphStoreInner {
    pub(super) graphs: BTreeMap<u32, Graph>,
    pub(super) asset_categories: Option<BTreeMap<u64, BTreeSet<(u64, u64)>>>,
    pub(super) asset_textures: Option<BTreeMap<u64, u64>>,
    pub(super) view_sight_profiles: BTreeMap<u64, crate::script_init::ViewSightProfile>,
    pub(super) projected_message_topics: BTreeSet<u64>,
    pub(super) room_spatial_needs: RoomSpatialNeeds,
    pub(super) uses_spatial_actor_rays: bool,
    pub(super) uses_host_health_events: bool,
    pub(super) bodies: BTreeMap<u64, Body>,
    pub(super) persistent_projectiles: BTreeMap<u64, ProjectileDefinition>,
    pub(super) projectile_fields: BTreeMap<u64, ProjectileField>,
    pub(super) entities: BTreeMap<u64, Body>,
    pub(super) entity_mirror_components: BTreeMap<u64, (bool, bool)>,
    pub(super) entity_component_flags: BTreeMap<u64, EntityCreateComponents>,
    /// Role-evidence resolution for the presentation-only notice host,
    /// computed once per loaded catalog (see `notice_host_definition`).
    notice_hosts: OnceLock<Vec<u64>>,
    pub(super) mode_variables: BTreeMap<u64, BTreeMap<u32, ModeValue>>,
    pub(super) preset_mode_variables: BTreeMap<u64, BTreeMap<u64, BTreeMap<u32, ModeValue>>>,
    pub(super) mode_scripts: BTreeMap<u64, ModeScripts>,
    pub(super) mode_rulesets: ModeRulesets,
    pub(super) hero_ruleset_defaults: HeroRulesetDefaults,
    pub(super) static_ray_profiles: BTreeMap<u64, u16>,
    pub(super) static_sight_masks: BTreeMap<u64, u16>,
    pub(super) critical_profiles: BTreeMap<u64, profiles::CriticalProfile>,
    pub(super) tuning_floats: BTreeMap<u64, f64>,
    ray_receiver_catalog: ray_receivers::RayReceiverCatalog,
    pub(super) enemies: EnemyCatalog,
    pub(super) missing: Vec<u32>,
}

mod catalog;
mod notice_host;
mod ray_receivers;
pub use catalog::*;
