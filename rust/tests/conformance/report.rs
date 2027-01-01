use std::collections::BTreeMap;

use crate::adapters::ServerKind;
pub use crate::oracle::{DivergenceSeverity, OracleSource, VerdictV2 as Verdict};

#[derive(Clone, Debug)]
pub struct CaseOutcome {
    pub id: String,
    pub tier: String,
    pub category: String,
    pub oracle: Option<OracleSource>,
    pub verdict: Verdict,
    pub evidence: String,
}

#[derive(Clone, Debug)]
pub struct ServerSuiteResult {
    pub server: ServerKind,
    pub outcomes: Vec<CaseOutcome>,
    pub startup_error: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ThreeWayReport {
    pub generated_at: String,
    pub results: Vec<ServerSuiteResult>,
}

pub fn render_markdown(report: &ThreeWayReport) -> String {
    let mut out = String::new();
    out.push_str("# ORPHEUS Behavioral Conformance Report\n\n");
    out.push_str(&format!("Generated: `{}`\n\n", report.generated_at));

    out.push_str("## Summary Matrix\n\n");
    out.push_str("| Server | PASS | FAIL | EXACT_PARITY | DIV_LOW | DIV_MED | DIV_HIGH | SMOKE_ONLY | BLOCKED | NOT_OBS | UNSTABLE | Startup |\n");
    out.push_str(
        "| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |\n",
    );
    for res in &report.results {
        let mut pass = 0usize;
        let mut fail = 0usize;
        let mut exact = 0usize;
        let mut div_low = 0usize;
        let mut div_med = 0usize;
        let mut div_high = 0usize;
        let mut smoke = 0usize;
        let mut blocked = 0usize;
        let mut not_obs = 0usize;
        let mut unstable = 0usize;
        for o in &res.outcomes {
            match &o.verdict {
                Verdict::Pass => pass += 1,
                Verdict::Fail | Verdict::SetupFailed => fail += 1,
                Verdict::ExactParity => exact += 1,
                Verdict::Divergence(DivergenceSeverity::Low) => div_low += 1,
                Verdict::Divergence(DivergenceSeverity::Medium) => div_med += 1,
                Verdict::Divergence(DivergenceSeverity::High) => div_high += 1,
                Verdict::SmokeOnly => smoke += 1,
                Verdict::Blocked { .. } => blocked += 1,
                Verdict::NotObservable { .. } => not_obs += 1,
                Verdict::Unstable => unstable += 1,
            }
        }
        let startup = if res.startup_error.is_some() {
            "ERROR"
        } else {
            "OK"
        };
        out.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |\n",
            res.server.display_name(),
            pass,
            fail,
            exact,
            div_low,
            div_med,
            div_high,
            smoke,
            blocked,
            not_obs,
            unstable,
            startup
        ));
    }
    out.push('\n');

    for res in &report.results {
        if let Some(err) = &res.startup_error {
            out.push_str(&format!(
                "### {} Startup Error\n\n```\n{}\n```\n\n",
                res.server.display_name(),
                err
            ));
        }
    }

    type RowKey = (String, String, String);
    type RowEntries = Vec<(ServerKind, Verdict, Option<OracleSource>, String)>;
    let mut rows: BTreeMap<RowKey, RowEntries> = BTreeMap::new();
    for res in &report.results {
        for o in &res.outcomes {
            rows.entry((o.tier.clone(), o.category.clone(), o.id.clone()))
                .or_default()
                .push((
                    res.server,
                    o.verdict.clone(),
                    o.oracle.clone(),
                    o.evidence.clone(),
                ));
        }
    }

    out.push_str("## Case Matrix\n\n");
    out.push_str("| Tier | Category | Case ID | Oracle | Current Rust | Evidence |\n");
    out.push_str("| --- | --- | --- | --- | --- | --- |\n");
    for ((tier, cat, id), entries) in &rows {
        let find = |kind: ServerKind| -> (&str, String) {
            entries
                .iter()
                .find(|(k, _, _, _)| *k == kind)
                .map(|(_, v, _, e)| (v.label(), e.replace('|', "/").replace('\n', " ")))
                .unwrap_or(("-", String::new()))
        };
        let oracle_tag = entries
            .iter()
            .find_map(|(_, _, src, _)| src.as_ref().map(OracleSource::tag))
            .unwrap_or_else(|| "-".to_owned());
        let (v1, e1) = find(ServerKind::CurrentRust);
        out.push_str(&format!(
            "| `{tier}` | `{cat}` | `{id}` | `{oracle_tag}` | **{v1}** | {e1} |\n"
        ));
    }

    out
}

pub fn sample_report_for_unit_test() -> ThreeWayReport {
    ThreeWayReport {
        generated_at: "unit-test".to_owned(),
        results: vec![ServerSuiteResult {
            server: ServerKind::CurrentRust,
            outcomes: vec![
                CaseOutcome {
                    id: "pr_bot_headshot_zone_vs_bodyshot".to_owned(),
                    tier: "v2_core_world".to_owned(),
                    category: "pr_bot".to_owned(),
                    oracle: Some(OracleSource::O2Metamorphic {
                        relation: "head_vs_body_ratio".to_owned(),
                    }),
                    verdict: Verdict::Pass,
                    evidence: "body=70 crit=false; head=140 crit=true".to_owned(),
                },
                CaseOutcome {
                    id: "hero_reaper".to_owned(),
                    tier: "v2_heroes_32_slots".to_owned(),
                    category: "damage".to_owned(),
                    oracle: None,
                    verdict: Verdict::SmokeOnly,
                    evidence: "chunks=4 voices=1 creates=0 proj=0".to_owned(),
                },
            ],
            startup_error: None,
        }],
    }
}
