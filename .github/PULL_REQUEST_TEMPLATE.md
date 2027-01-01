## Change

<!-- Describe the change, the behavior it affects, and the related issue if available. -->

## Verification

<!-- Check the lanes you ran. Record the commands or steps and the outcome, including failures or skips. -->

### GitHub CI / Headless (required for every PR)
- [ ] `cargo fmt --all -- --check` and `cargo test --locked --test code_quality_gates`
- [ ] Default & `inspector,lua-mods` workspace tests + `cargo test --locked --workspace --all-targets --no-run` (keeps `#[ignore]` live tests compiling)
- [ ] Conformance headless & Golden Trace offline replay (`cargo test --locked --test conformance`, including `golden_trace_offline_client_prediction_regression`)

### Local Live-Client L3 (`Overwatch.exe` 104319, `#[ignore]`)
- [ ] Not applicable / pending (explain why; do not claim live client acceptance without running it)
- [ ] Passed local live conformance suite(s) via `ORPHEUS_CONFORMANCE_ONLY=<filter>` (paste suite name, case pass/fail counts, and exported Golden Trace path if updated)

<!-- For gameplay changes, give the build, map and mode, hero and action, and expected and observed results. Keep protocol/Golden Trace observations separate from live client HUD, animation, effects, and audio observations. -->

## Review

- [ ] I followed [CODE_STYLE.md](https://github.com/leafall903/ORPHEUS/blob/main/CODE_STYLE.md) (named schema constants, concise "why" comments, clean-room MIT independence).
- [ ] Zero hardcoded GUIDs, zero display-name branches, and zero manual static JSON fallbacks (verified identical under `zhCN` and pseudo-localized names).
- [ ] Zero new `#[allow(dead_code)]`, `SmokeOnly`, `let _ =` error swallowing, or loosened assertion thresholds.
- [ ] Added or fixed ability/physics tests genuinely execute the target mechanism and production code, and clearly distinguish cloud CI results from local L3 live-client results.
- [ ] I reviewed the diff and kept it scoped to this change.
- [ ] For behavior changes, I included a [shared contract](https://github.com/leafall903/ORPHEUS/blob/main/docs/BEHAVIOR_CONTRACTS.md) or documented the reproduction, evidence gap and follow-up, with client acceptance status.
- [ ] For Rust server changes, I followed the [architecture rules](https://github.com/leafall903/ORPHEUS/blob/main/docs/NATIVE_SERVER_ARCHITECTURE.md#rust-contribution-rules) and documented any behavior changes with reference evidence.
- [ ] I updated `CHANGELOG.md` and the relevant verification record when applicable.
- [ ] I removed credentials, keys, account identifiers, IP addresses, and personal paths from any shared evidence. Game files, runtime data, and complete captures stay in local storage.
- [ ] By submitting or merging this pull request, I agree to the [Contributor License Agreement (CLA)](https://github.com/leafall903/ORPHEUS/blob/main/CLA.md), confirm my contribution is original or properly attributed, and confirm it contains no proprietary game files.
