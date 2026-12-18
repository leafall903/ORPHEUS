# ORPHEUS · `memcpy-fixes` & `ZXYM12.11` 全价值数据驱动移植总计划

> **总目标**：将 `origin/memcpy-fixes@8a418ea4` 的全部 **412 份行为契约**与 `ZXYM12.11.rar`（Build 419）积累的**全部非 AI 客户端协议、中继/启动器、大厅/社交/职责队列、渲染/Wire 编解码、32 英雄与全模式地图实机发现**，全部改造成 **100% 由 `104319` CASC（`.003` / `.01B` / `.00C` / `.03B` / `.097` / `.0C5` / 地图块）数据驱动的通用 Rust ECS + StateScript 引擎能力**——零硬编码、零英雄旁路，先不移植 VS-AI 电脑英雄战术大脑（仅保留其底层通用控制器/名片/席位协议）。本计划执行完毕后，`origin/memcpy-fixes` 与 `ZXYM12.11.rar` 在非 AI 领域将**彻底归零剩余价值**。

---

## 一、 基线盘点与零硬编码铁律

### 1. 当前基线
| 分支 / 来源 | Commit / Build | 状态与定位 |
| --- | --- | --- |
| `origin/rust` | `71adc78d` | 主开发分支（已开启分支保护，需 7/7 GitHub Actions 全绿） |
| **统一主线 PR `#226` (`feat/memcpy-unified`)** | `39473d9f` | **Draft / 活跃主线**；已合入 `#222` + `#225` + 阶段 0/1/2 + `Aetheria-ona/integration/memcpy-104319` + 斜面地面探测与放置凸包修复，14 项门禁与 7/7 CI 全绿 |
| PR `#222` (`feat/memcpy-stage1`) | `6abf110a` | **Closed (superseded by #226)**；全部 90 commits 与作者历史完整保留在 `#226` |
| PR `#225` (`feat/venom-mine-ecs-presentation`) | `f1c3c24c` | **Closed (superseded by #226)**；全部 commit 与作者历史通过 `cd44b712` 合入 `#226` |
| `Aetheria-ona/ORPHEUS` (`integration/memcpy-104319`) | `2d2b2b57` | **已合入 `#226`**；带入 104319 四模式（攻防/推车/混合/控制）、运载车、出生室/路径门、破坏物、静止载具、血包、刚体与季节预设（300+ 文件，`+57k` 行） |
| `origin/memcpy-fixes` | `8a418ea4` | 源分支（412 份契约）：**301 份**已在 `#226`、**14 份**代码已落地待补 JSON、剩余 **13 项 `honest gaps`** + **25 份共享底层引擎契约** + **59 项英雄/投射物验收契约**，全部已入本计划 |
| 参考资料 `ZXYM12.11.rar` | Build 419 (`2026-12-11`) | Python 版 `ow174` 实机核对参考库（668 模块 / 209 份文档）；经二次全量审计，除有意排除的 VS-AI 决策逻辑外，全部平台/协议/Wire/英雄/地图价值均已拆解入本计划 |

### 2. 零硬编码铁律（将 Python 经验转化为通用 Rust 引擎机制）
`ZXYM12.11`（Python）为了快速验证写了大量英雄专属文件和魔数；在 ORPHEUS Rust 仓中，**只提取它的“原版 `1.74` 客户端协议真相”，绝不照搬硬编码结构**。每一条实机经验都必须按以下映射落地：

| 实机真相（源自 `ZXYM12.11` / `memcpy-fixes`） | 严禁照抄的做法 | ORPHEUS Rust 零硬编码实现方式 |
| --- | --- | --- |
| 某些实体 `OP_CREATE` 必须带 `WITH_MOVEMENT`（冰墙/炮台/岩浆池/矩阵），某些带了模型会消失（艾什雷管） | 按实体 GUID `if def in (...)` 特判 | `orpheus-assets` 导出 `.003` 组件位图（`STU_50BA775C`、`STUCharacterMoverComponent`、`STUContactSetComponent`、`STUPetComponent`、`STUModelComponent`），`sim` 自动决定 `WITH_MOVEMENT`、`frame_back = current_tick` 与世界坐标挂载 |
| 多数部署物传英雄皮肤主题会导致客户端直接丢模型，唯有英雄形态召唤物才继承皮肤 | 按技能名写 `skin=(0, False)` 白名单 | `orpheus-assets` 从 CASC 皮肤覆写表（`0x0A6`）派生每个 `.003` 是否支持皮肤主题，缺省自动用空皮肤 `(0, false)` |
| 实体缩放、碰撞半径/凸包、暴击免疫、护甲减伤类型、弹跳弹性、引信、非循环动画时长 | 常量写死在英雄文件 | 全部由 `orpheus-assets` 从 `.003` / `.01B` / `.03B`（`STU_99720FE9`） / `.097` / 动画资产导出，喂入通用物理、伤害池与 `anim_timing` |
| 护盾血条、哨戒炮展开、传送门漩涡、轮胎镜头与血条、裂地猛击裂纹、闪回动画、第三人称挂点特效 | 手工塞变量号/状态号/特效表 | 补齐 `orpheus-statescript` 与 `script_codecs` 原版 STU 节点与 Wire 载荷家族（`Shockwave` / `TwoVectorsS64` / `Time16S64` / `NoneU8` / `Blink` / `Flags13` / `bit` / `stack_counter` / `H=0` `m_remoteSyncNodes` 绑定 / `STUStatescriptActionEffect` 16 条批处理），让原版 `.01B` 图自己驱动 |
| 全模式出生室、门禁光墙、占领区、攻守本地化提示、死亡观战、名片 `20308`、好友/组队/职责队列 | 离线手写表与模式特判 | 全部由 `orpheus-assets` 从地图与 `.0C5`/`.01B`/队列/目录资产推导，由通用模式机与 `orpheus-lobby` 协议状态机消费 |

**强约束**：全程守住 14 项 [code_quality_gates.rs](../rust/tests/code_quality_gates.rs)（单文件 `< 1,500` 行、生产零 `.unwrap()`、零非 Rust 脚本、零英雄 GUID / 静态技能表 / 十进制图号硬编码、`#![forbid(unsafe_code)]` 仅限 `launcher`/`relay`），以及唯一 `bevy_ecs::World`（`RoomScriptWorld`）单一宿主原则。

---

## 二、 8 阶段实施路线图

### 阶段 0：工程底座、中继与调试闭环加固（✅ 已完成 · `c998cb2c`）
1. **修复纯 Rust 中继原生 Windows Hook 失败**：在 [gallery_patch.rs](../rust/crates/relay/src/gallery_patch.rs) 放开 `PAGE_EXECUTE_WRITECOPY` 回退的 `ops.is_wine()` 限制（[win_relay.rs](../rust/crates/relay/src/win_relay.rs) `tv_usec` 已为 `0`），解决 `stage=preview constructor exchange error=87`。
2. **Windows 62.5 Hz 高精度定时器**：在 [win_timer.rs](../rust/crates/launcher/src/win_timer.rs) 落地 `timeBeginPeriod(1)` / `timeEndPeriod(1)` RAII 保护。
3. **服务端日志落盘与清理警告**：`orpheus.exe` 同步写入 `orpheus_server.log`；清零 `router.rs` `dead_code` 警告。

---

### 阶段 1：将 PR `#225` 干净合并进 PR `#222`（`6abf110a`），统一集成基线（✅ 已完成 · `cd44b712`）
- 合并 `origin/pr/225` 到 `origin/pr/222`，解清 26 个重叠文件中的 4 处核心语义冲突（部署物表现、观察者重投影、三元归属路由、StateScript 表达式查询），并在主仓建立统一 Draft PR `#226`、关闭旧 PR `#222` / `#225`。

---

### 阶段 2：收割 `ZXYM12.11` 5 大通用客户端协议机制 + 合流 `integration/memcpy-104319` + 斜面探测修复（✅ 已完成 · `0eba6e41` / `07624b16` / `39473d9f`）
1. CASC 4-bit 组件标志驱动的 `OP_CREATE` `WITH_MOVEMENT` / `frame_back` / 世界坐标挂载策略。
2. 新实体首帧 `action_sequence` 防吞动作（`queue_full_replaying_callouts`）。
3. `StateKind::CameraOrbit`（`m_F4669F53`/`m_1A76C130` 解析）与组件 `44`/`72` 临时控制权交接及归还平滑窗口。
4. 通用换英雄/离场 ECS 部署物回收 + 射手预测主弹体回绑。
5. 通用滞空冲量补步落地 + 发送队列拥塞优先保本机位姿。
6. 合入 `Aetheria-ona:integration/memcpy-104319`（`2d2b2b57`），并修复地图放置物碰撞引入的 6 处斜面地面探测与凸包缩放问题（`39473d9f`）。

---

### 阶段 2.5：平台、启动器、大厅路由与基础线缆 P0 隐患清零（✅ 已完成 · 源自 `ZXYM12.11` 二次全量审计）
先把二次审计照出的 **Rust 现网实机硬 Bug** 与**通用底层短板**一次性修净，确保后续每个实机验收阶段零干扰：
1. **修复大厅两条现网失效路由（`router.rs` / `handler.rs`）**
   - [router.rs](../rust/src/server/router.rs)：将 `ReqCareerProfile (22206)` 的协议组从错误的 `Crcode::Profiles` 改为 `Crcode::SocialOut`，并让 `CareerProfileRequest::reply` 查 `accounts.by_id(target_lo)` 支持查看他人/好友生涯概况；
   - [handler.rs](../rust/src/server/handler.rs)：在 `handle_settings` 的 `#[recv(...)]` 补回漏注册的 `ReqSettingsValues (22204)`（解决灵敏度/英雄键位/准星/关闭弹窗保存丢失），注册 `ReqItemSeen (GalleryOut/24501)` 静默处理（消除画廊刷屏），并在 [lobby_player_messages.rs](../rust/crates/lobby/src/lobby_player_messages.rs) 当 `+0x120` 存在但缺 `+0x4` 时同样默认开启击杀播报。
2. **修复客户端 `Settings_v0.ini` 300 FPS 跌落陷阱 + 启动器/注入器加固**
   - [launcher/src/lib.rs](../rust/crates/launcher/src/lib.rs)：启动前自动检查 `%USERPROFILE%\Documents\Overwatch\Settings\Settings_v0.ini` 的 `[Render.13] FrameRateCap`，将 OW2 留下的 `> 300` 值自动钳回 `300`（根治 1.74 启动掉 30 FPS）；新增 `--unlimited-fps` / `--max-fps <30..=300>`（写入 `UseCustomFrameRateLimit=1`、`LimitToRefresh=0`、`VerticalSyncEnabled=0`）与 `--tournament` 参数；
   - [win_inject.rs](../rust/crates/launcher/src/win_inject.rs)：改用 `CreateToolhelp32Snapshot` 校验模块加载（替代 32 位 `GetExitCodeThread` 误判 64 位基址）、解析目标进程 forwarded `LoadLibraryW`、瞬态快照错误（`18/24/299`）重试、子进程早退检测，以及优雅关闭同安装路径残留 `Overwatch.exe`（不影响 OW2）。
3. **修复 `orpheus host` (`0.0.0.0`) 绑定与 `--game-host` / 账号与画廊校验**
   - [server.rs](../rust/src/server.rs)：允许 `orpheus host` 绑定 `0.0.0.0`，接入 `--game-host` 并经已实现的 `match_handoff::game_host(public, reached, peer)` 下发 `20600` 局域网/公网正确地址；
   - [accounts/mod.rs](../rust/crates/lobby/src/accounts/mod.rs) & [lobby_session.rs](../rust/crates/lobby/src/lobby_session.rs) & [collection.rs](../rust/crates/lobby/src/collection.rs)：模板克隆新账号清空社交字段、`by_battle_tag` 拒绝重名歧义、`resolve_battle_tag` 核对归一化名称、`Collection::equip` 校验拥有权/槽位/英雄归属。
4. **校验 `OP_DESTROY` `ch2` 爆心契约、补全部署物皮肤策略、实体缩放与 `62.5 Hz` 小房间同步**
   - [game_projectiles.rs](../rust/crates/sim/src/game_projectiles.rs) & [observed_projectiles.rs](../rust/crates/sim/src/game_replication/observed_projectiles.rs)：经核对行为契约 [projectile-predicted-release-visual-v1.json](../fixtures/behavior/projectile-predicted-release-visual-v1.json)，射手预测主视角本体刻意保持 `release(frame, 1)` 防重复播放特效，远端观察者已由 `observed_projectiles.rs` 使用 `release_at(..., pos, 1)` 发送真实爆心；
   - [world/mod.rs](../rust/crates/sim/src/world/mod.rs) & [input_and_weapons.rs](../rust/crates/sim/src/game_replication/delivery/input_and_weapons.rs)：为 `world::Create` 补可选 `scale: Option<[f32; 3]>`；由 `orpheus-assets` 导出 `.003` 是否支持皮肤覆写，非英雄外观部署物统一用空皮肤 `(0, false)`（修复 `create.skin = mine.skin` 等问题）；
   - [room_thread.rs](../rust/src/game_service/room_thread.rs) & [game_clock.rs](../rust/crates/sim/src/game_clock.rs)：小房间（真人 `<= 4`）与活跃服务端位移/瞄准预览/锁敌状态自动开启 `62.5 Hz` 满帧同步；将发送队列拥塞保底从仅 `own` 本体扩展到脱手移动实体（如自毁机甲）。

---

### 阶段 3：补齐核心 Wire 载荷/镜头/动作通道，并击穿 PR `#222` 暴露的 5 个实机硬伤 ✅
先打通阶段 3 实机强依赖的 3 条通用引擎通道，再逐一验收 [STATE.md](STATE.md) 挂着的 5 项实机硬伤：
- **前置通用通道（零硬编码）**：
  1. **补完 5 处未完成 StateScript Wire 编码器**：在 [script_codecs.rs](../rust/crates/statescript/src/script_codecs.rs) 与 [projection.rs](../rust/crates/sim/src/script_snapshot_wire/projection.rs) 补齐 `Family::Shockwave`（`has_list`、`n`、`items`、`f` 传播距离）、`Family::TwoVectorsS64`（可选 6 个 `f32`）、`Family::Flags13`（`H=0` 同步 `low/more/high`）、`Family::Time16S64` / `NoneU8` / `Blink` 真实载荷，并在 `Family::parse()` 补注册 `"bit"`（`STU_4BD2E886`）与 `"stack_counter"`（`STU_491F6FF1`）。
  2. **完整打通 `STUStatescriptActionEffect` 与 16 条动作批处理**：放开 [nodes/mod.rs](../rust/crates/statescript/src/script_init/vm/nodes/mod.rs) 过窄的 `m_37B02425`/`m_dataFlow` 过滤，捕获所有联网 `STUStatescriptActionEffect`（含第三人称挂点、爆炸、冲击波与 `0x1C7` 音效）；将 [encode.rs](../rust/crates/sim/src/script_snapshot_wire/encode.rs) 单条 `apply_callout` 升级为单帧最多 16 条批处理 + 晚进房 `action_floor`，并实机核对动作列表位布局。
  3. **将 `active_camera_orbit()` 接入 `sim` + `STU_CB3CA9A2` + 宠体相机基线 ACK 门槛**：消费阶段 2 已解析的 `m_F4669F53`/`m_1A76C130` 净空字段，补齐 `STU_CB3CA9A2` 相机地面偏移表达式，并在 [remote_control.rs](../rust/crates/sim/src/game_replication/delivery/remote_control.rs) 等待宠体相机基线 ACK 后再切换组件 `44`。
- **5 项实机硬伤验收**：
  1. **莱因哈特护盾（屏障）客户端可见性与弧形血条**：屏障实体先写入 `current/max` 血量变量再启视觉脚本、校验组件 `72` 与 `OP_CREATE` 运动/挂载字段，实机确认盾面、血条、阻挡敌弹与友方穿透。
  2. **莱因哈特冲锋（Charge）钉墙伤害、冲锋相机与撞后解锁技能**：屏蔽冲锋期间冲突的客户端相机状态，修通撞人夹带、撞墙伤害与能力结束态释放。
  3. **烈焰打击外观/穿透轨迹 & 裂地猛击冲击波裂纹/倒地动画**：由完整 `Shockwave` 载荷驱动 `0 -> 20m` 地面裂纹与目标倒地动画。
  4. **狂鼠轮胎（RIP-Tire）完整实机闭环**：前摇保持组件 `44` 在本体肩部镜头 → 激活等基线 ACK 移交轮胎并做地面高度防钻地 → 真实 CASC 重力与净空驾驶镜头 → 10 秒倒计时/血量 HUD → 原版引爆 VM 语义 + 击杀播报 + 归还本体平滑校正。
  5. **巴蒂斯特增幅矩阵 + 黑百合剧毒诡雷联合实机验收**：双客户端验证矩阵双增幅与坐标、诡雷空皮肤可见性/待机动画/指示箭头与毒伤回收。

---

### 阶段 4：清零 `origin/memcpy-fixes@8a418ea4` 全部通用底座缺口 + `orpheus-assets` 9 项 CASC 推导补全 ✅ 已完成
将 `origin/memcpy-fixes` 全部非英雄专属缺口（**13 项 `honest gaps` + 审计补出的 25 份共享底层契约 + 14 份已落地契约 JSON 回补**）及 `orpheus-assets` 全部缺失推导一次性清零：

- **4A · `honest gaps` · 实体同步与投射物（6 项）**
  1. `animation-elapsed-time-v1`（动画已播时长布局编码，配合 `4F` 非循环动画 CASC 时长）
  2. `projectile-native-motion-state-v1`（投射物原生运动状态同步）
  3. `projectile-owner-existence-v1`（投射物归属实体存在性校验）
  4. `shot-owner-presentation-capture-v1`（射击归属表现捕获）
  5. `native-owner-marker-inputs-v1`（原生归属标记输入同步）
  6. `room-script-actor-publication-v1`（房间脚本角色发布）
- **4B · `honest gaps` · 空间与放置判定（3 项）**
  7. `capsule-placement-v1`（胶囊体放置合法性检查）
  8. `deployable-sight-origin-v1`（部署物视线/炮口起点计算）
  9. `relative-model-frame-volume-v1`（相对模型局部坐标系体积）
- **4C · `honest gaps` · 战斗事件与击杀播报（2 项）**
  10. `confirmed-elimination-gameplay-v1`（确认击杀后的 StateScript 监听分发）
  11. `kill-feed-admission-v1`（击杀播报准入队列 `3000ms` 等待观看者界面与归属就绪）
- **4D · `honest gaps` · 机器人与大厅（2 项）**
  12. `stock-bot-timed-motion-v1`（靶场机器人定时运动）
  13. `lobby-ambient-chat-v1`（大厅环境聊天）
- **4E · `memcpy-fixes` 补漏的 25 份共享引擎/表现/生命周期契约（全部归零）**
  - *资产/模型/目录（5）*：`body-animation-alias-subset-v1`（`0x0C80...0175` 有限施法动画防藏枪卡死）、`pet-bone-frame-v1`、`static-tracker-profile-v1`、`voice-catalog-completeness-v1`、`projectile-script-closure-v1`；
  - *实体/控制器/VM 作用域（6）*：`dead-body-foreign-variable-v1`、`foreign-controller-body-v1`、`attached-pet-create-clock-v1`、`pet-hostility-filter-v1`、`pet-placement-pose-v1`、`pet-script-retirement-v1`；
  - *生命/屏障/状态表现（5）*：`entity-health-presentation-v1`、`universal-barrier-presentation-health-v1`、`support-status-hostility-v1`、`support-marker-peer-consumer-v1`、`support-target-marker-coverage-v1`；
  - *弹体/即Hit/齐射生命周期（13）*：`owner-volley-ammo-seed-v1`、`owner-volley-context-v1`、`persistent-projectile-owner-v1`、`observed-hitscan-delivery-v1`、`predicted-projectile-observer-v1`、`projectile-authored-predicted-release-v1`、`projectile-termination-lifetime-v1`、`projectile-authored-amplification-v1`、`projectile-controlled-presentation-v1`、`projectile-fuse-and-burn-v1`、`projectile-native-continuation-v1`、`projectile-native-motion-v1`、`projectile-nullable-aim-v1`；
  - *通用接收者/广播/死亡选择/移动基准（8）*：`npc-authored-throttle-v1`、`npc-recipient-move-to-v1`、`recipient-control-caster-v1`、`repeated-ultimate-cast-presentation-v1`、`summon-cast-voice-v1`、`team-reveal-v1`、`hero-death-ally-selection-v1`、`native-movement-receiver-goldens-v1`（并同步回补 14 份已落地代码的契约 JSON）。
- **4F · `orpheus-assets` 9 项 CASC 推导补全 + `H=0` 远端绑定 & 通用移动校正**
  1. **`.03B` (`STU_99720FE9`) 暴击倍率覆写 + `m_BC54C84B` 额外暴击系数**（消除硬编码 `2.0x`，覆盖暴击免疫 `1.0x` 与开镜 `2.5x`）；
  2. **`STUGenericSettings_HeroSettings`**（每英雄默认操作布尔/数值设置自动注入躯体初值）；
  3. **有限施法与非循环 `STUStatescriptStateAnim` CASC 时长全量导出**（`0x0C80...0175` + 32 英雄非循环技能/近战/装填时长，接入 `anim_timing.rs` 并尊重 `m_2DEAE6A9` 终态保持）；
  4. **宠体/部署物/变身躯体的 `model_hardpoints` 与 `reference_bones`**（扩展 `attach_stock_models` 覆盖 `entities`，支撑炮台炮口、机甲/小D.Va、鲍勃、轮胎）；
  5. **`projectile_fields` 完整闭包**（侦察箭类显形场 + 旅行伤害体积，消除空导出）；
  6. **`.097` 静态射线 `m_CBCB2AB9` 回退**（移除 `store/catalog.rs` 对 `0x0690...002B` 的手写回退）；
  7. **非核心模式 `hero_defaults` 规则集展开**（让死斗/团死/决斗/夺旗/行动档案共享 `GetGameRulesetValue`）；
  8. **`.003` 默认缩放、皮肤覆写能力、接触凸包/半径与 `STUModelComponent` 标志导出**；
  9. **协议底层补全**：`projection.rs` 支持 `H=0` 观察者变量绑定按 `m_remoteSyncNodes` 槽位与位宽编码（防客户端越界崩溃）；[mover_correction.rs](../rust/crates/physics/src/mover_correction.rs) 补齐普通平地移动/落定/行走技能（`var 23184`）校正窗口及跨包单调 `last_command_ack` 下限。

---

### 阶段 5：榨干 `memcpy-fixes` 剩余 59 项英雄契约 + `ZXYM12.11` 32 英雄全部实机机制（按通用机制分 4 批收口）
严禁按英雄写旁路，全部按通用物理、生命池与 StateScript 机制补齐并解除对应 `#[ignore]`：

- **5A ✅ · 屏障 / 矩阵 / 机甲 / 生命池与护甲机制**
  - 通用持盾/放置屏障碰撞网格（`.00C` 派生）与能量/护盾回复；通用伤害吸收矩阵拦截；通用变身/乘员脱离（`possession` + 组件 `72` 归属消除己方红 `!` 警报）；
  - 补齐 [vitals.rs](../rust/crates/sim/src/vitals.rs) 全部 104319 伤害与护甲池语义：Comp 51 临时护盾 `bytes[17]=0`（深蓝额外护盾）、`Pool::wire()` 临时护甲 `bytes[18]=1`（橙色临时护甲 + `HUD_MAX_HEALTH` 同步）、`health_floor`（保底血量上限）、OW1 光束护甲 `-30%`（`0.7x`）、DoT 无视护甲减伤、`.03B` 活跃暴击倍率覆写；
  - 通用可摧毁部署物独立受击箱与实体柱体碰撞（含单柱击碎、护甲修理与承托）。
  - *验收英雄*：莱因哈特、布里吉塔、奥丽莎、西格玛（盾 + 引力乱流飞行 + 巨石）、温斯顿（罩子 + 暴怒 1000 血）、查莉娅（双盾边框/吸收返能 + 黑洞）、D.Va（矩阵、推进+自毁机甲、弹射/呼叫朝向）、巴蒂斯特（维生力场 `health_floor` + 准星）。
- **5B ✅ · 弹跳 / 引信 / 齐射散射 / 多阶段弹体与特殊位移物理**
  - 通用多环固定散射弹丸与双发齐射（单方向受击汇总、多弹丸命中音效参数 `0x724` + 普→爆→杀顺序）；
  - 通用 CASC 驱动多次弹跳/折射/撞墙阻尼（`m_0D20DAFD`）、触地引信与空中可射击投射物安全延迟补偿胶囊（限制回溯并以当前弹体为爆心防炸脸）、持续灼烧区域、两阶段交接弹体（箭转双龙与反弹归属翻转、二次按键定身牵引、超时散射爆裂）、贴地法线与粘附跟随移动目标/屏障；
  - 通用特殊位移物理原语：3D 抓钩球摆抬升、持续向上加速（`StateAccelerate`）与空中悬停锁位、保留竖直速度的空中翻滚/跃击/二段跳/蹲蓄跃、地形跟高水平冲拳（防上台阶/斜坡中断）、相位无敌/自定身、900ms 轨迹回溯插值（闪回）。
  - *验收英雄*：狂鼠（榴弹弹跳 + 捕兽夹斜坡贴地 + 地雷）、艾什（雷管 + 短筒猎枪自击退 + 鲍勃开火）、猎空（闪回 + 脉冲炸弹粘附与范围罩）、半藏（侦察箭穿墙轮廓与附着 + 岚折射 + 双龙）、法老之鹰、士兵：76、麦克雷、路霸、源氏、死神、破坏球。
- **5C ✅ · 贴墙/多端联动部署物、ADS 瞄准与形态输入锁机制**
  - `STUStatescriptStateChaseVar` 展开动画与跨实体 `EntityVar` 双向同步（哨戒炮模型展开、传送面板双端选点预览与漩涡激活）；
  - 放置确认瞬间锁定瞄准朝向、接地锁位刹停、ADS 连续开镜进度同步、有限时长 1P 动画自动结束（防藏枪卡死）、炮台挂点炮口发射与三项移动输入限制读取（防架枪漂移、升空接 `E` 屏蔽窗口严格跟随能力状态节点）。
  - *验收英雄*：秩序之光、托比昂（炮台 + 熔火核心岩浆贴花射线抬升 + 热力过载）、小美（5 根独立冰柱 + 冰箱光环与零抽风）、末日铁拳（上勾接 `E` + 冲拳跟高 + 毁天灭地保底落点）、堡垒、黑百合。
- **5D · 伤害反馈 / 穿透光束 / 治疗 / 复活 / 复制 / 减益与全英雄挂点特效/语音 ✅**
  - 通用 `0012`/`0011` 结算伤害回流吸血/激励/被动护盾、受击唤醒（`224E`）与净化（`0C72`/`150F`）；
  - 通用敌伤友奶穿透光束/弹体、生化球触人减速与有限血池、护盾充能回弹、延迟落地衰减护盾、离视野超时脱落附着光环、目标/尸体灵魂锚点选择（复活 5m/7m 断开与防复用、实体复制 5.5x 充能与返身保护）、仅伤蓝盾 EMP 与低血量/全队透视；
  - 通用第三人称模型挂点特效、公开大招动作广播隔离（`H=1`/`H=0`）、全英雄 CASC 技能语音与 `last_variant` 防连播、`STUHero.m_gender` 与 `STUCriteria_Statescript`（含 D.Va 机甲 `191E`）条件过滤。
  - *验收英雄*：安娜、卢西奥、禅雅塔、天使、莫伊拉、黑影、回声。

---

### 阶段 6：全模式地图规则、原生死亡/名片/TAB/靶场、与零售 104319 大厅/社交/队列闭环
> **已随 `Aetheria-ona:integration/memcpy-104319` (`2d2b2b57`) 合入的核心底座**：攻防/推车/混合/控制四模式原版状态机与 HUD 栈、加时精确引信与子图轮换、运载车全套行进/回退/治疗/斜坡骑行、出生室/路径门/破坏物/静止载具/血包/刚体/行动档案与怪鼠季节预设。

- **6A · 全模式地图、死亡观战、名片通知与靶场收口 ✅**
  1. **28 张普通地图四模式全量核验 + 补齐地图遗留挂载**：核验 78 出生室、910 处门/光墙、40 占领区与简体中文攻守提示；接通 `STATE.md` / `ROADMAP.md` 挂着的多挂点路径门（如艾兴瓦尔德门残骸）、残余放置语音与靶场可破坏物件。
  2. **非核心 PvP 模式与季节模式闭环**：补齐死斗 FFA（`0x1E`、含单人侦察分支）、团队死斗 TDM（`0x1D`、含自杀 `-1` 与计时计分）、决斗淘汰（`0x1C`）与勇夺锦旗 CTF（`0x21`）的通用模式机与规则集；完成怪鼠复仇/无尽客户端验收（门损形态、终局结算、Boss 出场）。
  3. **原生死亡界面、个人复活倒计时与队友观战切换**（Build 402）：阵亡写入实体变量 `478=true`、`6034`（0.25s 量化剩余秒数）、`6036`（比例）驱动原版死亡 HUD；1.5 秒后切组件 `44` 观战已确认创建的存活队友（目标阵亡自动切换，复活立即归还）。
  4. **游戏内 `20308` 名片、本地化系统通知与 TAB 战绩表完整闭环**（Build 401–404）：实现 `20308`（`ClientInPlayerCard`）支持 TAB 名片与加入/离开/观战聊天提示；经 `ControllerFrame.presence` 单帧脉冲+清空实现换英雄通知（`0C90` `4513/4514/4515`）；确保无重复战绩表面板、关选人/换英雄/复活后重建按住（`77`）与切换（`78`）监听、等待 HUD 与地图实体 ACK 后再启用模式战绩表。
  5. **训练靶场完整闭环**（Build 377/385/386/407/408）：脚本驱动敌方英雄训练台生成/重生；为靶场机器人与训练伙伴创建**隐藏控制器**（Comp `26/29/75` 且**不带** `74` 防污染 TAB）+ `20308` 名片 + ACK 后绑 Comp `44`（英雄躯体带 Comp `123`）彻底修好击杀播报受害者空白与猎空名称；受击 5 秒头顶分段血条（`var 8807/8812` 每攻击者独立计时）；定向受击/坠崖尖叫 `074E`/边界死亡；大招结束后延迟 2 秒（125 tick）补满且持续期间禁止充能。

- **6B ✅ · 零售 104319 大厅、匹配、社交、排行榜与商店协议完整闭环（源自 `ZXYM12.11` 非 AI 全量提取）**
  1. **非自定义对局退出闭环**：训练靶场与队列对局 UDP 连入发 `MATCH_LOBBY/53000`、断开发 `53003`；处理 `52902`（单人退出与“整队退出”）与 `21801` 立即释放席位下发 `20304`，排位离场补发空名单 `53002`。
  2. **首登活动问候、挑战奖励自动发放与 OWL 皮肤补配**：实现 `Celebrations::greet`（`38901` + 活动补给箱/图标）、`claim_rewards`（`24901`/`24301`）与 `LootBoxEngine::add_missing_pairs`，按 `24302 -> 24301/24901 -> 38901` 原版登录顺序下发。
  3. **好友、在线/离线状态刷新、状态下拉与密语**：在 `orpheus-lobby` 实现 `SocialState`，补齐登录 `27100`（含离线好友状态记录）+ `20809` 好友名片 + 定期 `27113` 刷新，以及 `FRIENDS_OUT` `27000/27001/27002/27004/27011` 完整交互。
  4. **多人组队、小队聊天与寻找队伍（LFG）**：复用已有 `lobby_party.rs` 多人 `20700` 构建器，接通 `PARTY_OUT` `22102–22111`（邀请/25s 过期/踢人/转让队长/退队/入队/合队）、频道 4 小队聊天，以及 `GROUP_FINDER` `52200–52205 -> 52300–52302`。
  5. **原版职责队列（Role Queue）、优先通行证、多队匹配与竞技 VERSUS 载入画面**：在 `orpheus-lobby` 实现基于 `game_queues_174.json` 的职责队列状态机（`44100–44107`、`56200` 预计等待、`58501` 优先通行证消耗/退还、`52903` 确认进房）、多队分边与二分图职责分配，并向已支持 `versus` 参数的 `match_handoff::game_found` 填入竞技 `53001/53002` VERSUS 阵容。
  6. **竞技 500 强排行榜、游戏内商店查询与实时控制台**：实现 `LEADERBOARD_OUT/39100 -> 39000` 与实时 `LeaderboardPlaces`、实现 `STORE_QUERY/26500 -> 26400/26404` 本地化回放、支持在线资料/货币/活动实时推送，并把 [server.rs](../rust/src/server.rs) 里 `orpheus-inspector` 的 `HostConsoleAction` 存根替换为真实广播/踢人/局控执行。

---

### 阶段 7：全量门禁、纯 Rust 中继实机验收与正式合入 `rust`
1. **自动化全检（全部必须 0 警告 0 失败）**
   ```powershell
   cargo fmt --all -- --check
   cargo clippy --locked --workspace --all-targets -- -D warnings
   cargo test --locked --workspace
   cargo test --locked --test code_quality_gates
   ```
   以及带本地 `1.74` 客户端的资产推导与真实地图回归：
   ```powershell
   cargo test -p orpheus-assets --test live_104319 -- --ignored
   cargo test -p orpheus-physics practice_range_ground_probes_match_face_projected_reference -- --ignored
   ```
2. **真 `1.74` 客户端完整验收矩阵（纯 Rust `owwfd_relay.dll`）**
   - [ ] 启动器与大厅：OW2 共享 `Settings_v0.ini` 自动防 30 FPS（300 FPS 流畅）、生涯概况（自己+他人）、键位/准星设置持久化、好友/密语/组队/LFG、职责队列与 VERSUS、500 强排行榜、商店刷新、首登活动弹窗、`orpheus host` 局域网联机。
   - [ ] 训练靶场：32 英雄全核心机制抽检（莱因哈特、狂鼠、巴蒂、黑百合、源氏、艾什、小美、秩序之光、半藏、D.Va、铁拳、西格玛、猎空、托比昂、破坏球、莫伊拉、安娜、天使、黑影、回声等）、隐藏控制器击杀播报、血条/爆头音效/满大招、无 20.8 Hz 卡顿。
   - [ ] 自定义与匹配房间（双客户端 + 四模式 + 死斗/团死/夺旗 + 怪鼠）：准备期门禁/光墙、开局放行、攻守中文提示、占点/推车进度、死亡倒计时与观战队友、`20308` 聊天通知与 TAB 战绩表、立即退房/整队退房、晚进房同步、换英雄清部署物。
   - [ ] 核查 `wfd.log` 全程 `err=0` 且无 `gallery` Hook 报错，`orpheus_server.log` 无 `InitFault` / `UnsupportedState`。
3. **发布收尾**
   - 更新 [STATE.md](STATE.md) 与 [CHANGELOG.md](../CHANGELOG.md)。
   - 将主仓统一 Draft PR `#226`（`feat/memcpy-unified`）转为 Ready，等待 7/7 GitHub Actions 全绿后合入 `rust`（CI 自动发版）；随后即可**归档/删除 `origin/memcpy-fixes` 分支与 `ZXYM12.11.rar` 压缩包**。

---

## 三、 分支托管与 PR 推送节奏（方式 A · 主仓统一 Draft PR `#226`）

| 推送节点 | 对应阶段 | 必须满足的本地门槛 | 推送后的动作 |
| --- | --- | --- | --- |
| **Push #1** ✅ | 阶段 0 + 阶段 1 | `#225` 合入 `#222` 无冲突、中继 `error=87` & `router.rs` 警告清零、14 项门禁 + 全单测绿 | 已开 Draft PR `#226`，7/7 CI 绿并关闭 `#222` / `#225` |
| **Push #2** ✅ | 阶段 2 | 5 大通用协议机制落地过测 | 已推 `0eba6e41`，7/7 CI 绿 |
| **Push #2.5** ✅ | 合流 `integration/memcpy-104319` + 斜面修复 | 解清冲突、修完 6 处斜面与放置凸包问题、14 项门禁 + 全单测 + `0688.col` 回归绿 | 已推 `39473d9f`，同步更新总计划 |
| **Push #2.8** ✅ | 阶段 2.5 | `22206`/`22204`/`24501` 路由、`Settings_v0.ini` 300 FPS、注入器、`host`/`game-host`、`OP_DESTROY` 爆心契约、空皮肤、`62.5 Hz` 小房间同步全过测 | 已推并验证 7/7 CI 绿 |
| **Push #3** ✅ | 阶段 3 | 5 处 Wire 编码器、`STUStatescriptActionEffect` 16 条批处理、相机轨道接入、以及 5 项实机硬伤修通复测 | 已推并验证 7/7 CI 绿 |
| **Push #4** ✅ | 阶段 4（4A–4F） | `memcpy-fixes` 13 项 `honest gaps` + 25 份共享底层契约 + 9 项 `orpheus-assets` 推导 + `H=0` 绑定/校正全清零（14 项门禁、Clippy、全量单测与 CI 绿） | 已推并验证 7/7 CI 绿 |
| **Push #5（5A ✅ · 5B ✅ · 5C ✅ · 5D ✅）** | 阶段 5 | 按 `5A` → `5B` → `5C` → `5D` 每批收口一次，59 项英雄契约与 32 英雄实机机制清零（5D 补齐 `0012` 原伤/充能、`0C72`/`150F` 净化、`224E` 唤醒、`actor_piercing_beam_cast`、生化球减速/血池、光环 LOS 超时、复活 5m/7m+防复用、复制 5.5x+返身保护、`hidden_aura_instances` 敌我隔离、`actor_voice` 性别/防连播/`191E`，并收齐全部 15 份 Stage 5C–5D 契约） | **5A–5D 全部完成并验证 7/7 CI 绿** |
| **Push #6（6A ✅ · 6B ✅）** | 阶段 6 | 6A（全模式/死亡观战/`20308`/TAB/靶场 ✅）与 6B（退房/活动/好友/组队/LFG/职责队列/排行榜/商店/真实局控 ✅）全部收口 | 6A + 6B 均完成并验证 7/7 CI 绿 |
| **Push #7（终版）** | 阶段 7 | 纯 Rust 中继全量实机验收打勾，`STATE.md` & `CHANGELOG.md` 就绪 | Draft PR `#226` 切 Ready，7/7 CI 绿后合入 `rust` 自动发版 |

---

## 四、 终局清仓核对表（确认 `memcpy-fixes` 与 `ZXYM12.11.rar` 零剩余价值）

| 来源资产分类 | 最终处置 | 覆盖状态 |
| --- | --- | --- |
| `origin/memcpy-fixes@8a418ea4` 全部 412 份行为契约 | 301 已在 `#226` + 14 补 JSON + 13 (`4A–4D`) + 25 (`4E`) + 59 (`3` & `5A–5D`) | **100% 清零**（计划完成后分支可直接删除） |
| `ZXYM12.11` 全部客户端 Wire/渲染/组件/动画/校正/音效/32 英雄实机真相 | 全部去硬编码拆入阶段 `0` / `2` / `2.5` / `3` / `4F` / `5A–5D` / `6A` | **100% 吸收** |
| `ZXYM12.11` 全部非 AI 大厅/社交/组队/LFG/职责队列/排行/商店/启动器/300 FPS 发现 | 全部拆入阶段 `2.5` 与 `6B` | **100% 吸收** |
| `ZXYM12.11` 离线 Python/C# 提取脚本、`.bat` 启动脚本、Windows TCP 表多开、假静态生涯、仪表盘自研房间 | 已被纯 Rust `orpheus-assets` / `orpheus.exe` / 原生自定义房间 / 真实持久化生涯 / 23 NPC 纯 Rust 画廊中继**全面超越替代** | **无需移植** |
| `ZXYM12.11` VS-AI 三档难度电脑英雄战术大脑（选阵/技能 AI/墙角脱困）、虚拟 Bot 假好友 | **按指示先不移植 AI 决策**；其中通用的隐藏/入席机器人控制器、名片 `20308`、TAB 席位与击杀播报就绪协议已全部剥离吸收进阶段 `4C` / `6A` | **有意排除（零协议遗漏）** |
| `ZXYM12.11` 独立 Web 账号改档仪表盘（`ow174/dashboard`） | 仅属本地改档便利工具，非 1.74 协议必需；房主核心局控统一由阶段 `6B` 接通现有 `orpheus-inspector` | **可选不阻断清仓** |
