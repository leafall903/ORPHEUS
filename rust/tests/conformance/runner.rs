use crate::adapters::{ManagedServer, ServerKind, default_runtime_dir};
use crate::probes::execute_all_probes;
use crate::report::{ServerSuiteResult, ThreeWayReport, write_report};
use crate::schema::{load_all_corpora, validate_corpora, validate_mandatory_mechanics};

pub fn run_live_three_way() -> Result<(), String> {
    let corpora = load_all_corpora()?;
    validate_corpora(&corpora)?;
    validate_mandatory_mechanics(&corpora)?;
    let runtime_dir = default_runtime_dir();

    let mut results = Vec::new();
    for kind in [
        ServerKind::CurrentRust,
        ServerKind::MemcpyRust,
        ServerKind::PythonZxym,
    ] {
        eprintln!("[conformance] starting {} ...", kind.display_name());
        match ManagedServer::spawn(kind, &runtime_dir) {
            Ok(server) => {
                let res = match execute_all_probes(&server.endpoints, &corpora) {
                    Ok(outcomes) => ServerSuiteResult {
                        server: kind,
                        outcomes,
                        startup_error: None,
                    },
                    Err(err) => {
                        let logs = server.recent_logs().join("\n");
                        ServerSuiteResult {
                            server: kind,
                            outcomes: Vec::new(),
                            startup_error: Some(format!("{err}\n--- server logs ---\n{logs}")),
                        }
                    }
                };
                results.push(res);
            }
            Err(err) => {
                eprintln!(
                    "[conformance] {} failed to start: {err}",
                    kind.display_name()
                );
                results.push(ServerSuiteResult {
                    server: kind,
                    outcomes: Vec::new(),
                    startup_error: Some(err),
                });
            }
        }
    }

    let report = ThreeWayReport {
        generated_at: format!("{:?}", std::time::SystemTime::now()),
        results,
    };
    let path = write_report(&report)?;
    eprintln!("[conformance] wrote 3-way report to {}", path.display());
    Ok(())
}
