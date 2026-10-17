//! 壳层命令面（AN-05 T5 收敛形态）：48 个平台命令薄壳（签名逐字——
//! TS 桥契约，generate_handler 注册名不变）+ 壳件（resolve_identity_dir/device_token/
//! toggle_autostart 双 cfg 变体/open_recv_dir/pending_flash_set/diag_trace）+ presence
//! 运行中任务注册表（StatusSink/PresenceHandle/presence_state——runtime 所有权归壳
//! GC-N8）。核面（24 个 `*_core` + DTO + 纯 helper + 核面单测）物理迁
//! `aerofold_core::commands`（CTR-N8/N10），glob 再出口保活既有路径。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::rest::{self, RestClient};

// AN-05 T3（CTR-N8）：错误映射/注入缝/基址单源纯件迁 aerofold_core::commands，
// glob 再出口保活 crate::commands::<item> 既有路径（examples/tests 零改动锚）。
// AN-05 T5（CTR-N8/N10）：24 个 `*_core` + DTO + 纯 helper 同归核面——路径保活面
// 扩及全部核件（fetch_relay_offer_core 判例同形）。
pub use aerofold_core::commands::*;

/// C-10 dir 解析序（壳层专用；keyring::start 后台循环同消费——七段起 authed 面
/// RestClient 需目录上下文）：`AEROFOLD_IDENTITY_DIR` env 优先（单测/T10 live
/// smoke 注入通道）→ `{app_data_dir}/aerofold`。
pub(crate) fn resolve_identity_dir(app: &tauri::AppHandle) -> Result<PathBuf, CmdError> {
    if let Ok(dir) = std::env::var("AEROFOLD_IDENTITY_DIR") {
        if !dir.is_empty() {
            return Ok(PathBuf::from(dir));
        }
    }
    use tauri::Manager;
    let base = app
        .path()
        .app_data_dir()
        .map_err(|e| CmdError::internal(e.to_string()))?;
    Ok(base.join("aerofold"))
}

// ---- U-C-03 T2（C-4）：发送命令三薄壳 + 身份/基址两只读命令 ----

/// get_server_base 壳（C-4①）：前端 rest.ts/ws.ts 基址归一的唯一 invoke 消费点。
/// AN-10 T2：取值改走生效基址单源（override>env>常量）；目录解析失败降级 env/常量
/// 链——基址是启动关键面，禁因目录解析抖动整面拒答（返回 String 契约不动）。
#[tauri::command]
pub fn get_server_base(app: tauri::AppHandle) -> String {
    resolve_identity_dir(&app)
        .map(|dir| effective_server_base_in_dir(&dir))
        .unwrap_or_else(|_| server_base())
}

/// set_server_base 壳（AN-10 T2 裁定 3）：override 写/删双态同命令——空串=删档恢复
/// 默认（幂等），非空=校验归一落档（非法就地报错禁写盘）；返回写后生效基址+来源
///（UI 即时反馈免二次 invoke）。写盘核 set_server_override_in_dir 在 core（io 归
/// 核面既有模式，壳零逻辑）。
#[tauri::command]
pub fn set_server_base(url: String, app: tauri::AppHandle) -> Result<ServerBaseInfo, CmdError> {
    let dir = resolve_identity_dir(&app)?;
    set_server_override_in_dir(&dir, &url)
}

/// get_server_base_info 壳（AN-10 T2 裁定 5）：设置页展示读面（生效基址+来源）。
/// get_server_base 返回 String 契约不动（rest.ts/ws.ts 数十消费点零涟漪），来源
/// 标注另起只读命令（后端单源，禁前端按「等于常量」重推）。
#[tauri::command]
pub fn get_server_base_info(app: tauri::AppHandle) -> Result<ServerBaseInfo, CmdError> {
    let dir = resolve_identity_dir(&app)?;
    Ok(server_base_info_in_dir(&dir))
}

/// token 读取面（C-4② 归一单源）：identity.json 既有加载（三分支语义，缺失/损坏
/// 显式报错，禁静默重建）。relay-usage 上报（C-5）与 get_device_token 命令同消费。
pub(crate) fn device_token(app: &tauri::AppHandle) -> Result<String, CmdError> {
    let dir = resolve_identity_dir(app)?;
    Ok(identity_or_missing(&dir)?.token)
}

/// get_device_token 壳（C-4②）：未注册 → IDENTITY_MISSING 可辨识错误，禁回退空
/// token——空 Bearer 只会在服务端劣化成 401，排障链断。
#[tauri::command]
pub fn get_device_token(app: tauri::AppHandle) -> Result<String, CmdError> {
    device_token(&app)
}

/// 注册命令壳（C-3 签名逐字；app 为框架注入参）。
#[tauri::command]
pub async fn register_device(
    server: String,
    app: tauri::AppHandle,
) -> Result<DeviceInfo, CmdError> {
    let dir = resolve_identity_dir(&app)?;
    let client = rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    register_device_core(&client, &dir, &server).await
}

/// session_get 壳（C-3 签名逐字）：需 app 解 dir 得 device_token。
#[tauri::command]
pub async fn session_get(
    server: String,
    session_id: String,
    app: tauri::AppHandle,
) -> Result<SessionInfo, CmdError> {
    let dir = resolve_identity_dir(&app)?;
    let client = rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    session_get_core(&client, &dir, &server, &session_id).await
}

/// pair_prepare 壳：SendScreen 门控轮询消费。server 显式入参同 session_get 族判例
///（前端取值唯一源 get_server_base），AppHandle 壳不入单测。
#[tauri::command]
pub async fn pair_prepare(
    server: String,
    key: String,
    app: tauri::AppHandle,
) -> Result<PairPrepareInfo, CmdError> {
    let dir = resolve_identity_dir(&app)?;
    let client = rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    pair_prepare_core(&client, &dir, &server, &key).await
}

/// pair 壳：SendScreen onSend 消费。server+key+清单三入参（清单必传——/pair 体
/// files 服务端强制非空且 size>0，占位 0 由壳内实测覆盖）；Bearer 同 pair_prepare
/// 形态，AppHandle 壳不入单测（⑤ 判例）。
#[tauri::command]
pub async fn pair(
    server: String,
    key: String,
    files: Vec<PairFileIn>,
    app: tauri::AppHandle,
) -> Result<PairStartOutcome, CmdError> {
    let dir = resolve_identity_dir(&app)?;
    let client = rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    pair_core(&client, &dir, &server, &key, &files).await
}

// ---- 2026-09-28 hotfix（五段）：GET relay-offer 兜底拉取命令 ----
// RelayOfferInfo 载荷 + fetch_relay_offer_core 内核已物理迁 aerofold_core::commands
// （AN-05 T4：core checkup run_with_token 跨 crate 消费缝——留壳必 E0425 循环依赖
// 死路；T3 commands 纯件判例 B 同形），本壳经 glob 再出口行保活既有路径。

/// fetch_relay_offer 壳：SendScreen onSend 兜底轮询消费。server+session_id 入参同
/// session_get 族判例，AppHandle 壳不入单测（⑤ 判例）。
#[tauri::command]
pub async fn fetch_relay_offer(
    server: String,
    session_id: String,
    app: tauri::AppHandle,
) -> Result<RelayOfferInfo, CmdError> {
    let dir = resolve_identity_dir(&app)?;
    let client = rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    fetch_relay_offer_core(&client, &dir, &server, &session_id).await
}

/// session_accept 壳：AwaitingConsentDialog「接受」消费。server+session_id 入参同
/// fetch_relay_offer 判例。
#[tauri::command]
pub async fn session_accept(
    server: String,
    session_id: String,
    app: tauri::AppHandle,
) -> Result<(), CmdError> {
    let dir = resolve_identity_dir(&app)?;
    let client = rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    session_accept_core(&client, &dir, &server, &session_id).await
}

/// session_reject 壳：AwaitingConsentDialog「拒绝」消费（reason 固定文案由 TS 面供给）。
#[tauri::command]
pub async fn session_reject(
    server: String,
    session_id: String,
    reason: String,
    app: tauri::AppHandle,
) -> Result<(), CmdError> {
    let dir = resolve_identity_dir(&app)?;
    let client = rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    session_reject_core(&client, &dir, &server, &session_id, &reason).await
}

/// session_complete 壳：App.tsx session-done 臂消费（UR-05 T2；server+session_id+
/// transferred_bytes 入参同 session_reject 三件判例）。AppHandle 壳不入单测（⑤ 判例）。
#[tauri::command]
pub async fn session_complete(
    server: String,
    session_id: String,
    transferred_bytes: i64,
    app: tauri::AppHandle,
) -> Result<(), CmdError> {
    let dir = resolve_identity_dir(&app)?;
    let client = rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    session_complete_core(&client, &dir, &server, &session_id, transferred_bytes).await
}

// ---- U-P-03 T1：开机自启翻转（OS 注册项真源 + settings 镜像同步） ----

/// toggle_autostart 壳（U-P-03 T1/plan §4）：先翻 OS 自启注册项（tauri-plugin-autostart
/// ManagerExt 面；app 自有命令免 ACL——capabilities 仅管 core:/plugin: 面），成功后才
/// 落 settings.autostart 镜像（复用 settings::update load-modify-save 单源，禁全量覆写）。
/// 真源=OS 注册项：注册失败即整令上抛（CmdError::internal——全仓命令唯一错误落点，
/// 禁 String 面，彩排 F8），镜像不落；UI 侧不回滚翻转（同 strictDirect 判例，重进
/// 设置屏以壳内值归一）。AppHandle 壳不入单测（commands.rs tests ⑤⑥ 判例）。
#[cfg(desktop)]
#[tauri::command]
pub fn toggle_autostart(app: tauri::AppHandle, enabled: bool) -> Result<(), CmdError> {
    use tauri_plugin_autostart::ManagerExt;
    let outcome = if enabled {
        app.autolaunch().enable()
    } else {
        // P3 修（TODO row 39）：HKCU Run 值被外部清理时 delete_value 报 INTERNAL_ERROR
        // 且开关回弹——disable 前以 is_enabled 短路（值不在=已关，幂等 off）；
        // 镜像仍经尾部 settings::update 落 false（状态归一）
        if app
            .autolaunch()
            .is_enabled()
            .map_err(|e| CmdError::internal(e.to_string()))?
        {
            app.autolaunch().disable()
        } else {
            Ok(())
        }
    };
    outcome.map_err(|e| CmdError::internal(e.to_string()))?;
    crate::settings::update(&app, |s| s.autostart = Some(enabled))
        .map_err(|e| CmdError::internal(e.to_string()))?;
    Ok(())
}

// AN-06 定案（GC-A5 诚实形态）：移动端无 OS 自启注册面（依赖 crate 内部
// cfg(not(any(android,ios))) 门控，类型层消失），返回显式不支持错误；**禁假成功
// 写 settings 镜像**——彩排期 stub 曾撒谎（UI 显示已开、OS 零效果），本版修复；
// TS 面经 is_mobile() 隐藏开关（CTR-A5）
#[cfg(not(desktop))]
#[tauri::command]
pub fn toggle_autostart(_app: tauri::AppHandle, _enabled: bool) -> Result<(), CmdError> {
    Err(CmdError::internal("not supported on Android"))
}

/// TS 平台探测单源（AN-06 定案/裁定 C/CTR-A5）：app 自有命令免 ACL（capabilities
/// 仅管 core:/plugin: 面）；SettingsScreen/SendScreen/ReceiverSettingsScreen 统一
/// 消费，禁各自发明探测面。Android=v1 实装面；iOS 后置（SRS 实现范围裁定 1）。
#[tauri::command]
pub fn is_mobile() -> bool {
    cfg!(target_os = "android")
}

/// sign_ws_nonce 壳（§9-2 裁定①）：ws.ts Tauri 分支鉴权帧签名唯一入口；浏览器分支
/// 保留 TS crypto.subtle 现状（client-mock 专形，demo 线零改动）。
#[tauri::command]
pub fn sign_ws_nonce(
    device_id: String,
    nonce: String,
    app: tauri::AppHandle,
) -> Result<String, CmdError> {
    let dir = resolve_identity_dir(&app)?;
    sign_ws_nonce_core(&dir, &device_id, &nonce)
}

/// ws_auth_frame 壳：ws.ts Tauri 分支鉴权帧唯一入口（原 registerDevice+apiFetch
/// challenge+sign_ws_nonce 三步收编为此单命令）。
#[tauri::command]
pub async fn ws_auth_frame(app: tauri::AppHandle) -> Result<WsAuthFrame, CmdError> {
    let dir = resolve_identity_dir(&app)?;
    let client = rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    // AN-10 T2：生效基址单源（override 感知）——presence/WS 面随设置页改址切换
    ws_auth_frame_core(&client, &dir, &effective_server_base_in_dir(&dir)).await
}

/// send_start 薄壳（C-4 逐字段 + C-5 T4 增 strict/stun_servers + T4 F 增 prefer_direct；
/// 参数经 Tauri 桥 camelCase↔snake_case）：cache_root 用 C-9 default_cache_root（与身份
/// 目录同 base 派生）；组装逻辑全在 send_engine（壳/核切分同 U-C-01 判例，本壳零逻辑）。
#[allow(clippy::too_many_arguments)] // C-4 命令面参数逐字 + C-5/T4 F 增三参，禁为 lint 凑结构体改签名
#[tauri::command]
pub async fn send_start(
    app: tauri::AppHandle,
    session_id: String,
    ticket: String,
    relay_urls: Vec<String>,
    sid: String,
    rate_hint: Option<u16>,
    file_paths: Vec<String>,
    strict: bool,
    // T4 F（裁定 2 同链透传）：TS 触发点读 settings 双键 → invoke → 本签名 → 引擎；
    // strict=true 时引擎侧不消费（C2 表 prefer 忽略）
    prefer_direct: bool,
    stun_servers: Vec<String>,
) -> Result<(), CmdError> {
    let cache_root = crate::send_engine::default_cache_root(&app);
    // 注入缝接线（CTR-N1/N2）：事件桥 + 目录解析闭包（resolve_identity_dir 逐字委托）
    let bridge = Arc::new(crate::bridge::TauriEventBridge(app.clone()));
    let dir_app = app.clone();
    let dir_of: DirFn = Arc::new(move || resolve_identity_dir(&dir_app));
    let sid_keep = session_id.clone();
    let result = crate::send_engine::start_send(
        bridge,
        dir_of,
        session_id,
        ticket,
        relay_urls,
        sid,
        rate_hint,
        file_paths,
        cache_root,
        strict,
        prefer_direct,
        stun_servers,
    )
    .await;
    // AN-06 T3（CTR-A4）：命令返回点=FGS 起停查询点之一（收发双侧会话键控）
    #[cfg(target_os = "android")]
    if result.is_ok() {
        crate::fgs::on_session_started(&app, &sid_keep);
    }
    #[cfg(not(target_os = "android"))]
    let _ = sid_keep;
    result
}

/// send_cancel 薄壳（C-4）：返回是否确有运行中会话被取消（幂等，无在册 false）。
/// RB-02 C3：显式取消=真终态——成功臂清 send-sessions 档（false=无在册不清）；
/// app 为框架注入参（F2：TS 调用面零改动）。
#[tauri::command]
pub fn send_cancel(app: tauri::AppHandle, session_id: String) -> bool {
    let cancelled = crate::send_engine::cancel_send(&session_id);
    if cancelled {
        crate::send_sessions::clear(&app, &session_id);
        // AN-06 T3（CTR-A4）：命令返回点=FGS 起停查询点（双计数归零即停）
        #[cfg(target_os = "android")]
        crate::fgs::on_session_cancelled(&app, &session_id);
    }
    cancelled
}

/// send_status 薄壳（C-4）：idle|running|done——C-4 触发闸幂等判据，T3 消费。
#[tauri::command]
pub fn send_status(session_id: String) -> String {
    crate::send_engine::send_status(&session_id).to_string()
}

// ---- U-R-02 T1（C-2/C-4）：接收应答命令两薄壳 ----

/// answer_start 薄壳（C-2/C-4 逐字段）：recv_root 用 C-2 default_recv_root（优先级
/// 链 env AEROFOLD_RECV_DIR > settings.recv_dir > 默认，T4/C-5 钉序）；组装逻辑全在
/// recv_answer（壳/核切分同 send_start 判例，本壳零逻辑）。
#[allow(clippy::too_many_arguments)] // C-4 命令面参数逐字 + T4 F 增 prefer_direct，禁为 lint 凑结构体改签名
#[tauri::command]
pub async fn answer_start(
    app: tauri::AppHandle,
    session_id: String,
    ticket: String,
    relay_urls: Vec<String>,
    sid: String,
    rate_hint: Option<u16>,
    strict: bool,
    // T4 F（裁定 2 同链透传，send_start 同判）：strict=true 时引擎侧不消费（C2 表）
    prefer_direct: bool,
    stun_servers: Vec<String>,
) -> Result<(), CmdError> {
    let recv_root = crate::recv_answer::default_recv_root(&app);
    // 注入缝接线（CTR-N1/N2）：同 send_start 判例
    let bridge = Arc::new(crate::bridge::TauriEventBridge(app.clone()));
    let dir_app = app.clone();
    let dir_of: DirFn = Arc::new(move || resolve_identity_dir(&dir_app));
    let sid_keep = session_id.clone();
    let result = crate::recv_answer::answer_start(
        bridge,
        dir_of,
        session_id,
        ticket,
        relay_urls,
        sid,
        rate_hint,
        strict,
        prefer_direct,
        stun_servers,
        recv_root,
    )
    .await;
    // AN-06 T3（CTR-A4/裁定 B）：接收侧纳入 FGS 键控——命令返回点查询（同 send_start）
    #[cfg(target_os = "android")]
    if result.is_ok() {
        crate::fgs::on_session_started(&app, &sid_keep);
    }
    #[cfg(not(target_os = "android"))]
    let _ = sid_keep;
    result
}

/// answer_cancel 薄壳（C-4）：返回是否确有运行中会话被取消（幂等，无在册 false）。
/// AN-06 T3：app 为框架注入参（F2 判例 TS 调用面零改动）——FGS 起停查询点消费。
#[tauri::command]
pub fn answer_cancel(app: tauri::AppHandle, session_id: String) -> bool {
    let cancelled = crate::recv_answer::cancel_answer(&session_id);
    // AN-06 T3（CTR-A4）：命令返回点=FGS 起停查询点（双计数归零即停）
    #[cfg(target_os = "android")]
    if cancelled {
        crate::fgs::on_session_cancelled(&app, &session_id);
    }
    #[cfg(not(target_os = "android"))]
    let _ = &app;
    cancelled
}

/// probe_counts 薄壳（U-R-02 T2，C-4）：探针接收器全局计数表读取（无会话/未登记 0；
/// shutdown 后条目保留——会话终态后仍可查终值，见 aerofold_checkup 统一应答器
/// registry 注；C4B 裁定一后应答器本体在 checkup crate，短号换算仍归壳层单源）。
#[tauri::command]
pub fn probe_counts(session_id: String) -> u64 {
    aerofold_checkup::probe_counts(&crate::recv_answer::short_id(&session_id))
}

// ---- presence 命令（T8）：状态镜像 + presence://status 事件广播 ----

/// T8 壳：AppHandle 适配 EventSink（C-3 切分的壳侧半）——镜像状态供
/// presence_status 读取 + 广播 `presence://status`（payload = PresenceInfo，
/// 前端 listen 同名；事件名字面量唯一出处在此适配壳）。
struct StatusSink {
    status: Arc<std::sync::Mutex<crate::presence::PresenceInfo>>,
    app: tauri::AppHandle,
}

impl crate::presence::EventSink for StatusSink {
    fn emit_status(&self, p: crate::presence::PresenceInfo) {
        *self.status.lock().unwrap() = p.clone();
        use tauri::Emitter;
        let _ = self.app.emit("presence://status", &p);
    }
}

struct PresenceHandle {
    server: String,
    abort: tokio::task::AbortHandle,
    status: Arc<std::sync::Mutex<crate::presence::PresenceInfo>>,
}

fn presence_state() -> &'static tokio::sync::Mutex<Option<PresenceHandle>> {
    static STATE: std::sync::OnceLock<tokio::sync::Mutex<Option<PresenceHandle>>> =
        std::sync::OnceLock::new();
    STATE.get_or_init(|| tokio::sync::Mutex::new(None))
}

/// presence_start 幂等判定（纯决策，可单测）：同 server ∧ 运行任务未结束才短路
/// 复用。「同 server 即 Ok」旧语义会把一次瞬态 fatal 固化成本会话恒离线
/// （2026-10-12 真机根因第二腿：任务死了但重入全被幂等挡掉）——死任务必须重启。
fn presence_task_reusable(h: &PresenceHandle, server: &str) -> bool {
    h.server == server && !h.abort.is_finished()
}

/// presence_start 壳（C-3 签名逐字）：幂等——同 server 且任务存活重入 Ok；异 server
/// 或任务已终（fatal 退出）则换连接重启（abort 旧循环再启新）。循环体错误只记录不
/// 上抛（伴生循环口径，sweeper 同判例）。
#[tauri::command]
pub async fn presence_start(server: String, app: tauri::AppHandle) -> Result<(), CmdError> {
    let dir = resolve_identity_dir(&app)?;
    let client = rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    let state = presence_state();
    let mut guard = state.lock().await;
    if let Some(h) = guard.as_ref() {
        if presence_task_reusable(h, &server) {
            return Ok(());
        }
        h.abort.abort();
    }
    let status = Arc::new(std::sync::Mutex::new(crate::presence::PresenceInfo {
        online: false,
        since_unix: 0,
    }));
    let sink = Arc::new(StatusSink {
        status: status.clone(),
        app,
    });
    let core = crate::presence::PresenceCore::new(sink, crate::presence::HEARTBEAT_PROD);
    let server_for_task = server.clone();
    let task = tokio::spawn(async move {
        if let Err(e) = core.run(&client, &dir, &server_for_task).await {
            eprintln!("presence loop ended: {e:?}");
        }
    });
    *guard = Some(PresenceHandle {
        server,
        abort: task.abort_handle(),
        status,
    });
    Ok(())
}

/// presence_status 壳（C-3 签名逐字）：纯内存态，无需 app；未启动 = 恒离线
/// （since_unix 0 标记从未在线，区别于「曾在线后离线」）。
#[tauri::command]
pub async fn presence_status() -> Result<crate::presence::PresenceInfo, CmdError> {
    let state = presence_state();
    let guard = state.lock().await;
    Ok(match guard.as_ref() {
        Some(h) => h.status.lock().unwrap().clone(),
        None => crate::presence::PresenceInfo {
            online: false,
            since_unix: 0,
        },
    })
}

// ---- U-C-04 T1（C-1）设置读写 + U-R-03 T4（C-5/F5）接收目录/TTL 扩容 ----
// 写路径统一 load-modify-save（settings::update 单源）：每命令只覆写自己管的那一个
// 字段，其余字段原样保档（彩排 F5 实害形态 = 全量覆写抹 recv_dir，已在核侧堵死）。

/// get_settings 壳（C-1）：恒成功——settings 缺失/损坏静默回退 Default（容错语义
/// 与 identity 显式报错分域，理由注记在 settings.rs 模块头，禁互串）。
#[tauri::command]
pub fn get_settings(app: tauri::AppHandle) -> crate::settings::Settings {
    crate::settings::load(&app)
}

/// set_settings 壳（C-1 + T4/F5；RB-02 F7 对象形 Option 字段；T3/C2 增 prefer_direct）：
/// 每个 Some 字段各走 update_with 单源覆写，**None 不覆写**（调用方只传自己管的字段——翻
/// auto_resume 不碰 strict_direct，不写「传当前值防覆写」冗余逻辑）；写失败 internal 上抛。
#[tauri::command]
pub fn set_settings(
    app: tauri::AppHandle,
    strict_direct: Option<bool>,
    auto_resume: Option<bool>,
    prefer_direct: Option<bool>,
) -> Result<crate::settings::Settings, CmdError> {
    crate::settings::update(&app, |s| {
        if let Some(v) = strict_direct {
            s.strict_direct = v;
        }
        if let Some(v) = auto_resume {
            s.auto_resume = v;
        }
        if let Some(v) = prefer_direct {
            s.prefer_direct = v;
        }
    })
    .map_err(|e| CmdError::internal(e.to_string()))
}

/// get_recv_dir 壳（T4/C-5）：生效接收目录 = 优先级链解析（recv_answer
/// default_recv_root 单源：env AEROFOLD_RECV_DIR > settings.recv_dir > 默认）+
/// 惰性 create_dir_all（幂等，首次读取即建——「打开目录」与引擎落盘的前置面）；
/// 创建失败不阻断路径返回（显示优先；消费侧 open_recv_dir validate/引擎落盘各自
/// 显式报错，错误面在那里收口）。
#[tauri::command]
pub fn get_recv_dir(app: tauri::AppHandle) -> String {
    let dir = crate::recv_answer::default_recv_root(&app);
    let _ = std::fs::create_dir_all(&dir);
    dir.to_string_lossy().into_owned()
}

/// set_recv_dir 壳（T4/C-5）：dialog 所选目录持久化；先校验存在且目录
///（validate_recv_dir 单源——RECV_DIR_MISSING/NOT_DIR 可辨识码，dialog 只能选存在
/// 目录，此处防御绕行面），再 load-modify-save 落档 recv_dir。
#[tauri::command]
pub fn set_recv_dir(
    app: tauri::AppHandle,
    path: String,
) -> Result<crate::settings::Settings, CmdError> {
    validate_recv_dir(Path::new(&path))?;
    crate::settings::update(&app, |s| s.recv_dir = Some(path))
        .map_err(|e| CmdError::internal(e.to_string()))
}

/// set_key_ttl 壳（T4/C-5）：TTL 分钟档持久化；钳 [1,60]（server create 校验面
/// 60–3600s 的分钟域逐字换算，keys.go:70 同域——UI 下拉只出合法档，此处防御钳制）。
#[tauri::command]
pub fn set_key_ttl(
    app: tauri::AppHandle,
    minutes: u32,
) -> Result<crate::settings::Settings, CmdError> {
    crate::settings::update(&app, |s| s.key_ttl_minutes = Some(minutes.clamp(1, 60)))
        .map_err(|e| CmdError::internal(e.to_string()))
}

// ---- U-R-03 T1（C-2）：密钥轮换三命令 ----

/// key_rotate_now 壳（FR-3.6c 手动刷新；七段起走 authed 统一层——token 死不再致命，
/// 401 重签回写就地自愈，「立即刷新」按钮复活）：fetch current → rotate immediate=true
///（旧钥即刻 revoked）/无钥 create 自举；成功即更新内存明文缓存 + emit key-rotated
///（与后台轮换同一事件面，前端密钥卡 listen 单源）。明文经事件与缓存走（G4：返回值
/// 不带明文，复制面唯一入口 key_copy_current）。
#[tauri::command]
pub async fn key_rotate_now(app: tauri::AppHandle) -> Result<crate::keyring::KeyState, CmdError> {
    let dir = resolve_identity_dir(&app)?;
    let client = rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    let rest_client = RestClient::with_identity(client, &effective_server_base_in_dir(&dir), &dir);
    let current = crate::keyring::fetch_current(&rest_client).await?;
    let rotated = match &current {
        Some(k) => crate::keyring::rotate_key(&rest_client, &k.key_id, true).await,
        None => {
            // T4 接线（F5）：自举 create 的 TTL 与后台循环同源 settings.key_ttl_minutes
            let ttl = crate::keyring::ttl_target_from_settings(
                crate::settings::load(&app).key_ttl_minutes,
            );
            crate::keyring::create_key(&rest_client, ttl).await
        }
    }?;
    if let Some(payload) = crate::keyring::cache_and_payload(&rotated) {
        use tauri::Emitter;
        let _ = app.emit("key-rotated", &payload);
    }
    Ok(rotated)
}

/// key_copy_current 壳（FR-3.3 一键复制）：明文内存缓存单源读取（G4：不落盘不入
/// 日志；无钥 None——前端按无钥态呈现）。
#[tauri::command]
pub fn key_copy_current() -> Option<String> {
    crate::keyring::current_plaintext()
}

/// keyring_set_paused 壳（FR-3.6b 暂停桥）：App.tsx 在 incomingRequest/transferring
/// 时 invoke true；AtomicBool 静态单源在 keyring（纯置位，幂等）。
#[tauri::command]
pub fn keyring_set_paused(paused: bool) {
    crate::keyring::set_paused(paused);
}

/// pending_flash_set 壳（UR-04 T1 闪烁桥）：App.tsx 在 incomingRequest 在案时
/// invoke true；AtomicBool 静态单源在 lib.rs（keyring paused 同判例，纯置位幂等）。
#[tauri::command]
pub fn pending_flash_set(active: bool) {
    use std::sync::atomic::Ordering;
    crate::TRAY_PENDING.store(active, Ordering::Relaxed);
}

/// keys_list 壳：ReceiveScreen 槽位卡挂载消费。server 显式入参同 session_get 族判例。
#[tauri::command]
pub async fn keys_list(
    server: String,
    app: tauri::AppHandle,
) -> Result<Vec<KeySlotInfo>, CmdError> {
    let dir = resolve_identity_dir(&app)?;
    let client = rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    keys_list_core(&client, &dir, &server).await
}

/// keys_create_fixed 壳：ReceiveScreen「+ 生成新密钥」onClick 消费（成功后 UI 一次性
/// 展示明文+复制，关闭即弃）。server 显式入参同 keys_list 判例。
#[tauri::command]
pub async fn keys_create_fixed(
    server: String,
    app: tauri::AppHandle,
) -> Result<KeyCreateFixedInfo, CmdError> {
    let dir = resolve_identity_dir(&app)?;
    let client = rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    keys_create_fixed_core(&client, &dir, &server).await
}

/// allowlist_list 壳：AllowlistCardLive loadPage 消费。server 显式入参同 keys_list 判例。
#[tauri::command]
pub async fn allowlist_list(
    server: String,
    cursor: String,
    app: tauri::AppHandle,
) -> Result<AllowlistListResult, CmdError> {
    let dir = resolve_identity_dir(&app)?;
    let client = rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    allowlist_list_core(&client, &dir, &server, &cursor).await
}

/// allowlist_add 壳：AllowlistCardLive「录入」submit 消费。
#[tauri::command]
pub async fn allowlist_add(
    server: String,
    sender_device_id: String,
    fingerprint: String,
    app: tauri::AppHandle,
) -> Result<(), CmdError> {
    let dir = resolve_identity_dir(&app)?;
    let client = rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    allowlist_add_core(&client, &dir, &server, &sender_device_id, &fingerprint).await
}

/// allowlist_delete 壳：AllowlistCardLive 行内「确认移除」消费。
#[tauri::command]
pub async fn allowlist_delete(
    server: String,
    sender_device_id: String,
    app: tauri::AppHandle,
) -> Result<(), CmdError> {
    let dir = resolve_identity_dir(&app)?;
    let client = rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    allowlist_delete_core(&client, &dir, &server, &sender_device_id).await
}

/// open_recv_dir 壳（C-4/F9 + T4/C-5 接线）：目录源 = recv 根优先级链（recv_answer
/// default_recv_root：env AEROFOLD_RECV_DIR > settings.recv_dir > 默认——T4 起
/// settings.recv_dir 已入链，原「T4 前临时口径」注记作废）。
#[cfg(desktop)]
#[tauri::command]
pub fn open_recv_dir(app: tauri::AppHandle) -> Result<(), CmdError> {
    let dir = crate::recv_answer::default_recv_root(&app);
    open_recv_dir_core(&dir)
}

// AN-06 T2（CTR-A6）：open_recv_dir 移动臂 = 文件管理器 intent（壳侧平台分派——
// open_recv_dir_core 现仅 cfg(windows) 臂）。经 AerofoldBridge.openDir（FileProvider
// URI + ACTION_VIEW）best-effort；无 handler/无文件管理器→显式 OPEN_DIR_FAILED
// 上抛（GC-A5 禁假成功）；CTR-A6 钉「真机必须实测核验（不可跳过）」→T7 验。
#[cfg(not(desktop))]
#[tauri::command]
pub fn open_recv_dir(app: tauri::AppHandle) -> Result<(), CmdError> {
    let dir = crate::recv_answer::default_recv_root(&app);
    crate::mobile_bridge::open_dir(&app, &dir)
}

// ---- U-C-04 T2（C-4）：WS connect.candidates 帧转发 ----

/// punch_peer_candidates 壳（C-4）：ws.ts dispatch 的 connect.candidates 帧
/// {session_id, candidates} 转发 strict_direct 候选缓冲（pending 表/mpsc 双结构，
/// 路由语义在 strict_direct 模块头）；session_id 校验/批形状解析失败 internal 上抛
/// （帧面无回执通道——ws 坏帧由调用方 console 归因，此处 Err 仅 Tauri 桥回执面）。
#[tauri::command]
pub fn punch_peer_candidates(
    session_id: String,
    candidates: serde_json::Value,
) -> Result<(), CmdError> {
    crate::strict_direct::push_peer_candidates(&session_id, candidates).map_err(CmdError::internal)
}

/// 诊断日志路径（任务钉：`%LOCALAPPDATA%/com.aerofold.app/aerofold-debug.log`）——
/// app_local_data_dir 在 Windows 恰解析为 LOCALAPPDATA + identifier（tauri.conf.json
/// `com.aerofold.app` 实文），比手读 env LOCALAPPDATA 跨平台且免空值分支。
fn diag_log_path(app: &tauri::AppHandle) -> Result<PathBuf, CmdError> {
    use tauri::Manager;
    Ok(app
        .path()
        .app_local_data_dir()
        .map_err(|e| CmdError::internal(e.to_string()))?
        .join("aerofold-debug.log"))
}

/// diag_trace 壳：前端埋点唯一落盘通道（fire-and-forget——诊断通道自身失败静默，
/// 禁在弹窗链排障现场制造新错误面；调用方 invoke 不 await 不 catch 亦可）。
#[tauri::command]
pub fn diag_trace(app: tauri::AppHandle, msg: String) {
    if let Ok(dir) = diag_log_path(&app) {
        let _ = diag_trace_core(&dir, &msg);
    }
}

/// 壳：Tauri 命令注册面（取件三行与 keys_list 判例逐字同形）。
#[tauri::command]
pub async fn history_list(
    app: tauri::AppHandle,
    server: String,
    cursor: Option<String>,
    limit: Option<u32>,
) -> Result<HistoryPage, CmdError> {
    let dir = resolve_identity_dir(&app)?;
    let client = rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    history_list_core(client, &dir, &server, cursor.as_deref(), limit).await
}

/// 壳：Tauri 命令注册面。
#[tauri::command]
pub async fn device_id_get(app: tauri::AppHandle) -> Result<Option<String>, CmdError> {
    let dir = resolve_identity_dir(&app)?;
    Ok(device_id_get_core(&dir))
}

/// pending_recv_list 壳：InboxScreen 待续收表消费。server 取生效基址单源
///（effective_server_base_in_dir，前端零 server 入参，ws_auth_frame 判例）；recv_root 与 answer_start 同源
/// default_recv_root（plan §4-T2 钉定，禁另起派生）。
#[tauri::command]
pub async fn pending_recv_list(app: tauri::AppHandle) -> Result<Vec<PendingRecvSession>, CmdError> {
    let dir = resolve_identity_dir(&app)?;
    let client = rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    let recv_root = crate::recv_answer::default_recv_root(&app);
    pending_recv_list_core(
        &client,
        &dir,
        &effective_server_base_in_dir(&dir),
        &recv_root,
    )
    .await
}

/// send_session_paths 壳（RB-02 C3 读面，pending_recv_list 薄壳同形态）：跨重启取
/// 持久化 file_paths（缺档/空=None——TS 面 null，同 lastSendPaths null 判例）。
/// 读档失败仍恒 Ok——容错内卷 settings 域（读失败不得阻断续传入口渲染）。
/// GC-A7 副本丢失臂（AN-06 T2）：在档但任一源文件缺失→显式 SourceLost Err
/// （禁静默吞；TS 面标该会话不可续传+提示重选——SenderHistoryScreen/autoResume
/// 双消费点；code 挂 CODE_TEXT 既有 SourceLost 键，F10 行内只显 code）。
#[tauri::command]
pub fn send_session_paths(
    app: tauri::AppHandle,
    session_id: String,
) -> Result<Option<Vec<String>>, CmdError> {
    let Some(paths) = crate::send_sessions::paths(&app, &session_id) else {
        return Ok(None);
    };
    if paths.iter().any(|p| !Path::new(p).is_file()) {
        return Err(CmdError {
            code: "SourceLost".to_string(),
            message: "resume source missing".to_string(),
            retry_after_seconds: None,
        });
    }
    Ok(Some(paths))
}

/// send_session_list 壳（RB-02 C3 读面）：持久化条目清单（[session_id,
/// updated_at_unix][] 二元组数组，时间倒序；SenderHistoryScreen 渲染门控消费）；
/// 恒 Ok——容错内卷同上。
#[tauri::command]
pub fn send_session_list(app: tauri::AppHandle) -> Result<Vec<(String, i64)>, CmdError> {
    Ok(crate::send_sessions::list(&app))
}

/// resume_state 壳：InboxScreen「继续」消费。server 取生效基址单源（同
/// pending_recv_list 判例）。
#[tauri::command]
pub async fn resume_state(
    app: tauri::AppHandle,
    session_id: String,
    files: Vec<PartFileStateIn>,
) -> Result<(), CmdError> {
    let dir = resolve_identity_dir(&app)?;
    let client = rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    resume_state_core(
        &client,
        &dir,
        &effective_server_base_in_dir(&dir),
        &session_id,
        &files,
    )
    .await
}

/// file_stats 壳：SendScreen dialog/drop 双站点回填消费。恒 Ok——单路径 stat 失败
/// 已折为 size=None，无整体错误面（C-2 逐字）。
#[tauri::command]
pub async fn file_stats(paths: Vec<String>) -> Result<Vec<FileStat>, CmdError> {
    Ok(file_stats_core(&paths))
}

/// get_me 壳：ReceiveScreen 暂停卡读面消费。server 取生效基址单源（resume_state
/// 壳判例，前端零 server 入参）。
#[tauri::command]
pub async fn get_me(app: tauri::AppHandle) -> Result<MeInfo, CmdError> {
    let dir = resolve_identity_dir(&app)?;
    let client = rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    get_me_core(&client, &dir, &effective_server_base_in_dir(&dir)).await
}

/// me_set_receiving_paused 壳：ReceiveScreen 暂停卡写面消费。server 取生效基址
/// 单源（同上判例）。
#[tauri::command]
pub async fn me_set_receiving_paused(
    app: tauri::AppHandle,
    paused: bool,
) -> Result<MeInfo, CmdError> {
    let dir = resolve_identity_dir(&app)?;
    let client = rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    me_set_receiving_paused_core(&client, &dir, &effective_server_base_in_dir(&dir), paused).await
}

// ---- AN-06 T2（CTR-A2/GC-A7）：resolve_send_files 双臂 + picked 生命周期钩子 ----

/// picked 副本根（GC-A7/CTR-A2 逐字）：`{app_data_dir}/picked`。与 cache_gov 治理根
/// mirror-cache（send_engine cache_root_from = {base}/mirror-cache）同 base **异子
/// 目录，互不相交**（R-A2/F12 不相交断言）——picked 只存发送副本归 GC-A7 面，镜像
/// 缓存归 cache_gov 面，两域红线各自独立、互不代管。Android app_data_dir =
/// activity.dataDir（tauri path/android.rs app_dir(Data)→getDataDir 映射）。
/// 仅 Android 拷贝臂消费（桌面 identity 臂零 picked 根；生命周期清扫经
/// picked_root_from_identity_dir 单源）。
#[cfg(target_os = "android")]
fn picked_root(app: &tauri::AppHandle) -> Result<PathBuf, CmdError> {
    use tauri::Manager;
    Ok(app
        .path()
        .app_data_dir()
        .map_err(|e| CmdError::internal(e.to_string()))?
        .join("picked"))
}

/// GC-A7 启动孤儿清扫：picked/ 中不被 send_sessions 档案引用的条目删除（上一进程
/// abandoned 且已出档的残件）。**仅启动点调**——运行中「已选未发送」暂存副本不得被
/// 全扫波及（真终态清理走 clear_from 的收窄候选面）。G4：只记件数禁记路径。
pub fn picked_startup_sweep(app: &tauri::AppHandle) {
    let Ok(dir) = resolve_identity_dir(app) else {
        return;
    };
    let referenced = aerofold_core::send_sessions::referenced_paths(&dir);
    // T1-T2 审查 LOW-1 修：sweep 根与 clear_from 同源（picked_root_from_identity_dir
    // 随 env 注入走）——禁混用 app_data_dir 直推根（AEROFOLD_IDENTITY_DIR 覆写下
    // 会拿错基座把真实副本当孤儿清）
    let root = aerofold_core::picked::picked_root_from_identity_dir(&dir);
    let removed = aerofold_core::picked::sweep_unreferenced(&root, &referenced);
    if removed > 0 {
        eprintln!("picked sweep: {removed} orphan cop(ies)");
    }
}

/// resolve_send_files 壳（CTR-A2）：选件解析双臂——桌面 identity 直通（cached_path=
/// 原路径，用户原件永不动）/ Android 拷贝臂（SAF URI → picked/ 副本，cached_path=
/// 副本路径，此后 file_stats/start_send/send_sessions 全消费副本——FR-11.3）。
/// 全臂 spawn_blocking：Android 臂含 fs 拷贝+阻塞式 Kotlin 桥调用，禁占 async worker。
#[tauri::command]
pub async fn resolve_send_files(
    app: tauri::AppHandle,
    uris: Vec<String>,
) -> Result<Vec<PickedFile>, CmdError> {
    tauri::async_runtime::spawn_blocking(move || resolve_send_files_sync(app, uris))
        .await
        .map_err(|e| CmdError::internal(format!("resolve_send_files join: {e}")))?
}

/// 桌面 identity 臂（T2 验证「直通臂单测」挂 core resolve_send_files_direct_core）。
#[cfg(not(target_os = "android"))]
fn resolve_send_files_sync(
    _app: tauri::AppHandle,
    uris: Vec<String>,
) -> Result<Vec<PickedFile>, CmdError> {
    Ok(resolve_send_files_direct_core(&uris))
}

/// Android 拷贝臂（CTR-A2）：逐 uri 门——SAF URI 字面量只落本文件（core 零命中验证
/// 门；壳侧白名单=本文件+mobile_bridge.rs）。非 SAF 形 uri 落 identity 兜底直通
/// （不拷贝）；SAF 形→picked_file_name 命名落 picked/ 根，size=拷贝后 fs 实测
/// （CTR-A2「size 权威」）。任一 uri 失败整令 Err（C-4 整批拒绝判例）。
#[cfg(target_os = "android")]
fn resolve_send_files_sync(
    app: tauri::AppHandle,
    uris: Vec<String>,
) -> Result<Vec<PickedFile>, CmdError> {
    use tauri::Manager;
    let root = picked_root(&app)?;
    std::fs::create_dir_all(&root).map_err(|e| CmdError::internal(e.to_string()))?;
    let mut out = Vec::with_capacity(uris.len());
    for uri in &uris {
        if !uri.starts_with("content://") {
            out.extend(resolve_send_files_direct_core(std::slice::from_ref(uri)));
            continue;
        }
        // 展示名：tauri PathResolver::file_name（Android 臂 content-aware，
        // getFileNameFromUri 查 DISPLAY_NAME）；空/缺失→uri 尾段兜底
        let display_name = app
            .path()
            .file_name(uri)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                uri.rsplit('/')
                    .next()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("file")
                    .to_string()
            });
        let dest = root.join(aerofold_core::picked::picked_file_name(uri, &display_name));
        crate::mobile_bridge::copy_content_uri(&app, uri, &dest)?;
        let size = std::fs::metadata(&dest).ok().map(|m| m.len());
        out.push(PickedFile {
            uri: uri.clone(),
            display_name,
            size,
            cached_path: dest.to_string_lossy().into_owned(),
        });
    }
    Ok(out)
}

// ---- T7② 真机发现修（ACL）：JS→Kotlin 两面经 app 自有命令代理（免 ACL 判例——
// capabilities 仅管 core:/plugin: 面；plugin:aerofold-bridge|* 走插件 ACL 无权限
// 清单=authority.rs "Plugin not found"，T7② CDP 实证）----

/// POST_NOTIFICATIONS 运行时请求 JS 面（CTR-A5 设置页重试；首传前请求走 fgs.rs
/// Rust 直调不经本命令）。
#[cfg(target_os = "android")]
#[tauri::command]
pub fn notif_permission_request(app: tauri::AppHandle) -> Result<bool, CmdError> {
    crate::mobile_bridge::request_notif_permission(&app)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
pub fn notif_permission_request(_app: tauri::AppHandle) -> Result<bool, CmdError> {
    Err(CmdError::internal("not supported on desktop"))
}

/// fgs-cancel 回流监听注册（CTR-A3 事件桥双向 Kotlin→JS 一半）：JS Channel 经
/// run_mobile_plugin 转投 Kotlin Plugin.registerListener（Channel serde 出
/// `__CHANNEL__:` 标记，Kotlin ChannelDeserializer 对收——tauri 设计通道形）。
#[cfg(target_os = "android")]
#[tauri::command]
pub fn fgs_cancel_listen(
    app: tauri::AppHandle,
    channel: tauri::ipc::Channel<serde_json::Value>,
) -> Result<(), CmdError> {
    #[derive(serde::Serialize)]
    struct RegisterReq {
        event: &'static str,
        handler: tauri::ipc::Channel<serde_json::Value>,
    }
    crate::mobile_bridge::register_listener(
        &app,
        RegisterReq {
            event: "fgs-cancel",
            handler: channel,
        },
    )
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
pub fn fgs_cancel_listen(
    _app: tauri::AppHandle,
    _channel: tauri::ipc::Channel<serde_json::Value>,
) -> Result<(), CmdError> {
    Ok(()) // 桌面无 FGS 回流面（TS 侧 isMobile 闸本就不调；空操作幂等）
}

// ---- AN-08 T6（C9）：分享入口双臂——热通道注册 + 冷臂 pending 拉取代理 ----

/// take_pending_share Kotlin 回包形（JSObject{uris} serde 对收）：无 pending =
/// 空数组（Kotlin 恒 resolve 不 reject——pull 设计杀队列竞争）。定义在 commands.rs
/// （非 mobile_bridge.rs——后者仅 cfg(android) 编译，本类型双 cfg 命令臂共用）。
#[derive(serde::Deserialize, serde::Serialize)]
pub struct SharePendingResp {
    pub uris: Vec<String>,
}

/// share-intent 回流监听注册（C9 热臂）：复刻 fgs_cancel_listen 同形，event 硬编码
/// "share-intent"（Kotlin trigger 同名对收）。
#[cfg(target_os = "android")]
#[tauri::command]
pub fn share_intent_listen(
    app: tauri::AppHandle,
    channel: tauri::ipc::Channel<serde_json::Value>,
) -> Result<(), CmdError> {
    #[derive(serde::Serialize)]
    struct RegisterReq {
        event: &'static str,
        handler: tauri::ipc::Channel<serde_json::Value>,
    }
    crate::mobile_bridge::register_listener(
        &app,
        RegisterReq {
            event: "share-intent",
            handler: channel,
        },
    )
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
pub fn share_intent_listen(
    _app: tauri::AppHandle,
    _channel: tauri::ipc::Channel<serde_json::Value>,
) -> Result<(), CmdError> {
    Ok(()) // 桌面无分享 intent 面（TS 侧 isMobile 闸本就不调；空操作幂等）
}

/// 冷臂 pending 拉取代理（C9）：复刻 notif_permission_request 双 cfg app 命令形——
/// plugin: 直调实证死路（上行注释：「plugin:aerofold-bridge|* 走插件 ACL 无权限
/// 清单=Plugin not found」，T7② CDP 判例）。
#[cfg(target_os = "android")]
#[tauri::command]
pub fn share_pending_take(app: tauri::AppHandle) -> Result<SharePendingResp, CmdError> {
    crate::mobile_bridge::take_pending_share(&app)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
pub fn share_pending_take(_app: tauri::AppHandle) -> Result<SharePendingResp, CmdError> {
    // 桌面恒空数组（无冷臂面；TS 侧 isMobile 闸本就不调）
    Ok(SharePendingResp { uris: Vec::new() })
}

/// AN-11 T3：计量切换回流监听注册——复刻 share_intent_listen 同形，event 硬编码
/// "network-metered-changed"（Kotlin watchNetworkMetered 回调 trigger 同名对收）。
#[cfg(target_os = "android")]
#[tauri::command]
pub fn network_metered_listen(
    app: tauri::AppHandle,
    channel: tauri::ipc::Channel<serde_json::Value>,
) -> Result<(), CmdError> {
    #[derive(serde::Serialize)]
    struct RegisterReq {
        event: &'static str,
        handler: tauri::ipc::Channel<serde_json::Value>,
    }
    crate::mobile_bridge::register_listener(
        &app,
        RegisterReq {
            event: "network-metered-changed",
            handler: channel,
        },
    )?;
    // 监听注册后即挂系统回调（重复调幂等——Kotlin 侧 netWatchRegistered 闸）
    crate::mobile_bridge::watch_network_metered(&app)
}

#[cfg(not(target_os = "android"))]
#[tauri::command]
pub fn network_metered_listen(
    _app: tauri::AppHandle,
    _channel: tauri::ipc::Channel<serde_json::Value>,
) -> Result<(), CmdError> {
    Ok(()) // 桌面无回调桥（切换侦测走 TS 轮询兜底；isMobile 闸本就不调）
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "aerofold-cmd-test-{tag}-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&d).unwrap();
        d
    }

    /// ⑤ token 读取面（C-4②）：identity.json 在档 → token 原样可取；缺失 →
    /// IDENTITY_MISSING（禁静默空 token，见 get_device_token 注记）。AppHandle 壳
    /// 不入单测（需 Tauri 运行时），这里只锁 identity 层与错误分支。
    #[test]
    fn device_token_reads_identity_file() {
        let dir = temp_dir("devtoken");
        let mut id = identity::generate();
        id.device_id = "dev_tokenreader0000000000".to_string();
        id.token = "tok-readable".to_string();
        id.save(&dir).unwrap();
        let loaded = identity::load_or_none(&dir).unwrap().unwrap();
        assert_eq!(
            loaded.token, "tok-readable",
            "C-4 token 面直读 identity.json"
        );
        assert!(identity_or_missing(&dir).is_ok());
        assert!(matches!(
            identity_or_missing(&temp_dir("devtoken-missing")),
            Err(CmdError { .. })
        ));
        fs::remove_dir_all(&dir).ok();
    }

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

    /// 恒离线根因回归（壳侧第二腿，2026-10-12）：presence_task_reusable 幂等判定
    /// ——同 server 且任务活 = 复用短路；任务已终 = 必须判不可复用（否则死任务被
    /// 幂等挡住，恒离线无法自愈——修复前「同 server 即 Ok」正是此形态）；异 server
    /// 恒不可复用（换连接语义不变）。
    #[tokio::test]
    async fn presence_task_reusable_only_while_alive() {
        let status = || {
            Arc::new(std::sync::Mutex::new(crate::presence::PresenceInfo {
                online: false,
                since_unix: 0,
            }))
        };
        let live = tokio::spawn(std::future::pending::<()>());
        let h_alive = PresenceHandle {
            server: "https://x.test".to_string(),
            abort: live.abort_handle(),
            status: status(),
        };
        assert!(
            presence_task_reusable(&h_alive, "https://x.test"),
            "同 server 且任务活：复用"
        );
        assert!(
            !presence_task_reusable(&h_alive, "https://y.test"),
            "异 server：换连接"
        );
        let done = tokio::spawn(async {});
        let dead_handle = done.abort_handle();
        let _ = done.await; // JoinHandle 返回 = 任务确定已结束
        let h_dead = PresenceHandle {
            server: "https://x.test".to_string(),
            abort: dead_handle,
            status: status(),
        };
        assert!(
            !presence_task_reusable(&h_dead, "https://x.test"),
            "死任务：必须重启自愈"
        );
        live.abort();
    }
}
