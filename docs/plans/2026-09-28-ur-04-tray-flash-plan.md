# UR-04 托盘闪烁+版本提升+双实例冒烟 plan（ML 级）

> 程序：ui-real-core Unit UR-04（收文件体验闭环收尾环）。用户点名需求（2026-09-28 引导测试）：「收到需要处理的弹窗时若窗口失焦，托盘闪烁提示，点击跳转」。
> 执行者须知：本 plan 自包含；托盘 API 形状已对 tauri-2.12.0 源码核实（§2 锚点表）。

## §1 目标

pair.request（待确认投递请求）在案且主窗口失焦时，托盘图标以红点/默认图标交替闪烁；左键单击托盘 → 窗口 show+unminimize+set_focus 三连回前台，闪烁停止。版本 0.1.0→0.2.0（用户回归包区分度——同名 0.1.0 已安装过，避免「重装了没变化」误判）。双实例冒烟协议落 §4 T4（编排者打包后执行，非 coder 面）。

## §2 现状锚点（tauri 2.12.0 实源核对）

| 事实 | 位置 |
|---|---|
| 托盘构建 | `client/src-tauri/src/lib.rs:45-77` setup 内 `TrayIconBuilder::with_id("aerofold-tray")`；`show_menu_on_left_click(true)` 现态；`.build(app)?` 返回值丢弃 |
| 托盘菜单 | 显示/隐藏/退出 三项；「显示」臂已有 show+set_focus+unminimize 三连（`lib.rs:63-67`） |
| 窗口事件 | `lib.rs:84-90` `on_window_event` 现仅 CloseRequested 臂 |
| KeyringPauseBridge（新桥镜像判例） | `client/src/App.tsx:358-371`（store 订阅→invoke 置位 AtomicBool，catch 防冒泡，`[incomingRequest, state]` deps） |
| invoke 包装判例 | `client/src/lib/api/invoke.ts`（`invoke<T>(cmd, args)`；多词参数 camelCase——`active` 单词无转换问题） |
| 静态单源判例 | `client/src-tauri/src/keyring.rs` `set_paused`（AtomicBool 纯置位幂等） |
| tauri 2.12 API（registry 实源） | `TrayIcon::set_icon(Option<Image>)`（tray/mod.rs:499）；`TrayIconEvent::Click{button,button_state,..}`（tray/mod.rs:71-82）+ `MouseButton::Left`/`MouseButtonState::Up`；`Image::new_owned(Vec<u8>,u32,u32)`（image/mod.rs:193）；builder `.on_tray_icon_event(|tray,event|...)`（tray/mod.rs:337） |
| 生成托盘句柄 | `AppHandle::tray_by_id(&self, id)`——**固有方法**（shared_app_impl 宏展开，非 Manager trait），返回 owned `TrayIcon<R>`（set_icon 取 &self，无需 Clone；TrayIcon: Send+Sync）；备选形态 = 捕获 `.build(app)?` 返回值 move 进线程 |
| 图标资源约束 | tauri features `["tray-icon","devtools"]`（Cargo.toml:20，无 image-* 解码 feature）——**备选图标必须程序化生成 RGBA，禁引 PNG 资源** |
| 调色板 | `client/src/tokens/design-tokens.css:15` `--c-red: #da291c`（Danger/urgent——闪烁色取它：RGBA(218,41,28,255)） |
| 版本三源 | `client/package.json:4`、`client/src-tauri/tauri.conf.json:4`、`client/src-tauri/Cargo.toml:6` 全 0.1.0（Cargo.lock 的 aerofold-ui 条目随 build 自更新，须同 commit） |
| 闸 | 同 UR-02/03（cargo fmt -p aerofold-ui / clippy -D warnings / cargo test / npm run build） |

## §3 设计决策

- **D1 闪烁条件 = 待确认 ∧ 失焦**：`TRAY_PENDING && !WINDOW_FOCUSED`。pending 源 = TS 投影（pair.request 在案），focused 源 = Rust `WindowEvent::Focused` 直写 AtomicBool——跨语言态各取最近源，无轮询桥。
- **D2 图标程序化生成**：32×32 RGBA 实心圆（半径 14、圆心 (15.5,15.5) 像素网格中心、#DA291C、圆外 alpha=0），`Image::new_owned` 一次生成常驻；默认图标经 `default_window_icon()` 取引用后 **`new_owned` 重构 'static 拷贝**（`.clone()` 保留 Cow::Borrowed 借用，进线程必 E0373——setup 现有 `.clone()` 写法不逃逸 setup 才合法，不可照抄）。零新资源文件。
- **D3 左键语义改造**：`show_menu_on_left_click(false)` + `on_tray_icon_event` 左键 Up → 三连回前台（与菜单「显示」臂逐字同三连）；菜单移至右键（Windows 托盘惯例）。用户「点击跳转」由此满足。
- **D4 闪烁线程**：setup 内 `std::thread::spawn` 600ms 周期循环，读两 AtomicBool 决策；`was_flashing` 局部落磨边——从闪到不闪时恢复默认图标一次，防停在红点态。TrayIcon 经 `app.tray_by_id` 每轮取（clone-able handle；若 API 不便则 `build(app)?` 返回值 move 进闭包——以编译为准，两形态语义等价）。
- **D5 版本三源同批**：package.json / tauri.conf.json / Cargo.toml 全 0.2.0 + Cargo.lock（aerofold-ui 条目）——漏一源=产物版本串不一致。
- **D6 冒烟协议编排者执行**：T4 是协议文档与证据模板，coder 不执行（涉及安装包与真服务器，归打包后编排者手工面）。

## §4 任务分解

### T1 Rust：托盘闪烁（client/src-tauri/src/lib.rs + commands.rs + lib.rs 注册）

1. `lib.rs` 顶部（use 区之后）加模块级静态与纯决策函数：
```rust
// ---- UR-04 T1：托盘闪烁（pair.request 在案 ∧ 窗口失焦）----
// 双 AtomicBool 单源：pending 由前端 PendingFlashBridge 投影（keyring_set_paused 同
// 判例），focused 由 on_window_event Focused 臂直写。跨语言态各取最近源，无轮询桥。
static TRAY_PENDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static WINDOW_FOCUSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// 闪烁决策（纯函数可单测）：待确认在案且窗口失焦才闪。
fn flash_on(pending: bool, focused: bool) -> bool {
    pending && !focused
}
```
2. `.setup(|app| {...})` 内、`TrayIconBuilder...build(app)?;` 之后追加（代码全部全限定路径，**无需新增任何 use**——setup 内既有 `use tauri::{..., Manager}` 覆盖 get_webview_window/tray_by_id 需求；线程闭包在词法域内继承）：
```rust
            // UR-04 T1（用户点名 2026-09-28）：失焦 + 待确认请求 → 托盘红点/默认图标
            // 交替闪烁；左键单击回前台（三连同菜单「显示」臂）并经 Focused 臂自然停闪。
            // 备选图标程序化生成（D2：无 image-* 解码 feature，禁 PNG 资源）——32×32
            // 实心圆 #DA291C（design-tokens --c-red，Danger/urgent 语义）。
            let alt_rgba: Vec<u8> = (0..32)
                .flat_map(|y| (0..32).map(move |x| (x, y)))
                .flat_map(|(x, y)| {
                    let dx = x as f64 - 15.5;
                    let dy = y as f64 - 15.5;
                    let inside = dx * dx + dy * dy <= 14.0 * 14.0;
                    if inside {
                        [218u8, 41, 28, 255]
                    } else {
                        [0, 0, 0, 0]
                    }
                })
                .collect();
            let alt_icon = tauri::image::Image::new_owned(alt_rgba, 32, 32);
            // default_window_icon 返回 Option<&Image>（借用 app）——Cow::Borrowed 克隆
            // 仍带借用生命周期，move 进线程 = E0373；必须 new_owned 重构 'static 拷贝
            let d = app.default_window_icon().expect("default icon embedded");
            let default_icon =
                tauri::image::Image::new_owned(d.rgba().to_vec(), d.width(), d.height());
            {
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    let mut phase = false;
                    let mut was_flashing = false;
                    loop {
                        std::thread::sleep(std::time::Duration::from_millis(600));
                        use std::sync::atomic::Ordering;
                        let flashing = flash_on(
                            TRAY_PENDING.load(Ordering::Relaxed),
                            WINDOW_FOCUSED.load(Ordering::Relaxed),
                        );
                        if flashing {
                            phase = !phase;
                            if let Some(tray) = handle.tray_by_id("aerofold-tray") {
                                let _ = tray.set_icon(if phase {
                                    Some(alt_icon.clone())
                                } else {
                                    Some(default_icon.clone())
                                });
                            }
                        } else if was_flashing {
                            // 磨边：从闪到不闪恢复默认图标一次，防停在红点态
                            if let Some(tray) = handle.tray_by_id("aerofold-tray") {
                                let _ = tray.set_icon(Some(default_icon.clone()));
                            }
                            phase = false;
                        }
                        was_flashing = flashing;
                    }
                });
            }
```
3. builder 链两处改造（托盘构建实域 lib.rs:43-85；`show_menu_on_left_click(true)` 实在 :61——行号为约数，一律以文字锚 grep 定位）：
   - `show_menu_on_left_click(true)` → `show_menu_on_left_click(false)`（菜单移右键，D3）。
   - 链上追加（`.menu(&menu)` 之后、`.build(app)?` 之前）：
```rust
                .on_tray_icon_event(|tray, event| {
                    // D3：左键单击回前台三连（与菜单「显示」臂逐字同三连）；右键
                    // 经 show_menu_on_left_click(false) 后仍弹菜单（Windows 托盘惯例）
                    if let tauri::tray::TrayIconEvent::Click {
                        button: tauri::tray::MouseButton::Left,
                        button_state: tauri::tray::MouseButtonState::Up,
                        ..
                    } = event
                    {
                        if let Some(w) = tray.app_handle().get_webview_window("main") {
                            let _ = w.unminimize();
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                })
```
   （`tray.app_handle()` 取 `&AppHandle`——若实签名要求 `tray.app_handle().clone()` 或经 `Manager` trait，按编译器提示微调，语义不变。）
4. `on_window_event` 现有 `CloseRequested` 臂并列追加：
```rust
            if let tauri::WindowEvent::Focused(focused) = event {
                use std::sync::atomic::Ordering;
                WINDOW_FOCUSED.store(*focused, Ordering::Relaxed);
            }
```
   （注意 `event` 形参原为 `&WindowEvent` 模式——现有臂 `if let tauri::WindowEvent::CloseRequested { api, .. } = event` 的绑定形态照抄：`focused` 是否需 `*` 解引用以编译为准。）
5. `commands.rs` 追加命令（keyring_set_paused 旁）：
```rust
/// pending_flash_set 壳（UR-04 T1 闪烁桥）：App.tsx 在 incomingRequest 在案时
/// invoke true；AtomicBool 静态单源在 lib.rs（keyring paused 同判例，纯置位幂等）。
#[tauri::command]
pub fn pending_flash_set(active: bool) {
    use std::sync::atomic::Ordering;
    crate::TRAY_PENDING.store(active, Ordering::Relaxed);
}
```
6. `lib.rs` generate_handler 追加（末项补尾逗号续行，UR-03 判例）：`commands::pending_flash_set,`。
7. `commands.rs` tests 模块追加：
```rust
#[test]
fn flash_on_truth_table_and_pending_projection() {
    // 真值表：pending ∧ ¬focused 才闪（D1 逐字）
    assert!(!crate::flash_on(false, false));
    assert!(!crate::flash_on(false, true));
    assert!(!crate::flash_on(true, true));
    assert!(crate::flash_on(true, false));
    // 投影面：置位/复位幂等（纯置位，keyring paused 同判例）
    // pending_flash_set 定义于本文件（commands 模块）——super:: 路径（tests 有 use
    // super::*，裸调亦可）；TRAY_PENDING/flash_on 在 lib.rs 根才走 crate:: 路径
    super::pending_flash_set(true);
    use std::sync::atomic::Ordering;
    assert!(crate::TRAY_PENDING.load(Ordering::Relaxed));
    super::pending_flash_set(false);
    assert!(!crate::TRAY_PENDING.load(Ordering::Relaxed));
}
```

### T2 TS：invoke 包装 + PendingFlashBridge

1. `client/src/lib/api/invoke.ts` 追加：
```typescript
/** 托盘闪烁投影（UR-04 T1）：pair.request 在案时置位；失焦判定在 Rust 侧。 */
export function pendingFlashSet(active: boolean): Promise<void> {
  return invoke<void>("pending_flash_set", { active });
}
```
2. `client/src/App.tsx`：KeyringPauseBridge 函数之后追加同构桥：
```tsx
/* PendingFlashBridge（UR-04 T1 用户点名）：pair.request 在案投影到壳内 AtomicBool；
   失焦判定在 Rust（WindowEvent::Focused），桥只供 pending 源——KeyringPauseBridge
   同判例。弹窗本体=AwaitingConsentDialog，系统通知=NotificationBridge，此桥专职闪烁。 */
function PendingFlashBridge(): null {
  const incomingRequest = useSessionStore((s) => s.incomingRequest);
  useEffect(() => {
    if (!isTauri()) return;
    void pendingFlashSet(incomingRequest !== null).catch(() => {
      /* 壳内命令恒成功（纯置位）；catch 仅防未注册态 reject 冒泡 */
    });
  }, [incomingRequest]);
  return null;
}
```
   import 区补 `pendingFlashSet`（自 `./lib/api/invoke`）；App() 组件内 `<KeyringPauseBridge />` 旁挂 `<PendingFlashBridge />`。

### T3 版本 0.1.0 → 0.2.0（三源+lock）

- `client/package.json:4` `"version": "0.1.0"` → `"0.2.0"`。
- `client/src-tauri/tauri.conf.json:4` `"version": "0.1.0"` → `"0.2.0"`。
- `client/src-tauri/Cargo.toml:6` `version = "0.1.0"` → `"0.2.0"`。
- `client/src-tauri/Cargo.lock`：跑一次 `cargo check`（在 client/src-tauri 下）后 aerofold-ui 条目 version 自动更新——**必须同 commit**。

### T4 双实例冒烟协议（编排者执行，coder 不跑）

> 前置：UR-04 merge 后打包 NSIS（runbook bundle-ops.md），编排者本机执行。身份隔离靠既有 env：`AEROFOLD_IDENTITY_DIR`（commands.rs:185）+ `AEROFOLD_RECV_DIR`。

1. 静默安装 0.2.0 包（runbook §安装命令）。
2. 实例 A：正常启动，完成引导连接（全新身份注册）。
3. 实例 B：`AEROFOLD_IDENTITY_DIR=%TEMP%\af-b-id AEROFOLD_RECV_DIR=%TEMP%\af-b-recv` 启动第二实例（无 single-instance 插件，双进程合法），引导连接（第二设备身份）。
4. B 生成临时密钥 → A 发送页配对投递小文件 → B 弹窗接受 → 校验 B 落盘 SHA=A 侧 SHA。
5. 闪烁链验证：B 失焦（点桌面）后 A 再发第二笔 → B 托盘红点/默认交替闪；左键单击托盘 → B 窗口回前台、闪烁停；**右键托盘 → 菜单弹出且三臂齐全**（退出唯一通道=菜单「退出」，CloseRequested 被拦——右键失效=进程无法退出，必验）。
6. 双实例历史闭环：A 发送历史页见 2 行（sender 角色）；B 接收历史页见 2 行（receiver 角色）；数据与实际会话一致。
7. 证据落 `.campaign/evidence/ui-real-core/r04-recv-experience.md`（编排者）。

## §5 验收矩阵（coder 自验）

| # | 断言 | 方法 |
|---|---|---|
| A1 | Rust 三闸绿 | `cd client/src-tauri` 后 `cargo fmt --check -p aerofold-ui && cargo clippy --all-targets -- -D warnings && cargo test`（五代理剥离+CARGO_TARGET_DIR 纪律；磁盘不足先清 .gotmp——aerofold-ui 在 src-tauri 独立 workspace，仓库根跑必报 package 不匹配） |
| A2 | TS 闸绿 | `cd client && npm run build` |
| A3 | 注册机检（仓库根 cwd） | `grep -n pending_flash_set client/src-tauri/src/lib.rs` 命中 generate_handler |
| A4 | 版本三源机检（仓库根 cwd） | `grep -n "0.2.0" client/package.json client/src-tauri/tauri.conf.json` + `grep -n '^version' client/src-tauri/Cargo.toml` 全 0.2.0；`grep -A1 'name = "aerofold-ui"' client/src-tauri/Cargo.lock` version 0.2.0 |
| A5 | 新测试绿 | `cargo test --lib flash_on` 1 passed |
| A6 | 冒烟 | T4 协议——编排者打包后执行，非 coder 门 |

## §6 风险与对策

- **R1 tray_by_id 每轮查找开销/句柄形态** → 600ms 周期下微不足道；若 API 形态不符（tray_by_id 不在 Manager trait 或返回类型差异），改捕获 `build(app)?` 返回值 move 进线程（D4 预授权，语义等价）。
- **R2 event 绑定/解引用形态**（`&WindowEvent` 模式下 `focused: &bool`）→ 照编译器提示微调，语义不变（plan 已注）。
- **R3 闪烁线程无退出通道** → 进程退出即线程亡（守护循环惯例）；无资源泄漏面（alt/default 均 'static owned Image）。
- **R4 版本漏源** → A4 三源+lock 机检。
- **R5 左键菜单行为变化**（原左键弹菜单用户习惯）→ D3 已裁定（Windows 惯例+用户点名点击跳转语义优先）。

## §7 不做什么（边界）

- 不做托盘图标数字角标/未读计数（后续批）。
- 不做 transferring 态闪烁（用户语义=「需要处理的弹窗」，pending 专属；传输中提醒由系统通知承担）。
- 不做 Windows 之外的托盘行为特调（macOS dmg 面本次不打包不验）。
- 不动 Onboarding/SendScreen/ReceiveScreen（桥挂 App 层）。
- 不做 single-instance 插件引入（双实例冒烟依赖双进程合法）。

## §8 执行纪律

- worktree 串行；coder 不 push、不 merge；G4/G6 显式路径 git add 完整清单：
  `client/src-tauri/src/lib.rs`、`client/src-tauri/src/commands.rs`、`client/src-tauri/Cargo.toml`、`client/src-tauri/Cargo.lock`、`client/src-tauri/tauri.conf.json`、`client/package.json`、`client/src/lib/api/invoke.ts`、`client/src/App.tsx`、`docs/TODO.md`（托盘闪烁行闭账：状态 open→closed 附日期）、本 plan 文件。.campaign/.caliber 不进 git。
- G3：无凭据面（图标 RGBA/静态布尔，零敏感）。
- 提交信息 `feat(UR-04): …`；CI 面 = client-smoke。
- 磁盘告警：F 盘余量 ~1.2G——cargo 闸前先清 `client/src-tauri/.gotmp`（终轮闸证据以清理后重跑为准）。

## §9 回滚

单 commit 落 main 后 `git revert <sha>`（版本三源随 revert 回 0.1.0；无迁移/无服务端联动）。
