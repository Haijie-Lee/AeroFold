// AN-05 T2（CTR-N1）：壳侧事件桥（core EventBridge 的平台实现，见 src/bridge.rs）
pub mod bridge;
pub mod checkup;
pub mod commands;
// AN-05 T3：五件零平台耦合模块物理迁 aerofold-core，此处模块再出口保活
// `crate::<m>` 与 `aerofold_ui_lib::<m>` 既有路径（tests/examples 零改动锚）
pub use aerofold_core::identity;
// U-R-03 T1（plan §5-T1/C-2）：临时密钥轮换器（decide 纯函数+rotate 端点+暂停桥）；
// 命令三件注册见 generate_handler，后台循环在 setup 启动
pub mod keyring;
// AN-06 T2（CTR-A3）：Rust↔Kotlin 桥 = tauri 移动插件形态（register_android_plugin +
// run_mobile_plugin，探针定案 2026-10-12）；android-only，桌面零编译面
#[cfg(target_os = "android")]
pub mod mobile_bridge;
// AN-06 T3（CTR-A4）：FGS 管理器（双计数键控起停+通知节流+取消按钮登记）；android-only
#[cfg(target_os = "android")]
pub mod fgs;
pub use aerofold_core::presence;
// U-R-02 T2 探针接收器本体已迁 aerofold_checkup 统一应答器（PC-02 C4B 裁定一：
// 单 socket 同口分诊）；probe_counts 命令经 commands::probe_counts 委托，注册见
// generate_handler
pub use aerofold_core::rest;
// U-R-02 T1（plan §5-T1/C-2）：接收应答引擎壳层组装模块；answer 两命令注册见 generate_handler
pub mod recv_answer;
// U-C-03 T1（plan §5-T1）：发送引擎壳层组装模块；命令注册在 T2（plan §5-T2）
pub mod send_engine;
// RB-02 C3：发送会话 file_paths 持久化（跨重启续传数据源）；读面命令注册见 generate_handler
pub mod send_sessions;
// U-C-04 T1（C-1）：设置持久化（严格直连开关单一源）；命令注册见 generate_handler
pub mod settings;
// U-C-04 T2（C-4）：严格直连策略层（候选缓冲双结构 + T3 decide_connect 策略流）
pub use aerofold_core::strict_direct;
// PC-01 T4：测试专用 HTTP mock 单源（mock_http 三份收敛；无条件 pub——transport-quic
// testutil 判例，生产路径禁用）
pub use aerofold_core::testutil;
// U-P-00 C-2（plan §4，KI-018b 对策）：PQ 共享装配模块（aws-lc-rs + X25519MLKEM768 置顶）
pub use aerofold_core::tls_pq;

// ---- UR-04 T1：托盘闪烁（pair.request 在案 ∧ 窗口失焦）----
// 双 AtomicBool 单源：pending 由前端 PendingFlashBridge 投影（keyring_set_paused 同
// 判例），focused 由 on_window_event Focused 臂直写。跨语言态各取最近源，无轮询桥。
static TRAY_PENDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static WINDOW_FOCUSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// 闪烁决策（纯函数可单测）：待确认在案且窗口失焦才闪。
fn flash_on(pending: bool, focused: bool) -> bool {
    pending && !focused
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // T2 映射轨启用闸（fix-4）：portmap hermeticity 闸的生产放行点——启动首行显式
    // 置开 = 产品默认可用（禁默认关）；测试/harness 进程不置即零组播零拨网关
    std::env::set_var("AEROFOLD_PORTMAP", "1");
    // U-P-03 T1（plan §4）：MacosLauncher 引入面（LaunchAgent=macOS 自启项通道）
    #[cfg(desktop)]
    use tauri_plugin_autostart::MacosLauncher;
    // U-P-00 C-1（plan §4）：装配点必须最早且唯一——reqwest/tungstenite 均吃进程默认
    // provider，任何网络调用前不装齐 = ClientHello 形态退回无 PQ 组（KI-018b 切点复活）
    aerofold_core::tls_pq::install_pq_provider();
    let builder = tauri::Builder::default()
        // U-R-03 T0（C-1）：通知/对话框两插件接线（JS 面经 capabilities/default.json 五权限授权）
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init());
    // U-P-03 T1（plan §4）：开机自启插件（消费面=commands::toggle_autostart 经
    // ManagerExt；第二参 Option<Vec<&str>>=额外启动参数，None 即无——彩排 F4：
    // 2.6.0 起签名收 Option，vec![] 必 E0308）
    // AN-06 定案：autostart 全 crate desktop-only（依赖 crate 内部 cfg 门控，类型层
    // 消失——运行时替代不可行），注册面 cfg 裁剪
    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_autostart::init(
        MacosLauncher::LaunchAgent,
        None,
    ));
    // AN-06 T2（CTR-A3）：Rust↔Kotlin 桥插件注册（android-only；插件 setup 内
    // register_android_plugin("com.aerofold.app","AerofoldBridge") 取桥句柄入
    // manage，命令面经 mobile_bridge::copy_content_uri/open_dir 调 Kotlin @Command）
    #[cfg(target_os = "android")]
    let builder = builder.plugin(crate::mobile_bridge::init());
    builder
        // U-R-03 T0（C-1）：托盘常驻（FR-5.2 前置：关窗=隐藏驻留，托盘菜单显/隐/退出）。
        // setup 内建托盘（TrayIconBuilder feature="tray-icon"）；图标复用现有默认窗口
        // 图标（tauri.conf.json bundle.icon 的 icon.ico 编译期内嵌，R-2 不引新资源）。
        .setup(|app| {
            // AN-06 定案：托盘构建+闪烁线程整体迁 setup_tray_desktop（desktop-only——
            // tauri::tray/menu 在 android 目标无编译面，类型层消失），cfg 裁剪
            #[cfg(desktop)]
            {
                setup_tray_desktop(app)?;
            }
            // U-R-03 T1（C-2/F15）：密钥轮换后台循环启动（token 缺失 60s 退避自愈；
            // 暂停面经 keyring_set_paused 由前端桥接——FR-3.6b）
            crate::keyring::start(app.handle().clone());
            // PC-02 C6：体检取消链单点注册（前端 emit `checkup-cancel` → 在册 run
            // 令牌 cancel()）；挂后台链启动区与 keyring::start 同列，一次注册无重入
            crate::checkup::register_cancel_listener(app.handle().clone());
            // AN-06 T2（GC-A7）：picked 副本启动孤儿清扫（picked/ 中不被 send_sessions
            // 档案引用的条目删除=上一进程 abandoned 残件）；仅启动点调（运行中暂存
            // 副本不得被全扫波及）；G4 只记件数禁记路径
            crate::commands::picked_startup_sweep(app.handle());
            // T3 件②：镜像缓存生命周期治理后台清扫（启动即扫一次，契约矩阵壳接线行）：
            // sweep_ttl 摘 7 天外镜像数据（保 state.json）→ enforce_cap 按 4GiB 容量
            // LRU 整目录收紧。治理 = 尽力而为面：Err 仅 eprintln! 兜底（逐字消息），禁
            // 拖垮启动；root 经 default_cache_root 既有三分支派生（env 注入通道同源）
            {
                let cache_root = crate::send_engine::default_cache_root(app.handle());
                std::thread::spawn(move || {
                    let now = std::time::SystemTime::now();
                    if let Err(e) = aerofold_send::cache_gov::sweep_ttl(
                        &cache_root,
                        aerofold_send::cache_gov::MIRROR_TTL,
                        now,
                    ) {
                        eprintln!("mirror cache sweep failed: {e:?}");
                    }
                    if let Err(e) = aerofold_send::cache_gov::enforce_cap(
                        &cache_root,
                        aerofold_send::cache_gov::MIRROR_CAP_BYTES,
                        aerofold_send::cache_gov::MIRROR_TTL,
                        now,
                    ) {
                        eprintln!("mirror cache sweep failed: {e:?}");
                    }
                });
            }
            Ok(())
        })
        // 关窗=隐藏驻留（FR-5.2 常驻面）：prevent_close 拦截销毁 + hide——退出唯一
        // 通道 = 托盘菜单「退出」，窗口 X 不再终结进程（常驻接收密钥轮换随行）
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
            // UR-04 T1：失焦面直写 AtomicBool——闪烁条件（D1）的 focused 源，
            // 与 CloseRequested 臂并列（现有 &WindowEvent 模式绑定，*focused 解引用）
            if let tauri::WindowEvent::Focused(focused) = event {
                use std::sync::atomic::Ordering;
                WINDOW_FOCUSED.store(*focused, Ordering::Relaxed);
            }
        })
        // F-8：命令面必须经 generate_handler 注册（漏注册 = 前端 invoke 报 command not found）；
        // 四命令全列（C-3/T8 步骤 3b）+ U-C-03 T2 五命令（C-4：发送三薄壳+身份/基址两只读）
        // + U-C-03 T3 一命令（§9-2 裁定①：WS 鉴权腿闭合）+ U-C-04 T1 两命令（C-1 设置面）
        // + U-C-04 T2 一命令（C-4：connect.candidates 帧转发 pending 表）
        // + U-R-02 T1 两命令（C-2/C-4：接收应答起跑/取消）+ T2 一命令（C-3/C-4：探针计数）
        // + U-R-03 T1 三命令（C-2：手动轮换/复制明文/暂停桥）+ T3 一命令（C-4/F9：打开接收目录）
        // + U-R-03 T4 三命令（C-5/F5：生效接收目录/落档目录/落档 TTL 档）
        // + U-P-03 T1 一命令（开机自启翻转：OS 注册项+settings 镜像同步——漏注册
        // 零编译告警=全闸假绿，彩排 F2）
        // + 2026-09-28 hotfix 两命令（一段 pair/prepare 门控预检 + 二段 pair 发起——
        // apiFetch 壳内跨源死路，onSend 发起链整体迁 invoke）
        // + 2026-09-28 hotfix 五段一命令（GET relay-offer 兜底拉取——WS 双推间歇丢失
        // 时 onSend 主动轮询，SendBridge 闸的 relayOffer 供给补位）
        // + 2026-09-28 hotfix 十段六命令（WS 鉴权帧整帧 ws_auth_frame——apiFetch
        // challenge 壳内跨源挂致 TS WS 永不鉴权的弹窗链根因；白名单卡三件 + accept/
        // reject 两件——AllowlistCardLive 与 AwaitingConsentDialog 真路径 apiFetch 残留
        // 同批清场）
        // + 2026-09-28 hotfix 十一段一命令（诊断文件日志 diag_trace——弹窗链观测埋点
        // 落盘通道，G4/G3 红线：凭据不入参，防线在埋点调用侧）
        .invoke_handler(tauri::generate_handler![
            commands::register_device,
            commands::presence_start,
            commands::presence_status,
            commands::session_get,
            commands::pair_prepare,
            commands::pair,
            commands::fetch_relay_offer,
            commands::session_accept,
            commands::session_reject,
            commands::ws_auth_frame,
            commands::allowlist_list,
            commands::allowlist_add,
            commands::allowlist_delete,
            commands::send_start,
            commands::send_cancel,
            commands::send_status,
            commands::get_server_base,
            // AN-10 T2：服务器地址 override 写/删双态 + 设置页展示读面（漏注册=command not found）
            commands::set_server_base,
            commands::get_server_base_info,
            commands::get_device_token,
            commands::sign_ws_nonce,
            commands::get_settings,
            commands::set_settings,
            commands::get_recv_dir,
            commands::set_recv_dir,
            commands::set_key_ttl,
            commands::punch_peer_candidates,
            commands::answer_start,
            commands::answer_cancel,
            commands::probe_counts,
            commands::key_rotate_now,
            commands::key_copy_current,
            commands::keyring_set_paused,
            // 2026-09-28 hotfix 七段 B：接收端固定密钥槽位/生成接真（槽位卡假数据清场）
            commands::keys_list,
            commands::keys_create_fixed,
            commands::open_recv_dir,
            commands::toggle_autostart,
            // AN-06 定案（裁定 C）：TS 平台探测单源——漏注册=command not found
            commands::is_mobile,
            // 2026-09-28 hotfix 十一段：诊断文件日志（弹窗链观测，不改行为）
            commands::diag_trace,
            // UR-02：历史双屏接真（GET /api/v1/history invoke 面——漏注册=静默 404）
            commands::history_list,
            // UR-03：本机 device_id 只读快照（侧栏显示面，禁注册副作用）
            commands::device_id_get,
            // 批 0 T1：发送页文件大小 stat 回填（SendScreen dialog/drop 双站点清 0 B）
            commands::file_stats,
            // AN-06 T2（CTR-A2）：选件解析双臂（桌面 identity 直通/Android picked 副本
            // 拷贝——漏注册=command not found）
            commands::resolve_send_files,
            // T7② 真机发现修：JS→Kotlin 两面 app 命令代理（免 ACL；plugin: 路径被
            // authority.rs "Plugin not found" 拦——漏注册=command not found）
            commands::notif_permission_request,
            commands::fgs_cancel_listen,
            // AN-08 T6（C9）：分享双臂（share-intent 热通道注册 + 冷臂 pending 拉取
            // 代理——plugin: 直调实证死路，上行 T7② 注释同判例；漏注册=command not found）
            commands::share_intent_listen,
            commands::share_pending_take,
            // AN-11 T3：计量切换回流注册（回调桥注册+watchNetworkMetered 幂等挂起；
            // 漏注册=command not found）
            commands::network_metered_listen,
            // UR-04：托盘闪烁桥（pending 投影→lib.rs TRAY_PENDING，纯置位幂等）
            commands::pending_flash_set,
            // UR-05：会话完成上报（收端 session-done 钩子消费——漏注册=command not found）
            commands::session_complete,
            // UC-04 A 档 T2（C2/C1）：待续收枚举 + resume-state 上报（收件箱「继续」腿）
            commands::pending_recv_list,
            commands::resume_state,
            // 批 0 T4：待命页暂停接收卡接真（GET/PATCH /me——漏注册=command not found）
            commands::get_me,
            commands::me_set_receiving_paused,
            // RB-02 C3：发送会话 file_paths 持久化读面（跨重启续传——漏注册=command not found）
            commands::send_session_paths,
            commands::send_session_list,
            // PC-02 C6：体检命令面三件（run=会话/Layer A-only 双模式+profile 读+
            // 成本提示——漏注册=command not found）
            checkup::checkup_run,
            checkup::checkup_profile_valid,
            checkup::network_cost_hint
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

// AN-06 定案：托盘构建+闪烁线程整体自 setup 迁出（desktop-only——tauri::tray/menu 在
// android 目标无编译面）；彩排临时形态，正式处置归 AN-06
#[cfg(desktop)]
fn setup_tray_desktop(app: &mut tauri::App) -> tauri::Result<()> {
    use tauri::{
        menu::{Menu, MenuItem},
        tray::TrayIconBuilder,
        Manager,
    };
    let show = MenuItem::with_id(app, "show", "显示", true, None::<&str>)?;
    let hide = MenuItem::with_id(app, "hide", "隐藏", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &hide, &quit])?;
    TrayIconBuilder::with_id("aerofold-tray")
        .icon(
            app.default_window_icon()
                .expect("default icon embedded")
                .clone(),
        )
        .tooltip("AeroFold")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            // 显示：show+set_focus+unminimize 三连（最小化态回前台必须三步齐）
            "show" => {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.unminimize();
                    let _ = w.show();
                    let _ = w.set_focus();
                }
            }
            "hide" => {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.hide();
                }
            }
            // 退出走 app.exit（直接 std::process::exit 会跳过清理钩子）
            "quit" => app.exit(0),
            _ => {}
        })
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
        .build(app)?;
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
    let default_icon = tauri::image::Image::new_owned(d.rgba().to_vec(), d.width(), d.height());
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
    Ok(())
}

// T0（plan §5-T0 步骤 3，R-4）：最小测试钉住「src-tauri 独立 workspace 内 cargo test 可行」这一可行性本身
#[cfg(test)]
mod smoke {
    #[test]
    fn t0_cargo_test_runs() {
        assert_eq!(1 + 1, 2);
    }
}
