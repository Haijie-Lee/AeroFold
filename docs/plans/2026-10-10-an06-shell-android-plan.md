# AN-06 壳层 Android 适配 — 执行 plan（M/ML）

> 单元：AN-06（aerofold-android 程序）｜定级：M 主级 / ML 子档（缺席默认，可翻盘）
> **修订版 1**（2026-10-10）：双席汇总裁定（architect FIX-FIRST 14 条 F1-F14 + litmus 12 条 A/B/C/D，交叉收敛）——4 处机制选型裁定+契约行级补丁，方案主干不动。原冻结 3936abc。
> 执行形态：全 inline（T2/T3 判断密集）；审查：code-reviewer/exec-reviewer 按 §6，缺席退 general-purpose
> 硬约束（brief 逐字）：桌面双端既有闸全绿零行为变；core 零平台符号；C24 前台服务+WakeLock 为裁定面（不可裁）
> 行尾：LF｜G4 纪律随行：票据与 payload 不入日志/指标/git

**验证口径（全 plan 通用）**：①grep 零命中闸按输出文本判别（禁退出码判闸）；②计数断言用精确形态防自嵌陷阱；③行号供参考，执行定位按名 grep；④长命令落盘取数（AN-01 K1）；⑤构建/验证命令一律标注 cwd，**grep 类闸统一从仓库根跑**（D1 修：相对路径+错 cwd=永真假绿）；⑥**Android 编译闸 env 三件套**（F8 修，缺一即红）：`ANDROID_NDK_HOME`（钉 27.1.12297006）+ NDK clang bin 入 PATH + `CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=aarch64-linux-android21-clang.cmd`；⑦桌面三闸显式形（cwd=client/src-tauri）：`cargo fmt --check -p aerofold-ui -p aerofold-core` && `cargo clippy --all-targets -- -D warnings` && `cargo test`。

## 0. 头号发现（阶段 1；F1 修订：历史时态）

1. **12 编译错=历史态，现树已 0 错**（architect 实测两轮物证 .gotmp/an06-review-build*.log）：AN-01 计 12 错（历史口径，计数构成 11 项有明细——A3 注）；**AN-02 门控（9b9056e）已在树**（lib.rs:46/60/72/:212+commands.rs autostart 双变体），aarch64 构建现 EXIT=0。T1 真实交付=**门控转正（彩排措辞→定案）+撒谎面修复**，编译闸语义=「保持 0 错」。两插件面（autostart/tray）在 Android 目标是类型层消失（依赖 crate 内部 `cfg(not(any(android,ios)))` 门控，crates.io 依赖非 vendor——B2 修），运行时替代不可行，只配 cfg 裁剪。
2. **撒谎面（挑战者捕获，必修）**：现移动 toggle_autostart stub 假成功写 settings 镜像（commands.rs:204-210 实证）——违反诚实形态，须改为显式 Err+UI 隐藏（GC-A5）。
3. **content:// 翻译层=B 形一次性缓存副本**（四维对照定案）：命令边界一次拷贝进 picked/ 目录→喂既有 fs 管线（零管线侵入）；`send_sessions` 跨重启续传数据源仅 B 形下合法。C 形（分段读）最不该选：押第三方 ContentProvider 可 seek 性、失败模式不可枚举。
4. **FGS 会话键控=收发双侧**（F4 修+反直觉洞察吸收）：前台服务起停键控**传输会话**（收/发任一活动→起、双清零→停），不键控窗口事件——「关窗驻留」在 Android 的语义承接=退后台+FGS 保**接收常驻**（桌面关窗驻留主语义即常驻接收，lib.rs:109-110）+活动传输；started service+START_STICKY+PARTIAL_WAKE_LOCK 叠加项；**无形态扛 force-stop**，可靠性兜底=会话层续传。

## 1. 方案裁定记录（阶段 1 停止点+修订裁定，缺席默认可翻盘）

**T1-T2 审查汇总裁定（2026-10-12，code-reviewer 席归队后编排者裁定）**：
- MEDIUM-2 副本丢失臂口径：**维持双臂同报 SourceLost**（缺源是双平台真实错误；桌面旧链路引擎侧本就报 SourceLost 错误码，早报不改错误面），但消费面钉**可恢复**——自动腿 SourceLost 与他败同走 60s 抑制窗（撤死端集，桌面源恢复自动回归）；手动入口「标不可续传」= 出 resumeableIds（reload 回归）。§7 分派表「副本丢失→重选臂」行按此读（Android=重选为主诉，桌面=同码早报）。
- MEDIUM-1 采落盘后重读 referenced 修（delete 决策以持久化后档案为准）；LOW-1 采 picked_root_from_identity_dir 单源修。两条修随 T3 批落地。

- **否决**（留档）：挑战者「v1 砍 FGS+POST_NOTIFICATIONS 延 v1.5」案——撞 C24/用户裁定 2 逐字，重审既定裁定不受理。
- **采纳**：①cfg 裁剪（含 stub 诚实化）②B 形翻译层 ③FGS 会话键控（收发双侧）④keyring 移动明裁（Doze 冻结=暂停轮换非损坏，不引 BOOT 广播）⑤checkup 按需⑥open_recv_dir=系统文件管理器 intent。
- **修订版 1 四裁定**（双席机制洞回填）：A. FGS 停侧可观测量=**core 纯函数 `active_send_count()/active_answer_count()`**（读运行表长度，纯读零 tauri 不违 GC-A2；否壳侧重算——会与 mark_done/cancel 边路漂移，单源真值=core 运行表）；B. **接收侧纳入 FGS 键控**（answers()/answer_start 同挂）；C. TS 平台探测单源=**壳命令 `is_mobile() -> bool`**（app 自有命令免 ACL，commands.rs:170 判例；T1②/T2⑤/T4③ 统一消费）；D. picked/ 目录基=**app_data_dir**（非 cacheDir——F7：cacheDir 可被 OS 驱逐/用户清缓存抹掉，续传权威不能放易失基）。
- 被约束反推排除（留档）：桌面 fs 管线改泛型流、tray/autostart no-op 包装、全局换插件、lib.rs 模块重排、Go 服务端让步。

**T4④ MediaStore 注册范围定案（2026-10-12，执行面裁定——CTR-A6 委托项收口；真机复核项归 T7）**：
- 平台事实：MediaStore/媒体扫描只索引**共享存储卷**；app_data_dir（/data/data 私有存储）不产媒体条目——AN-02 learnings 条 7 反证链（push 文件「须媒体扫描才在选择器可见」⇒ 私有目录文件不进系统选择器）。
- C3 已定案 received/=`{app_data_dir}/received/`（私有）⇒ **收到文件天然不在系统媒体库**。FR-11.4「经下载/文件管理器可见的落盘需完成媒体库注册」的 v1 承接=**不把收到文件做「下载默认可见」承诺**；可见面=应用内接收历史 + open_recv_dir（FileProvider 临时授权 intent，免存储权限）。
- **何时不入**：v1 全部自动接收文件（received/ 落盘）不入媒体库。**何时入**：仅当后续引入「导出到下载/相册」显式用户动作（AN-07 后续面，本单元零代码）——届时走 `MediaStore.insert`+`RELATIVE_PATH`（Android 10+ 分区存储写共享卷免存储权限）；该面真机行为未测=待真机档。
- 权限面连锁定案：Manifest **零存储权限**（不申请 READ_MEDIA_*/READ_EXTERNAL_STORAGE/WRITE_EXTERNAL_STORAGE；写侧只写私有目录同免）——CTR-A6「SAF 选件=免 READ_EXTERNAL/READ_MEDIA_*」行覆盖读写两侧。
- capabilities 连锁定案（T4①同批）：桌面变体 default.json 钉 `platforms:["macOS","windows","linux"]` 权限面零变化（GC-A1）；移动变体 mobile.json=`platforms:["android"]` 三权限（core:event:default/dialog:allow-open/notification:default——T2 探针定名，android-schema.json 实文核对在场）；自有命令免 ACL；core:window 三权限不入移动面（TS 零调用面，托盘聚焦三连在 Rust 桌面侧）。

## 2. 前提与基线

- 桌面闸基线（AN-05 终态实测，本单元全程不减）：根 `cargo test --workspace`（cwd=仓根）= **279 passed / 0 failed / 22 targets**；壳三闸（验证口径⑦）= **147 passed / 0 failed**。
- Android 编译闸基线（F1 修）：`cargo build --target aarch64-linux-android --lib`（cwd=client/src-tauri+验证口径⑥ env）**现 0 错**（AN-02 门控在树；architect 双轮实测）；T1 后保持 0 错且门控转正。历史 12 错=AN-01 门控前状态（仅作沿革注记）。
- gen/android 已入仓（AN-02 D-b，git ls-files 实证）；cfg(desktop) 门控四点位=彩排临时态，本单元转正。
- AN-01 坑位随行：K1（命令落盘取数）/K2（ANDROID_AVD_HOME=F:）/K4（gradle 代理化）；K3/K5 全文见 `.campaign/evidence/android/an01-toolchain-spike.md` §8（B3 修：T6 收编按此路径抄，禁凭记忆）。

## 3. GC（全局约束）

- **GC-A1 桌面零回归**（F13 修口径）：桌面不变=**用户可见行为+测试计数**（279/147 不减）+tests/examples 零 diff；统一链的桌面 identity 直通 invoke 属合法直通（不构成行为变）；一切平台分叉停在 cfg 编译边界之后/命令边界之外。
- **GC-A2 core 零平台符号**：`cd /f/workspaces/AeroFold && grep -rn "tauri::\|AppHandle\|use tauri" client/src-tauri/core/src/ | wc -l` 恒 0（**从仓根跑**——D1 修防永真假绿）；翻译层/FGS/通知全落壳；core 纯函数 active_*_count 增量属合法（纯读零平台符号）。
- **GC-A3 C24 裁定面**：前台服务+WakeLock+持久通知（带进度与取消）+POST_NOTIFICATIONS 运行时权限=绑定需求，禁裁禁延。
- **GC-A4 FR-11.2**：「路径=文件系统路径」假设禁入架构——一切 URI 消费止步于命令边界翻译层；翻译产物=fs 路径后管线零改。
- **GC-A5 诚实形态**：移动侧无对应物的功能=隐藏/显式 Err；**禁假成功写状态镜像**（撒谎面修复是 T1 验收项）。
- **GC-A6 G4 照旧**。
- **GC-A7 FR-11.3 续传权威**（F7 修）：picked/ 会话副本落 **app_data_dir/picked/**（与 mirror-cache 同 base 异子目录，仍独立于 cache_gov 治理面）；真终态（completed/显式 cancel）后清理、abandoned/崩溃**保留**（续传权威）；启动孤儿清扫（picked/ 中不被 send_sessions 引用的条目）；**副本丢失臂**=续传读档发现源文件缺失→该会话标不可续传+UI 提示重选（禁静默吞）。

## 4. 契约矩阵（CTR-A）

| # | 契约 | 内容 | 消费 |
|---|---|---|---|
| CTR-A1 | cfg 边界形态 | autostart/tray 两域=`#[cfg(desktop)]`（转正+「AN-06 定案」字面注释——D3 修：注释含**字面串**「AN-06 定案」，验证按字面核）；toggle_autostart 移动变体**定案**=命令注册面保留、移动臂返回 `Err(CmdError::internal("not supported on Android"))`（A1 修：类型形钉死，禁 `Err(&str)`）+ TS 面经 is_mobile() 隐藏开关；禁止同名假成功实现 | T1 |
| CTR-A2 | 翻译层接口 | 壳新命令 `resolve_send_files(uris: Vec<String>) -> Vec<PickedFile{uri, display_name, size, cached_path}>`（Android 侧 Kotlin `copyContentUri`；桌面侧 identity 直通=原路径原样返回）；picked 路径=`{app_data_dir}/picked/{uri-hash8}-{sanitized-display-name}`（F6 修：hash 前缀防同名覆写；**扁平无会话子目录**——C1 定案，hash 前缀已足唯一）；副本生命周期照 GC-A7；file_stats/start_send 消费 cached_path（size 权威=copy 后 fs 实测） | T2 |
| CTR-A3 | 移动桥面 | Kotlin 单一桥类（gen/android 内，git 跟踪）：`copyContentUri`+FGS 起停+通知更新/取消+WakeLock；Rust 侧 cfg(android) 调用面走 tauri 移动插件形态（**探针定案 2026-10-12**：Rust `PluginApi::register_android_plugin("com.aerofold.app","AerofoldBridge")` 取 `PluginHandle`，`run_mobile_plugin<T>(cmd,payload)` 阻塞调 Kotlin `@TauriPlugin class AerofoldBridge(activity): Plugin(activity)` 的 `@Command`（Invoke resolve/reject 回包）；类装载反射形 `com/aerofold/app/AerofoldBridge`+(Activity) 构造，**否 JNI 直连**）；进度/取消=事件桥双向（复用 EventBridge 吞失败纪律） | T2/T3 |
| CTR-A4 | FGS 生命周期（F3/F4/F11 修） | started service+START_STICKY+活动期 PARTIAL_WAKE_LOCK；**起停=收发双侧会话键控**：起=任一 send/answer 会话在册后，停=**双计数归零**（`active_send_count()==0 && active_answer_count()==0`——core 纯函数单源，壳 FGS 管理器在 bridge 事件钩子/命令返回点查询）；持久通知=进度（字节/百分比）+取消按钮→**壳命令 send_cancel/answer_cancel**（含清档+计数语义，禁直调 core cancel_send——F11）；杀进程恢复=send_sessions 落盘续传（既有），FGS 重启后空壳等下一会话 | T3 |
| CTR-A5 | 权限面+平台探测 | AndroidManifest：POST_NOTIFICATIONS+FOREGROUND_SERVICE(+DATA_SYNC 按 targetSdk 定名)+WAKE_LOCK；运行时=首传前请求 POST_NOTIFICATIONS（拒绝→降级无通知 FGS+设置页重试，**不阻断传输**）；capabilities 桌面/移动双变体（T4 定形）；**TS 平台探测单源=壳命令 `is_mobile() -> bool`**（裁定 C）——T1②/T2⑤/T4③ 统一消费，禁各自发明 | T1/T3/T4 |
| CTR-A6 | 文件面（F10 修补行） | dialog 选件走 CTR-A2；open_recv_dir 移动变体=ACTION_VIEW/DocumentsUI intent（壳侧平台分派——open_recv_dir_core 现仅 cfg(windows) 臂，移动臂落壳）；**移动 recv_root 固定=`{app_data_dir}/received/`**（C3 定案：非 cacheDir 非 documents）；SAF 选件=免 READ_EXTERNAL/READ_MEDIA_*（读侧授权模型）；下载可见面=MediaStore 注册（范围 T4④ 实测定案 2026-10-12：v1 不注册——私有目录不产媒体条目，触发=导出面立项，详见 §1 T4④） | T2/T4 |
| CTR-A7 | 移动行为明裁 | keyring rotation_loop：Doze 冻结=暂停轮换非损坏（**注释字面「Doze 冻结=暂停轮换（AN-06 CTR-A7）」**——C4 修：canonical 串定死），不引 BOOT 广播；checkup 按需（现有手动入口即满足）；autostart UI 移动隐藏（消费 is_mobile()） | T5 |

## 5. 任务块

### T1 cfg 裁剪收编+撒谎面修复（inline；性质=修bug+重构；难度=集成）

步骤：①lib.rs 四点位+commands.rs autostart 段门控**转正**（注释含字面串「AN-06 定案」，撤彩排措辞）；②toggle_autostart 移动臂改 `Err(CmdError::internal("not supported on Android"))`（撤假成功写镜像）+TS SettingsScreen 开关经 is_mobile() 隐藏；③**新增壳命令 `is_mobile() -> bool`**（`#[cfg(target_os = "android")] true`，注册进 invoke_handler）+TS api 面一行；④tray 闪烁线程**核对已随 9b9056e 门控**（F9 修：tray_by_id 现 lib.rs:303/:312 且已在 cfg(desktop) setup_tray_desktop 内——本步零新增工作，仅注释转正）。
Interfaces：Consumes=CTR-A1/A5；Produces=门控定案+撒谎面修复。
验证期望：
- aarch64 编译闸（验证口径⑥ env）→ **0 error 保持**（对照 §2 现基线 0 错；历史 12 错仅沿革）
- 桌面三闸全绿（=147 不减）+根 279 不减
- `cd /f/workspaces/AeroFold && grep -n "AN-06 定案" client/src-tauri/src/lib.rs client/src-tauri/src/commands.rs` → 命中清单逐处核对（清单全文入证据，禁只报计数）
- 撒谎面闸：toggle_autostart 移动臂内**零 settings 写入**（`grep -n "autostart" client/src-tauri/src/commands.rs` 移动臂全文入证据）+ `grep -rn "is_mobile" client/src/ client/src-tauri/src/ | wc -l` ≥2（壳命令+TS 消费在场）

### T2 content:// 翻译层 B 形（inline；性质=新增；难度=判断）

步骤：**①步 0 探针**（F2 修）：gen/android 脚手架实测定 Rust↔Kotlin 调用通道形（tauri 移动插件 vs JNI 直连），一行定案回写 CTR-A3；②Kotlin 桥 `copyContentUri(uri, dest)`+picked 目录（CTR-A2/GC-A7 形：`{app_data_dir}/picked/{uri-hash8}-{name}`）；③壳命令 `resolve_send_files`（桌面 identity 直通臂+Android 拷贝臂）+单测（直通臂 uri→同路径）；④SendScreen 选件链改：dialog open→resolve_send_files→display_name/size 显示→file_stats/start_send 喫 cached_path；⑤send_sessions file_paths=cached_path（FR-11.3）；副本生命周期接线（真终态清理/abandoned 保留/启动孤儿清扫——GC-A7，钩子位=壳命令面与 FGS 停侧同查询点）；⑥ReceiverSettingsScreen：Android 固定 `received/` 目录+文件管理器 intent（CTR-A6）；**副本丢失臂**：续传读档缺源→不可续传标+UI 提示。
Interfaces：Consumes=CTR-A2/A3/A6/GC-A7；Produces=AN-02 F1 锁死链解锁。
验证期望：
- 桌面三闸全绿；直通臂单测过
- `cd /f/workspaces/AeroFold && grep -rn "content://" client/src-tauri/src/ client/src-tauri/core/src/` → core=0，壳侧仅桥/命令边界文件命中（白名单清单入证据）
- 治理面不相交断言（R-A2/F12 修）：picked 根（app_data_dir/picked）与 cache_gov 治理根（app_data_dir/mirror-cache）**不同目录**——`grep -n "picked\|mirror-cache" client/src-tauri/src/commands.rs` 相关构造行入证据
- 真机最小链（T7 并入）：SAF 选件→文件名正常显示→size 非 0 B→发送按钮可点

### T3 前台服务+通知面（inline；性质=新增；难度=判断）

步骤：①core 增纯函数 `active_send_count()/active_answer_count()`（裁定 A：读运行表长度，纯读零平台符号——send_engine/recv_answer 的运行表访问器）+单测；②Kotlin FGS（started+STICKY+PARTIAL_WAKE_LOCK）；③持久通知（进度+取消→壳命令 send_cancel/answer_cancel）+通知通道；④POST_NOTIFICATIONS 运行时请求流（拒绝降级路径）；⑤**收发双侧会话键控起停**（CTR-A4：bridge 事件钩子/命令返回点查双计数→起停 FGS）；⑥Manifest 权限与 service 声明。
Interfaces：Consumes=CTR-A3/A4/A5+core 访问器；Produces=C24 裁定面落地。
验证期望：
- 桌面三闸全绿（含新增计数单测）；aarch64 0 错；core 零平台符号闸（仓根跑）=0
- `grep -n "active_send_count\|active_answer_count" client/src-tauri/core/src/*.rs` → 定义+单测在场
- 真机：传输中退后台/锁屏→**收发两腿**传输继续+通知在；通知取消→会话停（清档生效）；拒绝通知权限→传输仍可跑（F3 降级显式含锁屏/退后台断言——litmus Phase 2 修）
- 权限面 grep：Manifest 含 POST_NOTIFICATIONS/FOREGROUND_SERVICE/WAKE_LOCK

### T4 capabilities+dialog SAF+文件管理器+媒体库（inline；性质=配置+新增；难度=集成）

步骤：①capabilities 桌面/移动双变体（T2 探针同批定权限名）；②dialog 两调用面确认走 CTR-A2 链；③open_recv_dir 移动 intent 臂（壳侧）；④FR-11.4 MediaStore 注册范围实测定案。
验证期望：桌面三闸全绿；aarch64 0 错；真机文件管理器可开接收面；capabilities 双变体构建过

### T5 移动行为明裁落地（inline；性质=配置；难度=机械）

步骤：CTR-A7 三件成文（keyring 注释含 canonical 字面串「Doze 冻结=暂停轮换（AN-06 CTR-A7）」/checkup 按需确认/autostart UI 隐藏已 T1 做——本步仅核）。
验证期望：`cd /f/workspaces/AeroFold && grep -c "Doze 冻结=暂停轮换（AN-06 CTR-A7）" client/src-tauri/core/src/keyring.rs` ≥1（C4 修：canonical 串自证闭环）+桌面三闸

### T6 runbook 增补（inline；性质=文档；难度=判断）

步骤：**新建 `docs/runbooks/android-build-deploy.md`**（D2 修：靶文件定死）：Android 编译闸 env 三件套（验证口径⑥同源）+GRADLE_USER_HOME/ANDROID_AVD_HOME 指 F:+gradle 代理 7897+NDK 钉 27.1（R2）+am start 显式组件+K1-K5 收编（**逐条抄自 `.campaign/evidence/android/an01-toolchain-spike.md` §8**——B3 修禁凭记忆）；**边界注一行**：出包链固件归 AN-09 收录（F14 修），本册仅 AN-06 编译/部署面。
验证期望：`grep -c "ANDROID_AVD_HOME" docs/runbooks/android-build-deploy.md` ≥1（D2 修：靶文件明示）+`grep -c "K1" docs/runbooks/android-build-deploy.md` ≥1

### T7 全局验证+证据+result（inline；挂 verification-before-completion）

步骤：①全量新鲜复跑（桌面 279/147+三闸+core 零平台闸仓根跑+aarch64 0 错+env 三件套）；②真机最小链**收发两腿**（选件→显示→发送触网+FGS 通知→取消；接收腿=answer 会话退后台存活）；**M-2 增补**：后台期间 autoResume 触发新会话的 FGS 起令（API 31+ 后台起 FGS 异常面→失败回退+30s 闸后重试是否生效）；③证据 `.campaign/evidence/android/an06-shell-android.md`（G 计分板+方案裁定记录〔含否决案+修订四裁定〕+真机锚）；④result 五行+第六行；⑤收口 commit。
真机缺席降级（显式）：全真机腿（含锁屏/退后台断言）统一降编译级证据+「待真机档」明示不声称。

## 6. 执行编排预分配表

| 任务 | 性质 | 难度 | 形态 | 执行者 | 审查者 | 骨架 |
|---|---|---|---|---|---|---|
| T1 | 修bug+重构 | 集成 | inline | 主线程 | code-reviewer（T1-T2 合并） | 重构-验证 |
| T2 | 新增 | 判断 | inline | 主线程 | 同上 | TDD直改 |
| T3 | 新增 | 判断 | inline | 主线程 | code-reviewer | TDD直改 |
| T4 | 配置+新增 | 集成 | inline | 主线程 | exec-reviewer（T4-T6 合并） | TDD轻验证 |
| T5 | 配置 | 机械 | inline | 主线程 | 同上 | TDD轻验证 |
| T6 | 文档 | 判断 | inline | 主线程 | 同上 | TDD轻验证 |
| T7 | 验证 | 判断 | inline | 主线程 | exec-reviewer | verification-before-completion |

- 专业 reviewer 缺席→退 general-purpose（litmus Phase 2 修）；执行序 T1→…→T7 串行；每任务验证过即 commit；红闸修者=主线程。

## 7. 平台分派表（验证核对基准）

| 面 | 桌面（零变化） | Android |
|---|---|---|
| autostart | 现行为 | 显式 Err+UI 隐藏（禁假镜像） |
| tray/闪烁 | 现行为 | 无（cfg 裁剪，已门控仅转正） |
| 选件 | dialog→fs 路径 | dialog→content://→翻译层→picked/ 副本 |
| send_sessions | fs 路径 | picked/ 副本（续传权威；副本丢失→重选臂） |
| 关窗 | hide 驻留+tray | 退后台+FGS 保**接收常驻+活动传输** |
| 后台传输 | 进程自然存活 | FGS+STICKY+WAKELock+持久通知（收发双侧键控） |
| open_recv_dir | explorer | 系统文件管理器 intent（received/ 固定目录） |
| keyring 轮换 | 现行为 | 同（Doze 冻结=暂停，成文） |
| 平台探测 | is_mobile()=false | is_mobile()=true（TS 单源消费） |
| 存储权限 | n/a | SAF 读侧免权限；下载可见=MediaStore 注册 |

## 8. 风险登记

| # | 触发条件 | 爆炸半径 | 可逆性 | 处置 |
|---|---|---|---|---|
| R-A1 | 移动桥 API 探针与预期不符 | T2 步 0 阻塞（F2 修：探针已上移） | 可回 | 退路=tauri 移动插件 crate 形态 |
| R-A2 | picked/ 误入 cache_gov 治理/同名覆写 | 中途抽源/张冠李戴 | 可回 | app_data_dir 基+hash 前缀（GC-A7/CTR-A2）；T2 治理面不相交断言 |
| R-A3 | POST_NOTIFICATIONS 拒绝路径没走通 | 传输被阻断 | 可回 | 降级路径+真机拒绝臂 |
| R-A4 | MIUI 激进查杀 FGS | 后台传输中断 | 可回 | 会话续传兜底；KI 观察（KI-047 同族） |
| R-A5 | capabilities 双变体与权限名不匹配 | 权限静默失败 | 可回 | T2 探针同批定名；aarch64+真机双验 |
| R-A6 | gen/android 重生成抹 Kotlin 桥 | 桥丢失 | git 可回 | runbook 注记核对；gen/android 入仓 |
| R-A7 | 撒谎面同类残余 | UI/OS 状态漂移 | 可回 | GC-A5 全局核查入 T7 |
| R-A8 | 双计数与运行表漂移（FGS 误停/不停） | 传输中断/耗电 | 可回 | 裁定 A 单源=core 纯函数读表；T3 单测含取消/重复启动边路 |
