# S44 integration PR

## Summary

This pull request integrates the S44 implementation into the current `main` baseline of ORPHEUS. The work was merged in bounded module batches and kept the S43 source snapshot unchanged.

The integration covers the statescript compatibility layer, combat simulation, lobby and network services, assets and runtime support, platform tooling, protocol serialization, and the final CLI/runtime packaging path. AI battle content is intentionally excluded from this PR and is tracked separately.

## What changed

- Align the complete workspace with the current ORPHEUS baseline before applying S44 changes.
- Integrate statescript and related runtime APIs, including the compatibility shim required by the S43-facing script surface.
- Integrate combat replication, projectile flight, projectile wire formats, and combat service tests.
- Integrate lobby, wire, and relay modules.
- Integrate assets, content, casc, and runtime modules.
- Integrate launcher, inspector, workshop, Lua module, macro, and golden-trace tooling.\n- Keep custom AI battle assets and bot-specific behavior changes out of this PR.
- Integrate protocol and serialization coverage for bnet, STU, golden traces, and workshop files.
- Add or update behavior fixtures, conformance runners, documentation, and public CI metadata.
- Add batch reports documenting the merge and verification sequence.

## Review notes

- The source of truth for the untouched S43 snapshot is outside this repository and was not modified.
- The historical `feat/memcpy-unified` remote branch is no longer present. This PR targets the repository's current `main` branch, which already contains the earlier memcpy integration.
- The remaining validation gap is live manual OW1 client verification. The automated workspace and CLI checks listed below pass.

## Validation

See `TEST_REPORT.md` for the complete command-level report.

- `cargo check --workspace --locked --offline` passed.
- Release build passed.
- Code quality gates passed.
- Conformance suite passed.
- Full workspace tests passed with zero failures on the final run.
- CLI `--version` and `--help` smoke checks passed.
- The launcher `p5_sampler` process-scan test passed when rerun independently after one transient environment failure.

## Requested review

Please review the module boundaries, the statescript API compatibility changes, the combat and protocol behavior fixtures, and the final CI/build configuration before merging.

