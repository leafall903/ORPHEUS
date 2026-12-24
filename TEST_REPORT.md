# S44 test report

Workspace: `G:\OW112.19\OW1-CAREER1-S44-BATCH10-PACKAGING-SMOKE`
Base: current GitHub `main`

## Final automated checks

| Check | Result |
|---|---|
| `cargo check --workspace --locked --offline` | PASS |
| `cargo build --release --locked --offline` | PASS |
| Code quality gates | PASS |
| Conformance suite | PASS, 22 passed and 16 ignored |
| Full workspace test suite | PASS, zero failures on final run |
| `orpheus --version` | PASS |
| `orpheus --help` | PASS |

## Batch verification summary

| Batch | Focus | Result |
|---|---|---|
| 1 | statescript and API compatibility | PASS |
| 2 | combat modules | PASS, 759 passed and 277 ignored |
| 3 | lobby and network | PASS |
| 4 | assets and runtime | PASS |
| 5 | platform and tooling | PASS |
| 6 | full workspace quality | PASS |
| 7 | CLI and runtime | PASS |
| 8 | protocol and serialization | PASS |
| 9 | final integration regression | PASS |
| 10 | packaging and smoke checks | PASS |

## Test caveat

The first full Batch 10 run had one transient launcher `p5_sampler` process-scan failure. The exact test was rerun independently and passed. No code change was made for that rerun.

Live manual validation against the OW1 client remains a follow-up review item. The S43 original directory was left untouched throughout the merge and test process.
