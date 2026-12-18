use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::oracle::{DivergenceSeverity, OracleSource, VerdictV2};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PointerChainSpec {
    pub base_rva: u64,
    pub offsets: Vec<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct P5SamplerProfile {
    pub schema_version: u32,
    pub build: u32,
    pub calibration_status: String,
    pub sample_hz: u32,
    pub pe_time_date_stamp: Option<u32>,
    pub pe_size_of_image: Option<u32>,
    pub g2_pos_chain: Option<PointerChainSpec>,
    pub g2_vel_chain: Option<PointerChainSpec>,
    pub g3_reticle_chain: Option<PointerChainSpec>,
    pub notes: String,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct P5TapeSample {
    pub tick: u32,
    pub position: [f32; 3],
    pub velocity: Option<[f32; 3]>,
    pub reticle: Option<[f32; 3]>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct O4CalibrationResult {
    pub oracle: String,
    pub verdict: VerdictV2,
    pub matched_samples: usize,
    pub mean_err_cm: f64,
    pub p95_err_cm: f64,
    pub max_err_cm: f64,
}

pub fn default_p5_profile_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join("conformance")
        .join("v2")
        .join("p5_sampler_profile_104319.json")
}

pub fn load_p5_profile(path: &Path) -> Result<P5SamplerProfile, String> {
    let raw = fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    serde_json::from_str(&raw).map_err(|e| format!("parse {}: {e}", path.display()))
}

pub fn format_jsonl_tape(samples: &[P5TapeSample]) -> Result<String, String> {
    let mut out = String::new();
    for s in samples {
        let line = serde_json::to_string(s).map_err(|e| format!("serialize sample: {e}"))?;
        out.push_str(&line);
        out.push('\n');
    }
    Ok(out)
}

pub fn parse_jsonl_tape(raw: &str) -> Result<Vec<P5TapeSample>, String> {
    let mut samples = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let s: P5TapeSample =
            serde_json::from_str(trimmed).map_err(|e| format!("parse tape line: {e}"))?;
        samples.push(s);
    }
    Ok(samples)
}

pub fn compare_o4_trajectory(
    client_tape: &[P5TapeSample],
    server_tape: &[P5TapeSample],
    profile: &P5SamplerProfile,
) -> O4CalibrationResult {
    let oracle = OracleSource::O4RetailClient.tag();
    if profile.calibration_status != "verified"
        || profile.g2_pos_chain.is_none()
        || profile.pe_time_date_stamp.is_none()
    {
        return O4CalibrationResult {
            oracle,
            verdict: VerdictV2::NotObservable {
                capability: "cap.p5_o4_calibrated_offsets".to_owned(),
            },
            matched_samples: 0,
            mean_err_cm: 0.0,
            p95_err_cm: 0.0,
            max_err_cm: 0.0,
        };
    }

    let mut errs_cm = Vec::new();
    for c in client_tape {
        if let Some(s) = server_tape.iter().find(|s| s.tick == c.tick) {
            let dx = f64::from(c.position[0] - s.position[0]);
            let dy = f64::from(c.position[1] - s.position[1]);
            let dz = f64::from(c.position[2] - s.position[2]);
            let dist_cm = (dx * dx + dy * dy + dz * dz).sqrt() * 100.0;
            errs_cm.push(dist_cm);
        }
    }
    if errs_cm.is_empty() {
        return O4CalibrationResult {
            oracle,
            verdict: VerdictV2::SetupFailed,
            matched_samples: 0,
            mean_err_cm: 0.0,
            p95_err_cm: 0.0,
            max_err_cm: 0.0,
        };
    }
    errs_cm.sort_by(|a, b| a.total_cmp(b));
    let matched_samples = errs_cm.len();
    let mean_err_cm = errs_cm.iter().sum::<f64>() / matched_samples as f64;
    let p95_idx = ((matched_samples as f64 * 0.95).ceil() as usize)
        .saturating_sub(1)
        .min(matched_samples - 1);
    let p95_err_cm = errs_cm[p95_idx];
    let max_err_cm = errs_cm[matched_samples - 1];

    let verdict = if max_err_cm <= 1.0 {
        VerdictV2::ExactParity
    } else if max_err_cm <= 5.0 {
        VerdictV2::Divergence(DivergenceSeverity::Low)
    } else if max_err_cm <= 20.0 {
        VerdictV2::Divergence(DivergenceSeverity::Medium)
    } else {
        VerdictV2::Divergence(DivergenceSeverity::High)
    };

    O4CalibrationResult {
        oracle,
        verdict,
        matched_samples,
        mean_err_cm,
        p95_err_cm,
        max_err_cm,
    }
}

pub fn check_g4_determinism(tape_a: &[P5TapeSample], tape_b: &[P5TapeSample]) -> bool {
    if tape_a.len() != tape_b.len() {
        return false;
    }
    tape_a.iter().zip(tape_b.iter()).all(|(a, b)| {
        a.tick == b.tick
            && a.position.map(f32::to_bits) == b.position.map(f32::to_bits)
            && a.reticle.map(|r| r.map(f32::to_bits)) == b.reticle.map(|r| r.map(f32::to_bits))
    })
}

pub fn run_p5_readiness_probe() -> Result<PathBuf, String> {
    let profile = load_p5_profile(&default_p5_profile_path())?;
    let game_path_file = std::env::var_os("LOCALAPPDATA")
        .map(|p| PathBuf::from(p).join("ORPHEUS").join("game_path.txt"));

    let game_exe = game_path_file
        .as_ref()
        .and_then(|p| fs::read_to_string(p).ok())
        .map(|s| PathBuf::from(s.trim()));

    let pe_summary = match game_exe.as_ref().filter(|p| p.is_file()) {
        Some(exe) => match orpheus_launcher::p5_sampler::read_pe_fingerprint(exe) {
            Ok(fp) => format!(
                "FOUND `{}` (`TimeDateStamp=0x{:08X}`, `SizeOfImage=0x{:08X}`)",
                exe.display(),
                fp.time_date_stamp,
                fp.size_of_image
            ),
            Err(e) => format!("ERROR reading `{}`: {e}", exe.display()),
        },
        None => format!("NOT_FOUND ({game_exe:?})"),
    };

    let self_attach_ok =
        orpheus_launcher::p5_sampler::ReadOnlyProcessSampler::attach_readonly(std::process::id())
            .is_ok();

    let o4 = compare_o4_trajectory(&[], &[], &profile);
    let mut md = String::new();
    md.push_str("# ORPHEUS 104319 Conformance V2 — Stage D P5 Passive Sampler Readiness\n\n");
    md.push_str(&format!(
        "- Profile: `calibration_status={}`, `build={}`, `sample_hz={}`\n",
        profile.calibration_status, profile.build, profile.sample_hz
    ));
    md.push_str(&format!("- Client PE Probe: {pe_summary}\n"));
    md.push_str(&format!(
        "- Win32 Read-Only Self-Process Attach (`PROCESS_VM_READ | PROCESS_QUERY_INFORMATION`): `{self_attach_ok}`\n"
    ));
    md.push_str(&format!(
        "- O4 Degradation Verdict (while uncalibrated): `{}`\n",
        o4.verdict.label()
    ));

    let out_dir = PathBuf::from(
        r"C:\Users\dongl\.gemini\antigravity\brain\e45f5f04-724e-40e6-8070-9f3acfb3359b",
    );
    let _ = fs::create_dir_all(&out_dir);
    let out_path = out_dir.join("CONFORMANCE_STAGE_D_P5_REPORT.md");
    fs::write(&out_path, &md).map_err(|e| format!("write Stage D report: {e}"))?;
    println!("{md}");
    Ok(out_path)
}
