//! Parallel ready-queue DAG executor with incremental derivation reuse.

#![forbid(unsafe_code)]

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    sync::{
        Condvar, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
};

use sha2::{Digest, Sha256};

use crate::{
    DERIVATIONS, Derivation, Install, MANIFEST, OUTPUTS, Output, ProgressCtx, ProgressSink, Result,
    asset_error, collision, enriched, graphs, heroes, navigation, parallel,
    state::{self, DerivationRecord, DerivedState, FileRecord},
    write_output,
};

const MANIFEST_SCHEMA: &str = "orpheus-runtime-copy-v1";

/// Summary returned by [`execute_incremental`].
pub struct BuildSummary {
    pub written: Vec<PathBuf>,
    pub updated_derivations: Vec<&'static str>,
    pub reused_derivations: Vec<&'static str>,
    pub total_derivations: usize,
    pub derivation_records: BTreeMap<String, DerivationRecord>,
}

struct DagState {
    completed: BTreeSet<&'static str>,
    in_flight: BTreeSet<&'static str>,
    failed: Option<String>,
    results: BTreeMap<&'static str, (DerivationRecord, Vec<String>)>,
}

/// Execute `names` (a subset of `DERIVATIONS`) in parallel DAG order, reusing
/// clean derivations from `prev_state` when `force_full` is `false`.
///
/// When `emit_manifest` is `true`, updates `outputs.txt` and `manifest.json`
/// deterministically from the merged derivation records (no disk re-reads!).
pub fn execute_incremental(
    install: &Install,
    out: &Path,
    names: &[&str],
    prev_state: Option<&DerivedState>,
    force_full: bool,
    emit_manifest: bool,
    sink: &dyn ProgressSink,
) -> Result<BuildSummary> {
    for &requested in names {
        if !DERIVATIONS.iter().any(|d| d.name == requested) {
            return Err(asset_error(format!("unknown derivation {requested:?}")));
        }
    }
    fs::create_dir_all(out)?;

    let wanted: BTreeSet<&str> = names.iter().copied().collect();
    let ordered_target: Vec<&'static Derivation> = DERIVATIONS
        .iter()
        .filter(|d| wanted.contains(d.name))
        .collect();

    let dirty: BTreeSet<&'static str> = if force_full {
        ordered_target.iter().map(|d| d.name).collect()
    } else {
        state::compute_dirty_derivations(out, prev_state, names)
    };

    let dirty_list: Vec<&'static Derivation> = ordered_target
        .iter()
        .copied()
        .filter(|d| dirty.contains(d.name))
        .collect();
    let reused_names: Vec<&'static str> = ordered_target
        .iter()
        .filter(|d| !dirty.contains(d.name))
        .map(|d| d.name)
        .collect();
    let updated_names: Vec<&'static str> = dirty_list.iter().map(|d| d.name).collect();

    // Run only dirty derivations using a ready-queue bounded by the shared thread budget.
    let total_steps = dirty_list.len() + usize::from(emit_manifest);
    let total_steps_display = total_steps.max(1);
    let step_counter = AtomicUsize::new(0);

    let dag_mutex = Mutex::new(DagState {
        completed: reused_names.iter().copied().collect(),
        in_flight: BTreeSet::new(),
        failed: None,
        results: BTreeMap::new(),
    });
    let dag_cond = Condvar::new();

    if !dirty_list.is_empty() {
        let lease = parallel::borrow_workers(dirty_list.len().saturating_sub(1));
        let worker_count = lease.total();

        thread::scope(|scope| {
            let mut handles = Vec::with_capacity(worker_count.saturating_sub(1));
            for _ in 0..worker_count {
                let dirty_ref = &dirty_list;
                let dirty_set_ref = &dirty;
                let mutex_ref = &dag_mutex;
                let cond_ref = &dag_cond;
                let counter_ref = &step_counter;
                let worker = move || {
                    loop {
                        let next_deriv = {
                            let mut guard = mutex_ref.lock().expect("dag mutex");
                            loop {
                                if guard.failed.is_some() {
                                    return;
                                }
                                let ready = dirty_ref.iter().copied().find(|d| {
                                    !guard.completed.contains(d.name)
                                        && !guard.in_flight.contains(d.name)
                                        && d.deps.iter().all(|dep| {
                                            !dirty_set_ref.contains(dep)
                                                || guard.completed.contains(dep)
                                        })
                                });
                                if let Some(d) = ready {
                                    guard.in_flight.insert(d.name);
                                    break Some(d);
                                }
                                let all_done =
                                    dirty_ref.iter().all(|d| guard.completed.contains(d.name));
                                if all_done {
                                    return;
                                }
                                guard = cond_ref.wait(guard).expect("dag condvar");
                            }
                        };
                        let Some(derivation) = next_deriv else {
                            return;
                        };
                        let step_index = counter_ref.fetch_add(1, Ordering::Relaxed) + 1;
                        let ctx = ProgressCtx {
                            step_index: step_index.min(total_steps_display),
                            total_steps: total_steps_display,
                            step_name: derivation.name,
                            sink,
                        };
                        let outcome = run_one_derivation(install, out, derivation, prev_state, ctx);
                        let mut guard = mutex_ref.lock().expect("dag mutex");
                        guard.in_flight.remove(derivation.name);
                        match outcome {
                            Ok((record, rel_paths)) => {
                                guard.completed.insert(derivation.name);
                                guard.results.insert(derivation.name, (record, rel_paths));
                            }
                            Err(err) => {
                                if guard.failed.is_none() {
                                    guard.failed = Some(format!("{}: {err}", derivation.name));
                                }
                            }
                        }
                        cond_ref.notify_all();
                    }
                };
                if handles.len() + 1 < worker_count {
                    handles.push(scope.spawn(worker));
                } else {
                    worker();
                }
            }
            for handle in handles {
                handle.join().expect("dag derivation worker panicked");
            }
        });
    }

    let mut final_state = dag_mutex.into_inner().expect("dag mutex");
    if let Some(err) = final_state.failed {
        return Err(asset_error(err));
    }

    // Merge derivation records in canonical `DERIVATIONS` order.
    let mut derivation_records: BTreeMap<String, DerivationRecord> = BTreeMap::new();
    let mut written = Vec::new();
    let mut outputs_list = String::new();
    let mut manifest_hashes: BTreeMap<String, String> = BTreeMap::new();

    for derivation in ordered_target {
        if let Some((record, rel_paths)) = final_state.results.remove(derivation.name) {
            for rel in rel_paths {
                written.push(out.join(&rel));
                outputs_list.push_str(&format!("{}\t{rel}\n", derivation.name));
            }
            for (rel, file_rec) in &record.files {
                manifest_hashes.insert(rel.clone(), file_rec.sha256.clone());
            }
            derivation_records.insert(derivation.name.to_owned(), record);
        } else if let Some(prev) = prev_state {
            if let Some(record) = prev.derivations.get(derivation.name) {
                for (rel, file_rec) in &record.files {
                    written.push(out.join(rel));
                    outputs_list.push_str(&format!("{}\t{rel}\n", derivation.name));
                    manifest_hashes.insert(rel.clone(), file_rec.sha256.clone());
                }
                derivation_records.insert(derivation.name.to_owned(), record.clone());
            }
        }
    }

    // Remove stale files from re-run derivations that are no longer emitted by any derivation.
    if let Some(prev) = prev_state {
        let live_files: BTreeSet<&str> = manifest_hashes.keys().map(String::as_str).collect();
        for name in &updated_names {
            if let Some(old_rec) = prev.derivations.get(*name) {
                for old_rel in old_rec.files.keys() {
                    if !live_files.contains(old_rel.as_str()) {
                        let stale_path = out.join(old_rel);
                        drop(fs::remove_file(stale_path));
                    }
                }
            }
        }
    }

    state::write_atomic_bytes(&out.join(OUTPUTS), outputs_list.as_bytes())?;

    if emit_manifest {
        let ctx = ProgressCtx {
            step_index: total_steps_display,
            total_steps: total_steps_display,
            step_name: "manifest",
            sink,
        };
        ctx.report(0, 1, MANIFEST);
        let manifest = serde_json::json!({
            "schema": MANIFEST_SCHEMA,
            "sha256": manifest_hashes,
        });
        let mut bytes = serde_json::to_vec_pretty(&manifest).expect("manifest JSON serializes");
        bytes.push(b'\n');
        state::write_atomic_bytes(&out.join(MANIFEST), &bytes)?;
        ctx.report(1, 1, MANIFEST);
    }

    Ok(BuildSummary {
        written,
        updated_derivations: updated_names,
        reused_derivations: reused_names,
        total_derivations: names.len(),
        derivation_records,
    })
}

fn run_one_derivation(
    install: &Install,
    out: &Path,
    derivation: &Derivation,
    _prev_state: Option<&DerivedState>,
    ctx: ProgressCtx<'_>,
) -> Result<(DerivationRecord, Vec<String>)> {
    let outputs: Vec<Output> = match derivation.name {
        "heroes" => heroes::derive_with_progress(install, out, ctx)?,
        "enriched" => enriched::derive_with_progress(install, out, ctx)?,
        "collision" => collision::derive_with_progress(install, out, ctx)?,
        "navigation" => navigation::derive_with_progress(install, out, ctx)?,
        "graphs" => graphs::derive_with_progress(install, out, ctx)?,
        _ => {
            ctx.report(0, 1, "");
            let out_vec = (derivation.derive)(install, out)?;
            ctx.report(1, 1, "");
            out_vec
        }
    };

    let mut files = BTreeMap::new();
    let mut rel_paths = Vec::with_capacity(outputs.len());
    for output in outputs {
        write_output(out, &output)?;
        let norm_rel = output.path.replace('\\', "/");
        let sha256 = format!("{:x}", Sha256::digest(&output.bytes));
        files.insert(
            norm_rel.clone(),
            FileRecord {
                sha256,
                len: output.bytes.len() as u64,
            },
        );
        rel_paths.push(norm_rel);
    }
    let record = DerivationRecord {
        code_key: state::derivation_code_key(derivation.name).to_owned(),
        files,
    };
    Ok((record, rel_paths))
}
