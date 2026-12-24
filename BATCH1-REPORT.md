# Batch 1 statescript and combat alignment

工作区：S44-BATCH1-STATESCRIPT-COMPAT

## 合并范围

为保持 API 代际一致，本批次采用远端完整兼容层，而不是只替换单个 statescript 文件：

- statescript
- runtime
- physics
- sim
- assets
- stu
- core
- collision
- 顶层 rust/src
- lobby、relay、launcher、inspector
- 远端测试与 fixtures
- Cargo.toml、Cargo.lock、build.rs

S43 原始目录未修改。

## 验证

- cargo check --locked --offline：通过
- cargo build --release --locked --offline：通过，生成 target/release/orpheus.exe
- code_quality_gates：14 passed, 0 failed
- conformance：22 passed, 0 failed, 16 ignored
- cli_unified：8 passed, 0 failed, 1 ignored
- workspace cargo test：除 1 个环境权限测试外，其余测试通过

唯一失败是 runtime_preflight 的 server_loads_the_graph_bundle_enriched_by_the_runtime_packer，临时目录创建在 C:UsersAdministrator 时返回 Windows 权限错误 5。该失败发生在测试环境权限，不是 Rust 编译错误。

日志：

- compat-check6.log
- build-final.log
- quality-final.log
- conformance-final.log
- tests-final3.log
