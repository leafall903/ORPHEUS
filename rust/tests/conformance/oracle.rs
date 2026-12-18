use std::collections::{BTreeMap, BTreeSet};

use orpheus::world::POSITION_UNITS;

use crate::wire_client::{DecodedHit, WireTelemetry};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum InvariantId {
    Inv01,
    Inv02,
    Inv03,
    Inv04,
    Inv05,
    Inv06,
    Inv07,
    Inv08,
    Inv09,
}

impl InvariantId {
    pub fn code(self) -> &'static str {
        match self {
            Self::Inv01 => "INV-01",
            Self::Inv02 => "INV-02",
            Self::Inv03 => "INV-03",
            Self::Inv04 => "INV-04",
            Self::Inv05 => "INV-05",
            Self::Inv06 => "INV-06",
            Self::Inv07 => "INV-07",
            Self::Inv08 => "INV-08",
            Self::Inv09 => "INV-09",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum OracleSource {
    O1DataTable { source_ref: String },
    O2Metamorphic { relation: String },
    O3Invariant { id: InvariantId },
    O4RetailClient,
    O5GraphConst,
    O6ThreeWayDiff,
}

impl OracleSource {
    pub fn tag(&self) -> String {
        match self {
            Self::O1DataTable { source_ref } => format!("O1({source_ref})"),
            Self::O2Metamorphic { relation } => format!("O2({relation})"),
            Self::O3Invariant { id } => format!("O3({})", id.code()),
            Self::O4RetailClient => "O4(retail_client)".to_owned(),
            Self::O5GraphConst => "O5(graph_const)".to_owned(),
            Self::O6ThreeWayDiff => "O6(3way_diff)".to_owned(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ObservableCapability {
    MovementPose,
    Hit25001,
    HealConfirm25002,
    HealEvent25003,
    DamageReceived25000,
    Death25004,
    Elimination25005,
    Voice27500,
    Component26TeamFilter,
    Component44Possession,
    Component51HealthPools,
    EntityLifecycle,
    StateScriptVariables,
    ControllerHeroSelectVar,
    ProjectileDetails,
}

impl ObservableCapability {
    pub fn is_verified(self) -> bool {
        !matches!(
            self,
            Self::StateScriptVariables | Self::ControllerHeroSelectVar | Self::ProjectileDetails
        )
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::MovementPose => "movement_pose",
            Self::Hit25001 => "msg_25001_hit",
            Self::HealConfirm25002 => "msg_25002_heal_confirm",
            Self::HealEvent25003 => "msg_25003_heal_event",
            Self::DamageReceived25000 => "msg_25000_damage_received",
            Self::Death25004 => "msg_25004_death",
            Self::Elimination25005 => "msg_25005_elimination",
            Self::Voice27500 => "msg_27500_voice",
            Self::Component26TeamFilter => "comp_26_team_filter",
            Self::Component44Possession => "comp_44_possession",
            Self::Component51HealthPools => "comp_51_health_pools",
            Self::EntityLifecycle => "entity_lifecycle",
            Self::StateScriptVariables => "statescript_variables",
            Self::ControllerHeroSelectVar => "controller_hero_select_var",
            Self::ProjectileDetails => "projectile_details",
        }
    }
}

pub fn require_observable(cap: ObservableCapability) -> Result<(), VerdictV2> {
    if cap.is_verified() {
        Ok(())
    } else {
        Err(VerdictV2::NotObservable {
            capability: cap.name().to_owned(),
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum DivergenceSeverity {
    Low,
    Medium,
    High,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum VerdictV2 {
    Pass,
    Fail,
    ExactParity,
    Divergence(DivergenceSeverity),
    Blocked { root_cause: String },
    NotObservable { capability: String },
    SetupFailed,
    HarnessError,
    Unstable,
    SmokeOnly,
}

impl VerdictV2 {
    pub fn is_pass(&self) -> bool {
        matches!(self, Self::Pass)
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Pass => "PASS",
            Self::Fail => "FAIL",
            Self::ExactParity => "EXACT_PARITY",
            Self::Divergence(DivergenceSeverity::Low) => "DIVERGENCE_LOW",
            Self::Divergence(DivergenceSeverity::Medium) => "DIVERGENCE_MEDIUM",
            Self::Divergence(DivergenceSeverity::High) => "DIVERGENCE_HIGH",
            Self::Blocked { .. } => "BLOCKED",
            Self::NotObservable { .. } => "NOT_OBSERVABLE",
            Self::SetupFailed => "SETUP_FAILED",
            Self::HarnessError => "HARNESS_ERROR",
            Self::Unstable => "UNSTABLE",
            Self::SmokeOnly => "SMOKE_ONLY",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AssertionResult {
    pub source: OracleSource,
    pub verdict: VerdictV2,
    pub evidence: String,
}

pub fn compare_quantized_position(
    a: [i64; 3],
    b: [i64; 3],
    stationary_or_opposite: bool,
) -> VerdictV2 {
    if a == b && !stationary_or_opposite {
        return VerdictV2::ExactParity;
    }
    if stationary_or_opposite {
        return VerdictV2::Divergence(DivergenceSeverity::High);
    }
    let dx = (a[0] - b[0]) as f64 / POSITION_UNITS;
    let dy = (a[1] - b[1]) as f64 / POSITION_UNITS;
    let dz = (a[2] - b[2]) as f64 / POSITION_UNITS;
    let dist = (dx * dx + dy * dy + dz * dz).sqrt();
    if dist <= 0.25 {
        VerdictV2::Divergence(DivergenceSeverity::Low)
    } else if dist <= 1.5 {
        VerdictV2::Divergence(DivergenceSeverity::Medium)
    } else {
        VerdictV2::Divergence(DivergenceSeverity::High)
    }
}

pub fn compare_timing_ticks(a: Option<u32>, b: Option<u32>) -> VerdictV2 {
    match (a, b) {
        (Some(ta), Some(tb)) => {
            let diff = ta.abs_diff(tb);
            if diff == 0 {
                VerdictV2::ExactParity
            } else if diff <= 2 {
                VerdictV2::Divergence(DivergenceSeverity::Low)
            } else if diff <= 30 {
                VerdictV2::Divergence(DivergenceSeverity::Medium)
            } else {
                VerdictV2::Divergence(DivergenceSeverity::High)
            }
        }
        (None, None) => VerdictV2::ExactParity,
        _ => VerdictV2::Divergence(DivergenceSeverity::High),
    }
}

pub fn compare_numeric(a: f64, b: f64) -> VerdictV2 {
    if a == b {
        return VerdictV2::ExactParity;
    }
    let diff = (a - b).abs();
    if diff <= 1.0 {
        return VerdictV2::Divergence(DivergenceSeverity::Low);
    }
    let same_sign = (a >= 0.0 && b >= 0.0) || (a <= 0.0 && b <= 0.0);
    let denom = a.abs().max(b.abs());
    if same_sign && denom > 0.0 && (diff / denom) <= 0.10 {
        VerdictV2::Divergence(DivergenceSeverity::Medium)
    } else {
        VerdictV2::Divergence(DivergenceSeverity::High)
    }
}

pub fn compare_guid_sets(a: &BTreeSet<u64>, b: &BTreeSet<u64>, is_primary: bool) -> VerdictV2 {
    if a == b {
        VerdictV2::ExactParity
    } else if is_primary {
        VerdictV2::Divergence(DivergenceSeverity::High)
    } else {
        VerdictV2::Divergence(DivergenceSeverity::Medium)
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum CanonicalEntity {
    SelfController,
    SelfBody,
    Bot(usize),
    OwnedEntity {
        owner: Box<CanonicalEntity>,
        definition: u32,
        ordinal: usize,
    },
    Unmapped(u32),
}

#[derive(Clone, Debug, Default)]
pub struct EntityAlignment {
    pub raw_to_canonical: BTreeMap<u32, CanonicalEntity>,
}

impl EntityAlignment {
    pub fn from_telemetry(
        telemetry: &WireTelemetry,
        bot_spawners: &[[f32; 3]],
        owned_links: &[(u32, u32)],
    ) -> Self {
        let mut raw_to_canonical = BTreeMap::new();
        let mut self_controller = None;
        let mut self_body = None;

        for entity in telemetry.entities.values() {
            if (entity.entity & 0xFFFF_F0FF) == 0xA000_0000 && entity.entity != 0 {
                self_controller = Some(entity.entity);
                if let Some(body) = entity.possessed_body {
                    if body != 0 {
                        self_body = Some(body);
                    }
                }
            }
        }
        if let Some(ctrl) = self_controller {
            raw_to_canonical.insert(ctrl, CanonicalEntity::SelfController);
        }
        if let Some(body) = self_body {
            raw_to_canonical.insert(body, CanonicalEntity::SelfBody);
        }

        for entity in telemetry.entities.values() {
            if (entity.entity & 0xFFFF_0000) == 0xC000_0000 {
                if let Some(pos) = entity.pos {
                    let best = bot_spawners
                        .iter()
                        .enumerate()
                        .min_by(|(_, a), (_, b)| {
                            let da = (a[0] - pos[0]).powi(2)
                                + (a[1] - pos[1]).powi(2)
                                + (a[2] - pos[2]).powi(2);
                            let db = (b[0] - pos[0]).powi(2)
                                + (b[1] - pos[1]).powi(2)
                                + (b[2] - pos[2]).powi(2);
                            da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
                        })
                        .map(|(idx, _)| idx);
                    if let Some(idx) = best {
                        raw_to_canonical.insert(entity.entity, CanonicalEntity::Bot(idx));
                    }
                }
            }
        }

        let owner_map: BTreeMap<u32, u32> = owned_links.iter().copied().collect();
        let mut ordinals: BTreeMap<(CanonicalEntity, u32), usize> = BTreeMap::new();
        for &(_, child, def) in &telemetry.created_events {
            if raw_to_canonical.contains_key(&child) {
                continue;
            }
            if let Some(&owner_raw) = owner_map.get(&child) {
                let owner_canon = raw_to_canonical
                    .get(&owner_raw)
                    .cloned()
                    .unwrap_or(CanonicalEntity::Unmapped(owner_raw));
                let def_id = def.unwrap_or(0);
                let ord = ordinals
                    .entry((owner_canon.clone(), def_id))
                    .and_modify(|c| *c += 1)
                    .or_insert(0);
                raw_to_canonical.insert(
                    child,
                    CanonicalEntity::OwnedEntity {
                        owner: Box::new(owner_canon),
                        definition: def_id,
                        ordinal: *ord,
                    },
                );
            }
        }

        Self { raw_to_canonical }
    }

    pub fn canonical_of(&self, raw: u32) -> CanonicalEntity {
        self.raw_to_canonical
            .get(&raw)
            .cloned()
            .unwrap_or(CanonicalEntity::Unmapped(raw))
    }
}

pub fn align_events_by_frame<'a, T>(
    a: &'a [(u32, T)],
    b: &'a [(u32, T)],
    max_window: u32,
) -> Vec<(Option<&'a T>, Option<&'a T>)> {
    let mut used_b = vec![false; b.len()];
    let mut pairs = Vec::new();
    for (fa, va) in a {
        let mut best_idx = None;
        let mut best_diff = u32::MAX;
        for (idx, (fb, _)) in b.iter().enumerate() {
            if used_b[idx] {
                continue;
            }
            let diff = fa.abs_diff(*fb);
            if diff <= max_window && diff < best_diff {
                best_diff = diff;
                best_idx = Some(idx);
            }
        }
        if let Some(idx) = best_idx {
            used_b[idx] = true;
            pairs.push((Some(va), Some(&b[idx].1)));
        } else {
            pairs.push((Some(va), None));
        }
    }
    for (idx, (_, vb)) in b.iter().enumerate() {
        if !used_b[idx] {
            pairs.push((None, Some(vb)));
        }
    }
    pairs
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum DependencyLayer {
    L0Handshake,
    L1SpawnAndSelect,
    L2Movement,
    L2BInPlaceAbility,
    L3WalkToAnchor,
    L4TerrainInteraction,
    L5MultiPeerStart,
    L6DuelAndTeam,
    L7TeamSynergyAnd6v6,
}

#[derive(Clone, Debug)]
pub struct LayeredCase {
    pub id: String,
    pub layer: DependencyLayer,
    pub depends_on: Vec<String>,
    pub verdict: VerdictV2,
}

pub fn propagate_blocks(cases: &mut [LayeredCase]) {
    let mut failed_by_id: BTreeMap<String, String> = BTreeMap::new();
    for case in cases.iter() {
        let failed = matches!(
            case.verdict,
            VerdictV2::Fail
                | VerdictV2::SetupFailed
                | VerdictV2::HarnessError
                | VerdictV2::Divergence(DivergenceSeverity::High)
        );
        if failed {
            failed_by_id.insert(case.id.clone(), case.id.clone());
        } else if let VerdictV2::Blocked { root_cause } = &case.verdict {
            failed_by_id.insert(case.id.clone(), root_cause.clone());
        }
    }
    for case in cases.iter_mut() {
        for dep in &case.depends_on {
            if let Some(root) = failed_by_id.get(dep) {
                case.verdict = VerdictV2::Blocked {
                    root_cause: root.clone(),
                };
                failed_by_id.insert(case.id.clone(), root.clone());
                break;
            }
        }
    }
}

pub fn resolve_with_replay(first: VerdictV2, replay: Option<VerdictV2>) -> VerdictV2 {
    let needs_replay = matches!(
        first,
        VerdictV2::Fail | VerdictV2::Divergence(DivergenceSeverity::High)
    );
    if !needs_replay {
        return first;
    }
    match replay {
        Some(rep) if rep == first => first,
        Some(_) => VerdictV2::Unstable,
        None => first,
    }
}

pub fn eval_o2_head_vs_body(
    head_hits: &[DecodedHit],
    body_hits: &[DecodedHit],
    can_crit: bool,
) -> AssertionResult {
    let source = OracleSource::O2Metamorphic {
        relation: "head_vs_body_ratio".to_owned(),
    };
    if let Err(v) = require_observable(ObservableCapability::Hit25001) {
        return AssertionResult {
            source,
            verdict: v,
            evidence: "Hit25001 not observable".to_owned(),
        };
    }
    if head_hits.is_empty() || body_hits.is_empty() {
        return AssertionResult {
            source,
            verdict: VerdictV2::Fail,
            evidence: format!(
                "missing hits: head={} body={}",
                head_hits.len(),
                body_hits.len()
            ),
        };
    }
    let head_dealt = head_hits[0].dealt;
    let body_dealt = body_hits[0].dealt;
    let head_crit = head_hits.iter().any(|h| h.critical);
    let body_crit = body_hits.iter().any(|h| h.critical);

    let ok = if can_crit {
        head_crit && !body_crit && head_dealt > body_dealt
    } else {
        !head_crit && !body_crit && head_dealt == body_dealt
    };
    AssertionResult {
        source,
        verdict: if ok { VerdictV2::Pass } else { VerdictV2::Fail },
        evidence: format!(
            "can_crit={can_crit} head=({head_dealt}, crit={head_crit}) body=({body_dealt}, crit={body_crit})"
        ),
    }
}

pub fn eval_inv01_low_ceiling_snap(
    start_y: f64,
    end_y: f64,
    pitch_deg: f64,
    legal_ascent: bool,
    solid_ceiling_between: bool,
) -> AssertionResult {
    let source = OracleSource::O3Invariant {
        id: InvariantId::Inv01,
    };
    let violated =
        !legal_ascent && pitch_deg >= -10.0 && (end_y - start_y) > 2.0 && solid_ceiling_between;
    AssertionResult {
        source,
        verdict: if violated {
            VerdictV2::Fail
        } else {
            VerdictV2::Pass
        },
        evidence: format!(
            "start_y={start_y:.2} end_y={end_y:.2} pitch={pitch_deg:.1} legal_ascent={legal_ascent} ceiling={solid_ceiling_between}"
        ),
    }
}

pub fn eval_inv02_finite_grounded_recoverable(
    positions: &[[f32; 3]],
    ground_y: f32,
    post_move_delta_xz: f32,
) -> AssertionResult {
    let source = OracleSource::O3Invariant {
        id: InvariantId::Inv02,
    };
    let all_finite = positions
        .iter()
        .all(|p| p.iter().all(|axis| axis.is_finite()));
    let above_ground = positions.iter().all(|p| p[1] >= ground_y - 0.1);
    let recovered = post_move_delta_xz > 0.05;
    let ok = all_finite && above_ground && recovered;
    AssertionResult {
        source,
        verdict: if ok { VerdictV2::Pass } else { VerdictV2::Fail },
        evidence: format!(
            "finite={all_finite} above_ground={above_ground} post_move_xz={post_move_delta_xz:.3}"
        ),
    }
}

pub fn eval_inv03_ui_not_closed(cap_ok: bool, stayed_open_30_ticks: bool) -> AssertionResult {
    let source = OracleSource::O3Invariant {
        id: InvariantId::Inv03,
    };
    if !cap_ok {
        return AssertionResult {
            source,
            verdict: VerdictV2::NotObservable {
                capability: ObservableCapability::ControllerHeroSelectVar
                    .name()
                    .to_owned(),
            },
            evidence: "controller hero-select var requires S2 probe".to_owned(),
        };
    }
    AssertionResult {
        source,
        verdict: if stayed_open_30_ticks {
            VerdictV2::Pass
        } else {
            VerdictV2::Fail
        },
        evidence: format!("stayed_open_30_ticks={stayed_open_30_ticks}"),
    }
}

pub fn eval_inv04_unauthorized_rejected(
    state_changed: bool,
    server_error: bool,
) -> AssertionResult {
    let source = OracleSource::O3Invariant {
        id: InvariantId::Inv04,
    };
    let ok = !state_changed && !server_error;
    AssertionResult {
        source,
        verdict: if ok { VerdictV2::Pass } else { VerdictV2::Fail },
        evidence: format!("state_changed={state_changed} server_error={server_error}"),
    }
}

pub fn eval_inv05_counter_proof_no_trigger(triggered: bool) -> AssertionResult {
    let source = OracleSource::O3Invariant {
        id: InvariantId::Inv05,
    };
    AssertionResult {
        source,
        verdict: if triggered {
            VerdictV2::Fail
        } else {
            VerdictV2::Pass
        },
        evidence: format!("counter_proof_triggered={triggered}"),
    }
}

pub fn eval_inv06_lifecycle_zero_leak(
    owned_entities: &[u32],
    cleanup_tick: u32,
    window_ticks: u32,
    destroyed_events: &[(u32, u32)],
) -> AssertionResult {
    let source = OracleSource::O3Invariant {
        id: InvariantId::Inv06,
    };
    let leaked: Vec<u32> = owned_entities
        .iter()
        .copied()
        .filter(|&ent| {
            !destroyed_events.iter().any(|&(tick, destroyed_ent)| {
                destroyed_ent == ent
                    && tick >= cleanup_tick
                    && tick <= cleanup_tick.saturating_add(window_ticks)
            })
        })
        .collect();
    AssertionResult {
        source,
        verdict: if leaked.is_empty() {
            VerdictV2::Pass
        } else {
            VerdictV2::Fail
        },
        evidence: format!(
            "owned={} leaked={leaked:?} cleanup_tick={cleanup_tick} window={window_ticks}",
            owned_entities.len()
        ),
    }
}

pub fn eval_inv07_ult_charge_conservation(
    illegal_gain_observed: bool,
    interrupted_ult_cleared: bool,
) -> AssertionResult {
    let source = OracleSource::O3Invariant {
        id: InvariantId::Inv07,
    };
    let ok = !illegal_gain_observed && interrupted_ult_cleared;
    AssertionResult {
        source,
        verdict: if ok { VerdictV2::Pass } else { VerdictV2::Fail },
        evidence: format!(
            "illegal_gain={illegal_gain_observed} interrupted_cleared={interrupted_ult_cleared}"
        ),
    }
}

pub fn eval_inv08_dot_temporal(
    damage_ticks: &[u32],
    cleanse_or_death_tick: Option<u32>,
    min_expected_ticks: usize,
    grace_ticks: u32,
) -> AssertionResult {
    let source = OracleSource::O3Invariant {
        id: InvariantId::Inv08,
    };
    let distinct_ticks: BTreeSet<u32> = damage_ticks.iter().copied().collect();
    let multi_tick_ok = distinct_ticks.len() >= min_expected_ticks;
    let truncated_ok = match cleanse_or_death_tick {
        Some(cutoff) => damage_ticks
            .iter()
            .all(|&t| t <= cutoff.saturating_add(grace_ticks)),
        None => true,
    };
    let ok = multi_tick_ok && truncated_ok;
    AssertionResult {
        source,
        verdict: if ok { VerdictV2::Pass } else { VerdictV2::Fail },
        evidence: format!(
            "distinct_ticks={} min_expected={min_expected_ticks} cutoff={cleanse_or_death_tick:?} truncated_ok={truncated_ok}",
            distinct_ticks.len()
        ),
    }
}

pub fn eval_inv09_team_consistency(
    viewer_team_filters: &[(u8, u64)],
    expected_team: u8,
    deflect_ownership_transferred: Option<bool>,
) -> AssertionResult {
    let source = OracleSource::O3Invariant {
        id: InvariantId::Inv09,
    };
    let expected_bit = 0x0080_0000_u64 << u32::from(expected_team);
    let filters_ok = !viewer_team_filters.is_empty()
        && viewer_team_filters
            .iter()
            .all(|&(_, filter)| (filter & 0xFF80_0000) == expected_bit);
    let deflect_ok = deflect_ownership_transferred.unwrap_or(true);
    let ok = filters_ok && deflect_ok;
    AssertionResult {
        source,
        verdict: if ok { VerdictV2::Pass } else { VerdictV2::Fail },
        evidence: format!(
            "viewers={} expected_team={expected_team} filters_ok={filters_ok} deflect_ok={deflect_ok}",
            viewer_team_filters.len()
        ),
    }
}
