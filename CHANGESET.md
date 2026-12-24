# S44 change manifest

Base branch: `main`
Source branch: `codex/s44-integration-pr`
Comparison: local verified S44 workspace against `origin/main`

## Scope

- 197 changed files
- 103 added files
- 94 modified files

## Module groups

| Group | Areas covered |
|---|---|
| Statescript and runtime | `rust/crates/statescript`, `runtime`, `physics`, `sim`, `core`, `collision`, `stu`, root runtime wiring |
| Combat | `game_combat`, `game_replication`, `projectile_flight`, `game_projectiles`, `projectile_wire`, combat service tests |
| Lobby and network | `lobby`, `wire`, `relay`, game connection and service integration |
| Assets and content | `assets`, `content`, `casc`, runtime content loading and related fixtures |
| Platform and tooling | launcher, inspector, workshop, Lua module, macro, golden-trace tooling |
| Protocol and serialization | bnet, STU, wire codecs, golden trace readers and writers |
| Conformance and fixtures | behavior fixtures, conformance runners, protocol probes, regression cases |
| Documentation and CI | README updates, state and behavior docs, PR template, public checks and release workflows |

## Deliberately excluded

- The S43 original snapshot was not edited.\n- Custom AI battle assets, squad scripts, native squad fixtures, and bot-specific behavior changes are excluded and will be reviewed separately.
- Build artifacts, local target directories, and the packaged executable are not part of the GitHub change set.
- No GitHub branch was force-updated and no existing remote branch was deleted.

