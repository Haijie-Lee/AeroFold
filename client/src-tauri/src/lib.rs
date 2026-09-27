pub mod commands;
pub mod identity;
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

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // F-8：命令面必须经 generate_handler 注册（漏注册 = 前端 invoke 报 command not found）；
        // 四命令全列（C-3/T8 步骤 3b）+ U-C-03 T2 五命令（C-4：发送三薄壳+身份/基址两只读）
        // + U-C-03 T3 一命令（§9-2 裁定①：WS 鉴权腿闭合）+ U-C-04 T1 两命令（C-1 设置面）
        // + U-C-04 T2 一命令（C-4：connect.candidates 帧转发 pending 表）
        // + U-R-02 T1 两命令（C-2/C-4：接收应答起跑/取消）+ T2 一命令（C-3/C-4：探针计数）
        .invoke_handler(tauri::generate_handler![
            commands::register_device,
            commands::presence_start,
            commands::presence_status,
            commands::session_get,
            commands::send_start,
            commands::send_cancel,
            commands::send_status,
            commands::get_server_base,
            commands::get_device_token,
            commands::sign_ws_nonce,
            commands::get_settings,
            commands::set_settings,
            commands::punch_peer_candidates,
            commands::answer_start,
            commands::answer_cancel,
            commands::probe_counts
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
