pub mod commands;
pub mod identity;
// U-R-03 T1（plan §5-T1/C-2）：临时密钥轮换器（decide 纯函数+rotate 端点+暂停桥）；
// 命令三件注册见 generate_handler，后台循环在 setup 启动
pub mod keyring;
pub mod presence;
// U-R-02 T2（plan §5-T2/C-3）：探针接收器（punch 帧回显+计数，1:1 禁放大）；
// probe_counts 命令注册见 generate_handler
pub mod probe_responder;
pub mod rest;
// U-R-02 T1（plan §5-T1/C-2）：接收应答引擎壳层组装模块；answer 两命令注册见 generate_handler
pub mod recv_answer;
// U-C-03 T1（plan §5-T1）：发送引擎壳层组装模块；命令注册在 T2（plan §5-T2）
pub mod send_engine;
// U-C-04 T1（C-1）：设置持久化（严格直连开关单一源）；命令注册见 generate_handler
pub mod settings;
// U-C-04 T2（C-4）：严格直连策略层（候选缓冲双结构 + T3 decide_connect 策略流）
pub mod strict_direct;
// U-P-00 C-2（plan §4，KI-018b 对策）：PQ 共享装配模块（aws-lc-rs + X25519MLKEM768 置顶）
pub mod tls_pq;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // U-P-03 T1（plan §4）：MacosLauncher 引入面（LaunchAgent=macOS 自启项通道）
    use tauri_plugin_autostart::MacosLauncher;
    // U-P-00 C-1（plan §4）：装配点必须最早且唯一——reqwest/tungstenite 均吃进程默认
    // provider，任何网络调用前不装齐 = ClientHello 形态退回无 PQ 组（KI-018b 切点复活）
    tls_pq::install_pq_provider();
    tauri::Builder::default()
        // U-R-03 T0（C-1）：通知/对话框两插件接线（JS 面经 capabilities/default.json 五权限授权）
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        // U-P-03 T1（plan §4）：开机自启插件（消费面=commands::toggle_autostart 经
        // ManagerExt；第二参 Option<Vec<&str>>=额外启动参数，None 即无——彩排 F4：
        // 2.6.0 起签名收 Option，vec![] 必 E0308）
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            None,
        ))
        // U-R-03 T0（C-1）：托盘常驻（FR-5.2 前置：关窗=隐藏驻留，托盘菜单显/隐/退出）。
        // setup 内建托盘（TrayIconBuilder feature="tray-icon"）；图标复用现有默认窗口
        // 图标（tauri.conf.json bundle.icon 的 icon.ico 编译期内嵌，R-2 不引新资源）。
        .setup(|app| {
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
                .show_menu_on_left_click(true)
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
                .build(app)?;
            // U-R-03 T1（C-2/F15）：密钥轮换后台循环启动（token 缺失 60s 退避自愈；
            // 暂停面经 keyring_set_paused 由前端桥接——FR-3.6b）
            crate::keyring::start(app.handle().clone());
            Ok(())
        })
        // 关窗=隐藏驻留（FR-5.2 常驻面）：prevent_close 拦截销毁 + hide——退出唯一
        // 通道 = 托盘菜单「退出」，窗口 X 不再终结进程（常驻接收密钥轮换随行）
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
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
            // 2026-09-28 hotfix 十一段：诊断文件日志（弹窗链观测，不改行为）
            commands::diag_trace,
            // UR-02：历史双屏接真（GET /api/v1/history invoke 面——漏注册=静默 404）
            commands::history_list,
            // UR-03：本机 device_id 只读快照（侧栏显示面，禁注册副作用）
            commands::device_id_get
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

// T0（plan §5-T0 步骤 3，R-4）：最小测试钉住「src-tauri 独立 workspace 内 cargo test 可行」这一可行性本身
#[cfg(test)]
mod smoke {
    #[test]
    fn t0_cargo_test_runs() {
        assert_eq!(1 + 1, 2);
    }
}
