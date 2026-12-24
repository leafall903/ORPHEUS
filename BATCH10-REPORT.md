# Batch 10 packaging and smoke

工作区：G:\OW112.19\OW1-CAREER1-S44-BATCH10-PACKAGING-SMOKE

验证：
- cargo check --locked --offline：通过
- cargo build --release --locked --offline：通过
- orpheus --version：通过
- orpheus --help：通过
- 全量自动化测试：首次仅 launcher 的 p5_sampler 进程扫描测试失败
- 单独重跑该测试：通过，1 passed, 0 failed

本次失败为进程扫描环境波动，重跑已通过。S43 原始目录未修改，所有副本、日志和报告均在 G 盘。
