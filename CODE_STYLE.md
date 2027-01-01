# Code Style & Review Guidelines (ORPHEUS)

This document covers readability and design conventions that automated tools (`rustfmt`, `clippy`, and `code_quality_gates`) cannot check on their own.

## 1. Architecture-First & Clean-Room MIT Independence

Before adding or changing behavior:

- **Evaluate ORPHEUS's existing architecture first:** Reuse ORPHEUS's generic, data-driven Rust systems (`Bevy ECS`, `orpheus-statescript`, `orpheus-assets`) rather than adding one-off hero/map branches or duplicated helpers.
- **Keep ORPHEUS strictly MIT:** Never copy or mechanically translate non-MIT code (such as `OpenWatch Snapshot License 1.0` or `AGPLv3` implementations) into ORPHEUS. Derive behavior independently from `104319` protocol facts, authored STU/StateScript data, and live-client observations.

## 2. Named Schema & Protocol Constants

Prefer named constants over raw literals in gameplay, VM, and simulation code:

- Put STU class/field names and hashes in `orpheus-stu::schema` (e.g., `schema::fields::*`) instead of scattering raw hex hashes or magic strings in logic.
- Name protocol opcodes, message IDs, and state slot indices explicitly at module scope.

## 3. Comment "Why", Not "What"

Write short comments (1–2 sentences) only where intent or external constraints are not obvious from the code:

- Non-obvious protocol bit offsets, wire endianness, and packet ordering invariants.
- StateScript slot indices, lifecycle transitions, and `104319` client timing/prediction assumptions.
- Skip comments that simply restate the line of code below them.

## 4. Focused Functions & Adjacent Tests

- Keep functions short with a single clear responsibility; use early returns to avoid deep nesting.
- Group files by cohesive responsibility so readers can navigate a subsystem at a glance.
- Keep unit tests next to the implementation they verify, and include at least one negative/boundary case for non-trivial behavior changes.
