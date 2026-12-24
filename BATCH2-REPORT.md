# Batch 2 combat modules

工作区：S44-BATCH2-COMBAT

范围：orpheus-sim 的 game_combat、game_replication、projectile_flight、game_projectiles、projectile_wire。

验证：
- cargo check --locked --offline：通过
- cargo test -p orpheus-sim --lib --locked --offline：759 passed, 277 ignored, 0 failed
- cargo test -p orpheus-sim --tests --locked --offline：759 passed, 277 ignored, 0 failed

没有修改 S43 原始目录，也没有进行客户端实机测试。
