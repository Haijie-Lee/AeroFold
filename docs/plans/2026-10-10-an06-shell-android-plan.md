# AN-06 壳层 Android 适配 — 执行 plan（M/ML）

> 单元：AN-06（aerofold-android 程序）｜定级：M 主级 / ML 子档（缺席默认，可翻盘）
> 执行形态：T1/T5/T6/T7 inline；T2-T4 按预分配表（§6）
> 硬约束（brief 逐字）：桌面双端既有闸全绿零行为变；core 零平台符号；C24 前台服务+WakeLock 为裁定面（不可裁）
> 行尾：LF｜G4 纪律随行：票据与 payload 不入日志/指标/git

**验证口径（全 plan 通用）**：①grep 零命中闸按输出文本判别（禁退出码判闸）；②计数断言用精确形态防自嵌陷阱（注释字面/字符类漏字均踩过）；③行号供参考，执行定位按名 grep；④长命令落盘取数（AN-01 K1：管道截断）；⑤涉及 Android 构建的验证先 `df -h /f` 查余量（<10G 先清 debug/incremental）。

## 0. 头号发现（阶段 1）

1. **12 编译错=仅两插件面**（AN-01 §7 实测）：autostart（ManagerExt/autolaunch×3/MacosLauncher/init）+tray（menu/tray×3+tray_by_id×2）——notification/dialog 插件面 aarch64 编译已过，**适配面比字面小**。且两者在 Android 目标是**类型层消失**（vendored `cfg(not(any(android,ios)))`），运行时替代不可行，只配 cfg 裁剪。
2. **撒谎面（挑战者捕获，必修）**：现移动 toggle_autostart stub 假成功写 settings 镜像（UI 显示已开、OS 零效果）——违反诚实形态，须改为不写镜像+UI 隐藏。
3. **content:// 翻译层=B 形一次性缓存副本**（四维对照定案）：命令边界一次拷贝进 app 私有 picked/ 目录→喂既有 fs 管线（零管线侵入）；恰合既有 cache_gov 架构；`send_sessions` 跨重启续传数据源（file_paths 持久化）仅 B 形下合法（A/C 的 URI 跨进程死即失效）。C 形（分段读）最不该选：押第三方 ContentProvider 可 seek 性、失败模式不可枚举。
4. **FGS 会话键控**（反直觉洞察吸收）：前台服务起停键控**传输会话**（首个活动传输→起、清零→停），不键控窗口事件——「关窗驻留」在 Android 的语义承接=退后台+FGS 保传输；started service+START_STICKY+PARTIAL_WAKE_LOCK 叠加项；**无形态扛 force-stop**，可靠性兜底=会话层续传（已有）。

## 1. 方案裁定记录（阶段 1 停止点，缺席默认可翻盘）

- **否决**（记录留档）：挑战者「v1 砍 FGS+POST_NOTIFICATIONS 延 v1.5」案——撞 C24/用户裁定 2 逐字「否掉『前台+续传 MVP』」，重审既定裁定不受理。
- **采纳**：①12 错 cfg(target_os) 裁剪（含 stub 诚实化）②B 形翻译层 ③FGS 会话键控（started+STICKY+WAKELock）④keyring 移动明裁（Doze 冻结=暂停轮换非损坏，不引 BOOT 广播——与 autostart 隐藏同族）⑤checkup 按需化⑥open_recv_dir=系统文件管理器 intent（content 语义无「目录」，是转换非删除）。
- 被约束反推排除（留档）：桌面 fs 管线改泛型流、tray/autostart 跨平台 no-op 包装、全局换插件、lib.rs 模块重排、Go 服务端让步。

## 2. 前提与基线

- 桌面闸基线（AN-05 终态实测）：根 `cargo test --workspace` = **279 passed / 0 failed / 22 targets**；壳三闸 = fmt 双包 CLEAN + clippy -D warnings exit 0 + `cargo test` = **147 passed / 0 failed**。本单元全程不减。
- Android 编译闸基线：`cargo build --target aarch64-linux-android --lib`（cwd=client/src-tauri）现 **12 错**（AN-01 §7 表）；T1 后 = 0 错。
- gen/android 已入仓（AN-02 D-b）；cfg(desktop) 临时门控四点位（9b9056e）为彩排形态，本单元转正。
- AN-01 坑位随行：K2（AVD 落 C:→ANDROID_AVD_HOME=F:）；K4（gradle 大文件须代理化）；K1（命令落盘取数）。

## 3. GC（全局约束）

- **GC-A1 桌面零回归**：桌面闸 279/147 不减；桌面行为字节不变（一切分叉停在 `cfg(target_os)` 编译边界之后/命令边界之外）；tests/examples 零 diff。
- **GC-A2 core 零平台符号**：`grep -rn "tauri::\|AppHandle\|use tauri" client/src-tauri/core/src/ | wc -l` 恒 0；翻译层/FGS/通知全落壳（core 的 start_send/answer_start 签名不因本单元改动）。
- **GC-A3 C24 裁定面**：前台服务+WakeLock+持久通知（带进度与取消）+POST_NOTIFICATIONS 运行时权限=绑定需求，禁裁禁延。
- **GC-A4 FR-11.2**：「路径=文件系统路径」假设禁入架构——一切 URI 消费止步于命令边界翻译层；翻译产物=fs 路径后管线零改。
- **GC-A5 诚实形态**：移动侧无对应物的功能=隐藏/显式 no-op；**禁假成功写状态镜像**（撒谎面修复是 T1 验收项）。
- **GC-A6 G4 照旧**：票据/payload 不入日志/指标/git；翻译层日志只记短号与件数。
- **GC-A7 FR-11.3**：续传权威=受控缓存副本——picked/ 会话副本与镜像缓存同「杀进程不丢」承诺面；SAF 权限回收不构成丢续传理由。

## 4. 契约矩阵（CTR-A）

| # | 契约 | 内容 | 消费 |
|---|---|---|---|
| CTR-A1 | cfg 边界形态 | autostart/tray 两域=`#[cfg(desktop)]`（转正 9b9056e 形态）；toggle_autostart 移动变体**定案**=命令注册面保留、移动臂返回显式 `CmdError::internal("not supported on Android")` + TS 面隐藏开关（不留无命令面=前端 invoke 不炸；不写假镜像）；禁止同名假成功实现 | T1 |
| CTR-A2 | 翻译层接口 | 壳新命令 `resolve_send_files(uris: Vec<String>) -> Vec<PickedFile{uri, display_name, size, cached_path}>`（Android 侧 Kotlin `copyContentUri` 经移动桥；桌面侧 identity 直通=原 fs 路径原样返回，**桌面零新逻辑**）；picked 目录=`{app_cache_dir}/picked/{sanitized-name}`（**独立于 cache_gov 治理面**，会话终态清理，防 LRU 中途抽源）；file_stats/start_send 消费 cached_path | T2 |
| CTR-A3 | 移动桥面 | Kotlin 单一桥类（gen/android 内，git 跟踪）：`copyContentUri`+FGS 起停+通知更新/取消+WakeLock 三组 API；Rust 侧 cfg(android) 调用面走 tauri 移动插件形态（具体 API 以脚手架实测为准，T3 步 0 探针钉死）；进度/取消=事件桥双向（复用 EventBridge 纪律：通知更新失败吞） | T2/T3 |
| CTR-A4 | FGS 生命周期 | started service+START_STICKY+传输期 PARTIAL_WAKE_LOCK；起停=传输会话键控（start_send 在册后起/运行表清零后停）；持久通知=进度（字节/百分比）+取消按钮（→既有 cancel_send）；杀进程恢复=send_sessions 落盘续传（既有），FGS 重启后空壳等下一会话 | T3 |
| CTR-A5 | 权限面 | AndroidManifest：POST_NOTIFICATIONS+FOREGROUND_SERVICE(+FOREGROUND_SERVICE_DATA_SYNC)+WAKE_LOCK（T3 步 0 按 targetSdk 实测定名）；运行时=首传前请求 POST_NOTIFICATIONS（拒绝→降级无通知前台服务+设置页可重试，不阻断传输）；capabilities 桌面/移动双变体（T4 定形） | T3/T4 |
| CTR-A6 | 文件面 | dialog 选件（SendScreen/ReceiverSettingsScreen）走 CTR-A2；open_recv_dir 移动变体=ACTION_VIEW/DocumentsUI intent（系统文件管理器）；FR-11.4 落盘媒体库注册（下载可见面，T4 实测定范围） | T2/T4 |
| CTR-A7 | 移动行为明裁 | keyring rotation_loop：Doze 冻结=暂停轮换非损坏（注释成文），不引 BOOT 广播；checkup 按需（常驻探测面移动侧不启动——现有入口为手动触发即满足）；autostart UI 移动隐藏 | T5 |

## 5. 任务块

### T1 cfg 裁剪收编+撒谎面修复（inline；性质=修bug+重构；难度=集成）

步骤：①lib.rs 四点位（:46/:60/:72/:212）与 commands.rs autostart 段的 cfg(desktop) 临时门控**转正**（注释改「AN-06 定案」语义，撤彩排措辞）；②commands.rs toggle_autostart 移动变体按 CTR-A1 定案（推荐：移动侧命令注册面保留但返回显式 Err("not supported on Android")+TS 面隐藏——**不写假镜像**）；③tray 闪烁线程（lib.rs:151/160 tray_by_id）随 tray 域门控；④keyring::start/checkup register_cancel_listener 的移动面核对（T5 的注释成文并入本批或 T5，不重复）。
Interfaces：Consumes=CTR-A1；Produces=12 错清零的 aarch64 编译面。
验证期望：
- `cargo build --target aarch64-linux-android --lib`（cwd=client/src-tauri）→ **0 error**（对照 §2 基线 12 错）
- 桌面三闸全绿（=147 不减）+根 279 不减
- `grep -n "cfg(desktop)" client/src-tauri/src/lib.rs client/src-tauri/src/commands.rs` → 命中清单逐处核「AN-06 定案」注释在场（清单全文入证据，禁只报计数）
- 撒谎面闸：移动变体代码路径 `grep -n "autostart" client/src-tauri/src/commands.rs` 移动臂内**零 settings 写入**（目视+报告截取）

### T2 content:// 翻译层 B 形（预分配见 §6；性质=新增；难度=判断）

步骤：①Kotlin 桥 `copyContentUri(uri, dest)`（CTR-A3）+picked 目录策略（CTR-A2）；②壳命令 `resolve_send_files`（桌面 identity 直通臂+Android 拷贝臂）；③SendScreen 选件链改：dialog open→resolve_send_files→display_name/size 显示→file_stats/start_send 喫 cached_path（**file_stats 的 size 权威=copy 后 fs 实测**，桌面口径不变）；④send_sessions file_paths= cached_path（FR-11.3 续传权威）；⑤ReceiverSettingsScreen 的 recv_dir 选择：Android 侧=固定 app 私有目录+文件管理器 intent（目录选择器在 content 语义下无意义，CTR-A6）。
Interfaces：Consumes=CTR-A2/A3/A6/A7；Produces=AN-02 F1 锁死链解锁。
验证期望：
- 桌面三闸全绿（=147 不减）；桌面 resolve_send_files 直通臂单测（uri→同路径回传）
- `grep -rn "content://" client/src-tauri/src/ client/src-tauri/core/src/` → 仅桥/命令边界文件命中（core=0，GC-A2 复验）
- 真机最小链（T7 并入）：SAF 选件→文件名正常显示→size 非 0 B→发送按钮可点

### T3 前台服务+通知面（预分配见 §6；性质=新增；难度=判断）

步骤：①步 0 探针钉死移动桥 API 形（tauri 移动插件 vs 直接 JNI——以 gen/android 脚手架实测为准，产出一行定案）；②Kotlin FGS（started+STICKY+PARTIAL_WAKE_LOCK，CTR-A4/A5）；③持久通知（进度+取消→cancel_send）+通知通道建；④POST_NOTIFICATIONS 运行时请求流（拒绝降级路径）；⑤会话键控起停接线（start_send 在册/运行表清零——**keyed on 会话非窗口**，CTR-A4）；⑥Manifest 权限与 service 声明。
Interfaces：Consumes=CTR-A3/A4/A5；Produces=C24 裁定面落地。
验证期望：
- 桌面三闸全绿；aarch64 0 错
- 真机：传输中退后台/锁屏→传输继续+通知在；通知取消→会话停；拒绝通知权限→传输仍可跑
- 权限面 grep：Manifest 含 POST_NOTIFICATIONS/FOREGROUND_SERVICE/WAKE_LOCK

### T4 capabilities+dialog SAF+文件管理器+媒体库（inline；性质=配置+新增；难度=集成）

步骤：①capabilities 桌面/移动双变体定形（现 default.json=desktop-schema 六权限；移动面按插件实际权限名重写，T3 步 0 探针同批）；②dialog 两调用面（SendScreen/ReceiverSettingsScreen）确认走 CTR-A2 链；③open_recv_dir 移动变体=系统文件管理器 intent；④FR-11.4 媒体库注册范围实测定案（下载可见面）。
Interfaces：Consumes=CTR-A5/A6；Produces=权限面闭合。
验证期望：桌面三闸全绿；capabilities 双变体语法过 tauri 构建（aarch64 0 错）；真机文件管理器可开接收面

### T5 移动行为明裁落地（inline；性质=配置；难度=机械）

步骤：CTR-A7 三件成文落地（keyring 注释/checkup 按需确认/autostart UI 隐藏接 T1）。
验证期望：桌面三闸全绿；注释成文 grep 可证

### T6 runbook 增补（inline；性质=文档；难度=判断）

步骤：docs/runbooks/ 增 Android 构建部署排障节（或并入既有册）：GRADLE_USER_HOME/ANDROID_AVD_HOME 指 F:、gradle.properties 代理 7897、NDK 钉 27.1（R2）、am start 显式组件、aarch64 编译闸命令；AN-01 K1-K5 坑位收编。
验证期望：runbook 命令逐条可复制；`grep -c "ANDROID_AVD_HOME"` ≥1

### T7 全局验证+证据+result（inline；挂 verification-before-completion）

步骤：①全量新鲜复跑（桌面 279/147+三闸+core 零平台闸+aarch64 0 错）；②真机最小链（选件→显示→发送触网→FGS 通知→取消——AN-02 F1 锁死链闭环证据）；③证据 `.campaign/evidence/android/an06-shell-android.md`（G 计分板+方案裁定记录〔含否决案〕+真机截图/日志锚）；④result 五行+第六行；⑤收口 commit。
Interfaces：Consumes=GC-A1..A7；Produces=证据+result。

## 6. 执行编排预分配表

| 任务 | 性质 | 难度 | 形态 | 执行者 | 审查者 | 组合 |
|---|---|---|---|---|---|---|
| T1 | 修bug+重构 | 集成 | inline | 主线程 | code-reviewer（T1-T2 合并一席） | 骨架=重构-验证 |
| T2 | 新增 | 判断 | inline（JNI 桥+管线边界判断密集） | 主线程 | 同上 | 骨架=TDD直改 |
| T3 | 新增 | 判断 | inline（FGS 生命周期+权限流判断密集） | 主线程 | code-reviewer | 骨架=TDD直改 |
| T4 | 配置+新增 | 集成 | inline | 主线程 | exec-reviewer（T4-T6 合并一席） | 骨架=TDD轻验证 |
| T5 | 配置 | 机械 | inline | 主线程 | 同上 | 骨架=TDD轻验证 |
| T6 | 文档 | 判断 | inline | 主线程 | 同上 | 骨架=TDD轻验证 |
| T7 | 验证 | 判断 | inline | 主线程 | exec-reviewer | `superpowers:verification-before-completion` |

- 执行序 T1→…→T7 串行；每任务验证过即 commit；红闸修者=主线程。
- 真机操作面（adb 部署/SAF 物理 tap）：T7 统一执行；SAF 须物理 tap（AN-02 F13）——真机在手边时做，不在则证据记「待真机档」并把 T7 真机腿降为编译级证据+明确不声称（诚实面）。

## 7. 平台分派表（桌面/移动行为对照，验证核对基准）

| 面 | 桌面（零变化） | Android |
|---|---|---|
| autostart | 现行为 | 命令显式 Err+UI 隐藏（禁假镜像） |
| tray/闪烁 | 现行为 | 无（cfg 裁剪） |
| 选件 | dialog→fs 路径 | dialog→content://→翻译层→picked/ 副本路径 |
| send_sessions | fs 路径 | picked/ 副本路径（续传权威） |
| 关窗 | hide 驻留+tray | 退后台+FGS 保传输（会话键控） |
| 后台传输 | 进程自然存活 | FGS+STICKY+WAKELock+持久通知 |
| open_recv_dir | explorer | 系统文件管理器 intent |
| keyring 轮换 | 现行为 | 同（Doze 冻结=暂停，成文） |

## 8. 风险登记

| # | 触发条件 | 爆炸半径 | 可逆性 | 处置 |
|---|---|---|---|---|
| R-A1 | 移动桥 API 探针与预期不符（无稳定 JNI 通道） | T3 阻塞 | 可回 | T3 步 0 先探针后实现；退路=tauri 移动插件 crate 形态 |
| R-A2 | picked/ 副本与 cache_gov 纠缠（误入 LRU 治理） | 中途抽源断传 | 可回 | CTR-A2 独立目录+会话终态清理；T2 验证含治理面 grep |
| R-A3 | POST_NOTIFICATIONS 拒绝路径没走通 | 传输被阻断 | 可回 | CTR-A5 降级路径（不阻断）；真机验拒绝臂 |
| R-A4 | FGS 被厂商（MIUI）激进查杀 | 后台传输中断 | 可回 | 会话续传兜底（已有）；KI 登记观察（KI-047 同族） |
| R-A5 | capabilities 双变体与插件权限名不匹配 | 构建/运行时权限静默失败 | 可回 | T3 步 0 探针同批定名；aarch64+真机双验 |
| R-A6 | gen/android 手改被 tauri android init 重生成抹掉 | Kotlin 桥丢失 | git 可回 | gen/android 已入仓（D-b）；T6 runbook 注记「重生成后核对桥文件」 |
| R-A7 | 撒谎面同类残余（他处假成功 stub） | UI/OS 状态漂移 | 可回 | GC-A5 全局 grep 核查入 T7 |
