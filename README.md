# ORPHEUS

[![Build](https://github.com/leafall903/ORPHEUS/actions/workflows/public-checks.yml/badge.svg?branch=main)](https://github.com/leafall903/ORPHEUS/actions/workflows/public-checks.yml?query=branch%3Amain)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Discord](https://img.shields.io/badge/Discord-Join-5865F2?logo=discord&logoColor=white)](https://discord.gg/6TjFpGxMsW)

---

* [Introduction](#introduction)
* [Requirements](#requirements)
* [Building & Testing](#building--testing)
* [Reporting Issues](#reporting-issues)
* [Submitting Fixes](#submitting-fixes)
* [License](#license)
* [Links](#links)

## Introduction

ORPHEUS is an open-source multiplayer server framework written in Rust.

It is organized as a modular Cargo workspace covering networking, state simulation, scripting, data extraction, and runtime tooling. Community involvement is welcome.

A separate source-available sibling workspace, [EURYDICE](https://github.com/leafall903/EURYDICE), is derived from ORPHEUS under a non-commercial license while ORPHEUS remains independently maintained under MIT.

## Requirements

- Rust `1.85+`
- x64 MSVC Build Tools on Windows for full native builds (Linux supports portable crates and cross-compilation)

## Building & Testing

```bash
git clone https://github.com/leafall903/ORPHEUS.git
cd ORPHEUS

cargo fmt --all -- --check
cargo test --locked --workspace
```

See [Architecture](docs/NATIVE_SERVER_ARCHITECTURE.md) and [Runtime Data](data/README.md) for workspace layout and runtime details.

## Reporting Issues

Issues can be reported via the [GitHub issue tracker](https://github.com/leafall903/ORPHEUS/issues).

Please search existing issues before opening a new one to avoid duplicates.

## Submitting Fixes

Fixes and improvements are submitted as pull requests via GitHub. Please read [CONTRIBUTING.md](CONTRIBUTING.md), [CODE_STYLE.md](CODE_STYLE.md), and [CLA.md](CLA.md) before submitting a pull request.

## License

License: MIT

Read [LICENSE](LICENSE) and [CREDITS.md](CREDITS.md).

## Links

* [Architecture](docs/NATIVE_SERVER_ARCHITECTURE.md)
* [Status](docs/STATE.md)
* [Roadmap](docs/ROADMAP.md)
* [EURYDICE](https://github.com/leafall903/EURYDICE)
* [Discord](https://discord.gg/6TjFpGxMsW)
