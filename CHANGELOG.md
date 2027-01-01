# Changelog

## Unreleased

- Modular native Rust server workspace (`orpheus-*` crates) covering networking, ECS simulation, StateScript VM, scripting, collision/navigation, and runtime tooling.
- Automated workspace quality gates (`code_quality_gates`) and behavioral conformance test suites.
- MIT license, CLA, and streamlined developer documentation.
- **Practice Range casts and deployables**: Rebounding projectiles retain a single prediction identity for the caster; Dynamite settles on the floor and its landing timer retires it; Mei's ultimate uses the same prediction path. Sentry Turrets stay at the point of impact, Teleporter pads accept `interact` from allies in both directions, Shadow Step reaches the confirmed marker, Ice Wall columns expire together, and recasting Barrier Projector replaces the caster's previous dome.
- **Headless hero regressions and portable checks**: Added [86 synthetic regressions for ten heroes](docs/HERO_HEADLESS_TESTS.md) covering movement, weapon fire, deployables, status effects, and damage settlement, plus 9 offline checks for the live suite. Bounded loopback waits in headless UDP tests without advancing simulation time, and scoped Windows launcher imports to Windows.
