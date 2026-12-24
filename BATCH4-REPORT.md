# Batch 4 assets and runtime

工作区：S44-BATCH4-ASSETS-RUNTIME

范围：orpheus-assets、orpheus-content、orpheus-casc、orpheus-runtime。

验证：
- cargo check --locked --offline：通过
- assets/content/casc 测试：通过，45、12、3、10 等测试组全部无失败
- runtime 测试：8 项准备包测试因 Windows 临时目录权限错误 5 失败，其他 runtime 测试通过
- 单独重跑 assets/content/casc：通过，0 failed

runtime 失败都发生在测试创建 C:UsersAdministrator 临时目录时，属于当前 Windows 测试账户权限问题。S43 原始目录未修改。
