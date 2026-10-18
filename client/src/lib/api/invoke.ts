/* Tauri invoke 消费面（U-C-01 T9，C-11）：Rust 四命令 + presence://status 事件的
   唯一 TS 薄层。类型与 C-4 serde 输出逐字对应（Rust 字段本为 snake_case，serde
   默认不重写——前端类型即其镜像，禁本地改名）。
   身份双源注记（R-2）：本面走 Rust identity.json。rest.ts 的 localStorage 身份为
   旧 TS 源——U-C-03 T2 已归一：Tauri 形态 apiFetch/ws 基址与 Authorization 均取
   本面（get_server_base/get_device_token），浏览器形态仍走旧源（demo 线专用）。 */
import { invoke } from "@tauri-apps/api/core";
import { emit, listen, type UnlistenFn } from "@tauri-apps/api/event";

export type { UnlistenFn };

/** Tauri 壳内判定：浏览器 dev/demo 无 invoke 桥，订阅与调用必须短路（demo 路径零改动）。 */
export function isTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

/** C-4 逐字：DeviceInfo{device_id, created} */
export interface DeviceInfo {
  device_id: string;
  created: boolean;
}

/** C-4 逐字：PresenceInfo{online, since_unix} */
export interface PresenceInfo {
  online: boolean;
  since_unix: number;
}

/** C-4 逐字：SessionInfo（镜像 server sessionResponse json tag 十字段） */
export interface SessionInfo {
  session_id: string;
  state: string;
  key_type: string;
  total_bytes: number;
  transferred_bytes: number;
  pause_reason: string | null;
  reject_reason: string | null;
  created_at: string;
  accepted_at: string | null;
  ended_at: string | null;
}

/** CmdError{code, message}（Rust Serialize 面镜像；code=契约码或本地态码） */
export interface CmdError {
  code: string;
  message: string;
}

/** C-1 注册链（Rust 内核）：已注册短路 created=false，零出站。 */
export function registerDevice(server: string): Promise<DeviceInfo> {
  return invoke<DeviceInfo>("register_device", { server });
}

/** presence 心跳循环启动（幂等：同 server 重入 resolve）。 */
export function presenceStart(server: string): Promise<void> {
  return invoke<void>("presence_start", { server });
}

/** 纯内存态读取（未启动 = online:false + since_unix:0）。 */
export function presenceStatus(): Promise<PresenceInfo> {
  return invoke<PresenceInfo>("presence_status");
}

/** 会话查询（Bearer 取自 identity.json 的 device_token）。 */
export function sessionGet(server: string, sessionId: string): Promise<SessionInfo> {
  return invoke<SessionInfo>("session_get", { server, sessionId });
}

/** 订阅 presence://status（Rust 壳 AppHandle 广播，payload = PresenceInfo）。 */
export function onPresenceStatus(handler: (p: PresenceInfo) => void): Promise<UnlistenFn> {
  return listen<PresenceInfo>("presence://status", (e) => handler(e.payload));
}

/* ---- U-C-03 T2（C-4/C-5）：发送命令面 + 身份/基址只读命令 + send-event 订阅 ---- */

/** 基址单源（C-4①）：Rust TAURI_DEFAULT_SERVER / env AEROFOLD_SERVER_URL 解析结果，
    覆盖逻辑在 Rust 侧单源，前端只读。AN-10 T2：解析链扩 override 档（override >
    env > 内置常量），取值口径不变。 */
export function getServerBase(): Promise<string> {
  return invoke<string>("get_server_base");
}

/** 生效基址+来源（AN-10 T2）：source ∈ override|env|default = 链上实际命中层，
    后端单源禁前端重推（ServerBaseInfo Rust 面逐字镜像）。设置页展示读面——
    get_server_base 返回 String 契约不动（rest/ws 数十消费点零涟漪）。 */
export interface ServerBaseInfo {
  base: string;
  source: string;
}

export function getServerBaseInfo(): Promise<ServerBaseInfo> {
  return invoke<ServerBaseInfo>("get_server_base_info");
}

/** 生效基址写/删双态（AN-10 T2，空串=删 override 恢复默认）；非法 URL reject
    INVALID_SERVER_URL（Rust 侧禁写盘，前端同闸预检双面一致）。 */
export function setServerBase(url: string): Promise<ServerBaseInfo> {
  return invoke<ServerBaseInfo>("set_server_base", { url });
}

/** 壳内身份 token（C-4②）：identity.json 既有读取面；未注册 reject（IDENTITY_MISSING
    面调用方自理，Rust 侧禁回退空 Bearer）。 */
export function getDeviceToken(): Promise<string> {
  return invoke<string>("get_device_token");
}

/* ---- 2026-09-28 hotfix（send-gating）：pair/prepare 门控预检 invoke 面 ---- */

/** receiver 三元组（server pair.go pairReceiverIdent json tag 逐字镜像）。 */
export interface PairReceiverIdent {
  device_id: string;
  name: string;
  platform: string;
}

/** PairPrepareResult（server pair.go pairPrepareResponse 六字段逐字；rest.ts
    PairPrepareResp 为其同形子集——浏览器线仍走 TS 面，壳内走本 invoke 面）。 */
export interface PairPrepareResult {
  receiver: PairReceiverIdent;
  online: boolean;
  last_seen_at: string | null;
  key_type: string;
  need_confirm: boolean;
  allowed: boolean;
}

/** pair/prepare 预检（Bearer 壳内身份 token，Rust reqwest 面）：密钥→对端解析唯一
    真值源。壳内 webview 跨源 + 服务端零 CORS 头 → apiFetch 确定性必挂（U-C-01 T9
    判例），门控轮询禁走 rest.ts 面；server 取值唯一源 get_server_base。 */
export function pairPrepare(server: string, key: string): Promise<PairPrepareResult> {
  return invoke<PairPrepareResult>("pair_prepare", { server, key });
}

/* ---- 2026-09-28 hotfix（发起链二段）：pair 发起 invoke 面 ----
   onSend 实际发起原走 rest.ts apiFetch——壳内 webview 跨源 + 服务端零 CORS 头确定性
   必挂（U-C-01 T9 判例，与门控一段同因），发起 POST /api/v1/pair 迁入壳内。 */

/** pair 发起清单项（SenderFile 收窄三键透传；abs_path 在档时 Rust 侧实测尺寸覆盖
    size 占位 0——store.ts「真实字节由 Rust 实测」纪律，服务端拒 size≤0）。 */
export interface PairFileIn {
  rel_path: string;
  size: number;
  abs_path?: string;
}

/** pair 发起两态（Rust PairStartOutcome kind 内部 tag 镜像；契约 §3.5。pending 亦带
    session_id——server pairPendingResponse 实文四键，UI 原 rest 行为两态同回填
    sessionId 不变）。 */
export type PairStartResult =
  | { kind: "session"; session_id: string }
  | {
      kind: "pending";
      session_id: string;
      expires_at: string;
      confirm_timeout_seconds: number;
    };

/** pair 发起（Idempotency-Key=uuid v4 每击新生成——幂等键防重放不防双击，每次点击
    新键合法；Bearer 壳内身份 token）。server 取值唯一源 get_server_base。 */
export function startPair(
  server: string,
  key: string,
  files: PairFileIn[],
): Promise<PairStartResult> {
  // files 为嵌套对象数组：Tauri 桥大小写映射只作用于顶层命令入参，嵌套键 serde
  // 直解 snake_case 原形，此处零变换直传
  return invoke<PairStartResult>("pair", { server, key, files });
}

/** WS 鉴权帧签名（U-C-03 T3，§9-2 裁定①）：Rust identity 私钥 ed25519 签
    "aerofold:device-auth:"+nonce（rest.rs 前缀单源，server ws.go:186 验签同串）；
    device_id 与壳内身份不符 reject IDENTITY_MISMATCH。ws.ts Tauri 分支消费。 */
export function signWsNonce(deviceId: string, nonce: string): Promise<string> {
  return invoke<string>("sign_ws_nonce", { deviceId, nonce });
}

/* ---- 2026-09-28 hotfix（五段）：GET relay-offer 兜底拉取 invoke 面 ---- */

/** relay-offer 载荷八字段（server relayoffer/service.go OfferPayload json tag 逐字；
    与 ws.ts 推送写入的 store.ts RelayOffer 同构——GET 响应与 connect.session_offer
    事件同形，C.12 口径）。 */
export interface RelayOfferInfo {
  session_id: string;
  sid: string;
  role: string;
  ticket: string;
  relay_urls: string[];
  stun_servers: string[];
  expires_at: string;
  rate_hint: number;
}

/** GET /api/v1/sessions/{id}/relay-offer 兜底拉取（Bearer 壳内身份 token；401 刷新
    重试恰一次在 Rust 侧）。WS 双推间歇丢失时 SendScreen onSend 轮询消费；pending 态
    409 SESSION_STATE_CONFLICT / 网络错由调用方静默续试，KEY_INVALID/SESSION_NOT_FOUND
    终止。server 取值唯一源 get_server_base。 */
export function fetchRelayOffer(server: string, sessionId: string): Promise<RelayOfferInfo> {
  return invoke<RelayOfferInfo>("fetch_relay_offer", { server, sessionId });
}

/** send_start 入参（C-4 逐字段；file_paths = 绝对路径，T3 onDragDropEvent 载荷供给；
    rate_hint 为 relay offer 的 rate_hint，null = 引擎默认。U-C-04 T4（C-5）增
    strict = 严格直连开关（SendBridge 触发时自 getSettings 读取）+ stun_servers =
    offer 逐字透传（strict 面消费，非严格不读）。T4 F 增 prefer_direct（C2 优先级表
    第二输入：strict=true 引擎侧忽略；(false,true)=优先直连失败回中继；(false,false)
    =纯中继；触发点自 getSettings 双键同读）。 */
export interface SendStartArgs {
  session_id: string;
  ticket: string;
  relay_urls: string[];
  sid: string;
  rate_hint: number | null;
  file_paths: string[];
  strict: boolean;
  prefer_direct: boolean;
  stun_servers: string[];
}

/** 组装发送会话（Rust 壳全包 manifest/镜像缓存/建连/run_send 全环）。 */
export function sendStart(args: SendStartArgs): Promise<void> {
  // Tauri 桥参数面默认 camelCase（同既有 sessionGet 的 sessionId 形态）——入参接口
  // 保持 snake_case 与 store RelayOffer 同形，大小写映射收口在本薄层
  return invoke<void>("send_start", {
    sessionId: args.session_id,
    ticket: args.ticket,
    relayUrls: args.relay_urls,
    sid: args.sid,
    rateHint: args.rate_hint,
    filePaths: args.file_paths,
    strict: args.strict,
    preferDirect: args.prefer_direct,
    stunServers: args.stun_servers,
  });
}

/** 取消运行中会话；返回是否确有会话被取消（幂等：无在册 false）。 */
export function sendCancel(sessionId: string): Promise<boolean> {
  return invoke<boolean>("send_cancel", { sessionId });
}

/** 会话发送状态三态（C-4 触发闸幂等判据：idle|running|done）。 */
export function sendStatus(sessionId: string): Promise<"idle" | "running" | "done"> {
  return invoke<"idle" | "running" | "done">("send_status", { sessionId });
}

/* ---- RB-02 C3：发送会话 file_paths 持久化读面（跨重启续传数据源）---- */

/** 跨重启取某会话持久化 file_paths（缺档/空 = null——同 lastSendPaths null 判例）；
    读档失败恒成功（容错内卷 settings 域，Rust 侧禁阻断）。GC-A7 副本丢失臂：在档但
    任一源文件缺失 → 拒绝 code "SourceLost"（禁静默吞；调用方标该会话不可续传+提示
    重选——SenderHistoryScreen/autoResume 双消费点）。 */
export function sendSessionPaths(sessionId: string): Promise<string[] | null> {
  return invoke<string[] | null>("send_session_paths", { sessionId });
}

/** 持久化条目清单（[session_id, updated_at_unix][] 二元组数组，时间倒序）；
    SenderHistoryScreen「继续发送」渲染门控消费。恒成功。 */
export function sendSessionList(): Promise<[string, number][]> {
  return invoke<[string, number][]>("send_session_list");
}

/** send-event 载荷（C-3 SafePayload 镜像 + C-5 上报失败收口；G4：永不含完整
    session_id/ticket/绝对路径/token）。 */
export type SendEventPayload =
  | { type: "session-started"; files: number; total_bytes: number }
  | {
      type: "chunk-confirmed";
      file_id: number;
      chunk_index: number;
      acked_in_file: number;
      total_in_file: number;
    }
  | { type: "file-done"; file_id: number }
  | {
      type: "retrying";
      file_id: number;
      chunk_index: number;
      attempt: number;
      delay_ms: number;
    }
  | { type: "resumed"; skipped_chunks: number }
  | { type: "served-from-cache"; file_id: number; chunk_index: number }
  | { type: "protocol-note"; note: string }
  | { type: "terminal-cleaned"; kept_state: boolean }
  | {
      type: "send-report";
      result: "ok";
      files: number;
      chunks_confirmed: number;
      bytes_confirmed: number;
      retransmits: number;
      from_cache: number;
      events_dropped: number;
    }
  | { type: "send-report"; result: "error"; error_code: string }
  | { type: "usage-report-failed"; session_short: string }
  | { type: "direct-fallback"; reason: string }
  | {
      type: "path-established";
      path: "direct" | "relay";
      outcome: "confirmed" | "partial" | "none";
      punch_ms: number | null;
      fpx_ms: number | null;
      punch_timeouts: number;
      reason: string | null;
    };

/** 订阅 send-event（Rust 壳 SendEvent 桥；终态 send-report 与 usage-report-failed
    同名事件，T3 状态机消费）。 */
export function onSendEvent(handler: (p: SendEventPayload) => void): Promise<UnlistenFn> {
  return listen<SendEventPayload>("send-event", (e) => handler(e.payload));
}

/* ---- U-C-04 T1（C-1）设置读写面 + U-R-03 T4（C-5/F5）接收目录/TTL 扩容 ---- */

/** Settings（C-1 逐字：Rust serde snake_case 镜像，禁本地改名）。U-R-03 T4 增两
    Option 字段（Rust Option → TS null；#[serde(default)] 存档缺字段亦读出 null）。
    U-P-03 T1 增 autostart（同 Option 镜像；真源=OS 自启注册项，本字段=设置屏回读
    镜像）。RB-02 C 增 auto_resume（FR-6.15 默认 true，serde default fn 单源）。
    T3 增 prefer_direct（C2：bool 非镜像 null——缺字段 serde default-fn 补 true，
    Ruling-5 默认能走就走）。
    写面裁定（F5+RB-02 F7）：set_settings 改对象形 patch——只传要改的字段，Rust 侧
    load-modify-save 且 None 不覆写；recv_dir/key_ttl_minutes 走独立命令
    （getRecvDir/setRecvDir/setKeyTtl）；autostart 走 toggleAutostart（OS 注册项+镜像
    同一命令内同步）。 */
export interface Settings {
  strict_direct: boolean;
  prefer_direct: boolean;
  recv_dir: string | null;
  key_ttl_minutes: number | null;
  autostart: boolean | null;
  auto_resume: boolean;
}

/** 读设置（恒成功：壳内缺失/损坏静默回退 Default，容错语义见 Rust settings.rs）。 */
export function getSettings(): Promise<Settings> {
  return invoke<Settings>("get_settings");
}

/** 写设置 patch（RB-02 F7 对象形）：只传要覆写的键（Rust 侧 None 不覆写——翻
    auto_resume 不碰 strict_direct）；写失败 reject（禁假成功）。T3/C2 增 prefer_direct
    （三选控件每次双键写入 strict_direct+prefer_direct，见 SettingsScreen/MobileSettingsScreen）。 */
export function setSettings(patch: {
  strict_direct?: boolean;
  auto_resume?: boolean;
  prefer_direct?: boolean;
}): Promise<Settings> {
  return invoke<Settings>("set_settings", {
    strictDirect: patch.strict_direct,
    autoResume: patch.auto_resume,
    preferDirect: patch.prefer_direct,
  });
}

/** 生效接收目录（T4/C-5）：优先级链 env AEROFOLD_RECV_DIR > settings.recv_dir >
    默认 %USERPROFILE%\Downloads\AeroFold（Rust 侧单源解析）；惰性 create_dir_all
    （幂等），返回绝对路径字符串。 */
export function getRecvDir(): Promise<string> {
  return invoke<string>("get_recv_dir");
}

/** 接收目录持久化（T4/C-5）：dialog open({directory:true}) 所选路径；Rust 侧校验
    存在且目录（RECV_DIR_MISSING/RECV_DIR_NOT_DIR reject 面）。 */
export function setRecvDir(path: string): Promise<Settings> {
  return invoke<Settings>("set_recv_dir", { path });
}

/** 临时密钥 TTL 分钟档持久化（T4/C-5）：[1,60] 分钟域（server create 校验面
    60–3600s 换算；Rust 侧防御钳制，UI 下拉只出合法档）。 */
export function setKeyTtl(minutes: number): Promise<Settings> {
  return invoke<Settings>("set_key_ttl", { minutes });
}

/** 开机自启翻转（U-P-03 T1）：OS 自启注册项 enable/disable + settings.autostart
    镜像同令同步（真源=OS 注册项，先注册后落镜像）；失败 reject（CmdError 面），
    调用方不回滚 UI（同 setSettings 判例）。 */
export function toggleAutostart(enabled: boolean): Promise<void> {
  return invoke<void>("toggle_autostart", { enabled });
}

/** TS 平台探测单源（AN-06 裁定 C/CTR-A5）：壳命令 is_mobile 唯一真源；
    移动端隐藏桌面专属面（autostart 开关/目录选择等），禁各屏自行发明探测。 */
export function isMobile(): Promise<boolean> {
  return invoke<boolean>("is_mobile");
}

/** AN-06 T3（CTR-A5）：POST_NOTIFICATIONS 运行时请求（app 命令代理免 ACL——T7② 修；
    首传前壳自动请求一次 + 设置页重试）。granted=结果观测；拒绝→降级无通知 FGS 不
    阻断传输。 */
export function requestNotifPermission(): Promise<boolean> {
  return invoke<boolean>("notif_permission_request");
}

/* ---- U-C-04 T2（C-4）：WS connect.candidates 帧 → Rust 候选缓冲转发 ---- */

/** 对端候选帧转发（punch_peer_candidates 落 strict_direct pending 表/mpsc 双结构）。
    仅 Tauri 形态可调（浏览器无 invoke 桥，ws.ts dispatch 侧 isTauri 短路）；
    candidates 为 server connect.candidates 载荷 kept 原文（四键数组），形状校验在
    Rust 侧（服务端 shape 闸同口径），TS 零变换直传。 */
export function punchPeerCandidates(sessionId: string, candidates: unknown): Promise<void> {
  return invoke<void>("punch_peer_candidates", { sessionId, candidates });
}

/* ---- U-R-02 T1（C-2/C-4）：接收应答命令面 + recv-event 订阅 ---- */

/** answer_start 入参（C-2 逐字段）：guest 侧 acceptSession 后起跑；rate_hint 为
    relay offer 的 rate_hint，null = 引擎默认；strict = 严格直连开关（弹窗 accept
    时自 getSettings 读取）+ stun_servers = offer 逐字透传（strict 面消费）。T4 F 增
    prefer_direct（C2 优先级表第二输入，SendStartArgs 注释同源）。 */
export interface AnswerStartArgs {
  session_id: string;
  ticket: string;
  relay_urls: string[];
  sid: string;
  rate_hint: number | null;
  strict: boolean;
  prefer_direct: boolean;
  stun_servers: string[];
}

/** 组装接收应答会话（Rust 壳全包建连/strict 七步流/run_recv 全环；recv_root 壳内
    三分支派生，前端零路径面）。 */
export function answerStart(args: AnswerStartArgs): Promise<void> {
  // Tauri 桥参数面默认 camelCase（sendStart 同判例）——入参接口保持 snake_case 与
  // store offer 同形，大小写映射收口在本薄层
  return invoke<void>("answer_start", {
    sessionId: args.session_id,
    ticket: args.ticket,
    relayUrls: args.relay_urls,
    sid: args.sid,
    rateHint: args.rate_hint,
    strict: args.strict,
    preferDirect: args.prefer_direct,
    stunServers: args.stun_servers,
  });
}

/** 取消运行中接收会话；返回是否确有会话被取消（幂等：无在册 false）。 */
export function answerCancel(sessionId: string): Promise<boolean> {
  return invoke<boolean>("answer_cancel", { sessionId });
}

/** 探针接收计数（U-R-02 T2，C-4）：C7 Layer B 应答面本会话已回 ACK 数（punch 帧
    1:1 回显）；无会话/未登记 0，会话终态后仍可查终值。 */
export function probeCounts(sessionId: string): Promise<number> {
  return invoke<number>("probe_counts", { sessionId });
}

/** recv-event 载荷（C-2/F8 RecvSafePayload 镜像；映射表同源逐字——Rust 侧改表必
    同步此处。G4：永不含完整 session_id/ticket/绝对路径/token）。 */
export type RecvEventPayload =
  | { type: "session-started"; files: number; total_bytes: number }
  | {
      type: "file-progress";
      file_id: number;
      acked_in_file: number;
      total_in_file: number;
    }
  | { type: "file-verified"; file_id: number }
  | { type: "protocol-note"; note: string }
  | { type: "session-done"; files_verified: number; bytes_total: number }
  | { type: "recv-report"; result: "ok"; files_verified: number; bytes_total: number }
  | { type: "recv-report"; result: "error"; error_code: string }
  | { type: "direct-fallback"; reason: string }
  | {
      type: "path-established";
      path: "direct" | "relay";
      outcome: "confirmed" | "partial" | "none";
      punch_ms: number | null;
      fpx_ms: number | null;
      punch_timeouts: number;
      reason: string | null;
    };

/** 订阅 recv-event（Rust 壳 RecvEvent 桥；终态 recv-report 同名事件，T3 状态机消费）。 */
export function onRecvEvent(handler: (p: RecvEventPayload) => void): Promise<UnlistenFn> {
  return listen<RecvEventPayload>("recv-event", (e) => handler(e.payload));
}

/* ---- U-R-03 T3（C-4）：临时密钥卡事件/命令面 + 打开接收目录 ---- */

/** key-rotated 载荷（keyring.rs RotatedPayload 逐字镜像；FR-3.6 展示三面）。
    G4：plaintext 只随事件与壳内内存缓存走——禁入 store 长驻/日志/磁盘，消费方
    仅限密钥卡组件态。 */
export interface KeyRotatedPayload {
  plaintext: string;
  prefix: string;
  expires_at: string;
}

/** 订阅 key-rotated（后台轮换与 key_rotate_now 手动刷新共用同一事件面）。 */
export function onKeyRotated(handler: (p: KeyRotatedPayload) => void): Promise<UnlistenFn> {
  return listen<KeyRotatedPayload>("key-rotated", (e) => handler(e.payload));
}

/** 手动刷新（FR-3.6c）：rotate immediate=true（旧钥即刻 revoked）；成功面经
    key-rotated 事件回填密钥卡，返回值（KeyState 无明文——serde skip）此处不消费。 */
export function keyRotateNow(): Promise<void> {
  return invoke<void>("key_rotate_now");
}

/** 复制当前密钥（FR-3.3）：明文内存缓存读取（G4 唯一出口）；无钥/未轮换 null，
    调用方按「密钥未就绪」呈现。 */
export function keyCopyCurrent(): Promise<string | null> {
  return invoke<string | null>("key_copy_current");
}

/* ---- 2026-09-28 hotfix（七段 B）：接收端固定密钥槽位/生成 invoke 面 ---- */

/** 固定密钥槽位投影（server keys.go keyListItem 实文七字段子集；契约文档 §3.3 载有
    last_used_at 但 server 实文无此字段（keys.go:104-112）——不伪造，UI「最近使用」
    列恒 —）。state = server 现算派生态五值：active|grace|expired|used|revoked。 */
export interface KeySlotInfo {
  key_id: string;
  type: string;
  prefix: string;
  state: string;
  created_at: string;
  expires_at: string;
}

/** GET /api/v1/receive/keys?limit=200 列表（Bearer 壳内身份 token；401 死 token 由
    Rust authed 统一层重签自愈）。全 type 投影返回，fixed 过滤在 UI（temp 钥归临时卡）。 */
export function keysList(server: string): Promise<KeySlotInfo[]> {
  return invoke<KeySlotInfo[]>("keys_list", { server });
}

/** keys_create_fixed 响应（server keyCreateResponse 五字段逐字，keys.go:35-41）；
    plaintext 一次性回显——G3：只随本响应走 UI 一次性展示（复制后关闭即弃），禁入
    store/日志/磁盘。expires_at 恒 NeverExpires 哨兵 9999-12-31T23:59:59Z（fixed 不过期）。 */
export interface KeyCreateFixedResult {
  key_id: string;
  type: string;
  prefix: string;
  plaintext: string;
  expires_at: string;
}

/** 生成固定密钥（POST /api/v1/receive/keys body 恰 {"type":"fixed"}——fixed 带
    ttl_seconds 即 400；槽位满 409 KEY_SLOT_LIMIT_REACHED，上限 5，codec.go:22）。
    成功后明文仅此一次，调用方必须一次性展示。 */
export function keysCreateFixed(server: string): Promise<KeyCreateFixedResult> {
  return invoke<KeyCreateFixedResult>("keys_create_fixed", { server });
}

/** 打开接收目录（F9）：壳内 explorer 拉起（windows 面）；目录缺失/非目录 reject
    RECV_DIR_MISSING/RECV_DIR_NOT_DIR。T4 前目录源 = recv 根默认解析（T4 换 settings）。 */
export function openRecvDir(): Promise<void> {
  return invoke<void>("open_recv_dir");
}

/* ---- 2026-09-28 hotfix（十段）：WS 鉴权帧 + 白名单卡 + accept/reject invoke 面 ----
   同因清场（U-C-01 T9 判例）：ws.ts tauriAuthFrame / AllowlistCardLive /
   AwaitingConsentDialog 真路径原走 rest.ts apiFetch——壳内 webview 对公网 base 跨源
   + 服务端零 CORS 头确定性必挂；前者是「TS WS 永不鉴权 → pair.request/
   connect.session_offer 全收不到」的弹窗链根因，后两者是弹窗复活后必踩的接受链。 */

/** WS 鉴权帧三键（server httpapi/ws.go wsAuthFrame 扁平实形逐字；ws.ts Tauri 分支
    消费——原 tauriAuthFrame 的 registerDevice+apiFetch challenge+sign_ws_nonce 三步
    收编为此单命令，identity/challenge/签名全 Rust 侧）。未注册 reject
    IDENTITY_MISSING——未注册用户应走引导，错误冒泡 ws.ts 既有 onerror 链。 */
export function wsAuthFrame(): Promise<{
  device_id: string;
  nonce: string;
  signature: string;
}> {
  return invoke("ws_auth_frame");
}

/** 白名单条目（server allowlist.go allowlistEntry 四 json tag 逐字镜像；
    last_delivered_at 无投递 null——禁伪造）。 */
export interface AllowlistEntryInfo {
  sender_device_id: string;
  fingerprint: string;
  created_at: string;
  last_delivered_at: string | null;
}

/** GET /api/v1/allowlist（keyset 分页，cursor 空串 = 首页；limit 缺省 50 服务端单源；
    401 自愈在 Rust authed 统一层）。 */
export function allowlistList(
  server: string,
  cursor: string,
): Promise<{ entries: AllowlistEntryInfo[]; cursor: string }> {
  return invoke("allowlist_list", { server, cursor });
}

/** POST /api/v1/allowlist（body {sender_device_id, public_key_fingerprint} → 201；
    400 VALIDATION_FAILED 信封透传——表单先行校验的防绕行第二道）。 */
export function allowlistAdd(
  server: string,
  senderDeviceId: string,
  fingerprint: string,
): Promise<void> {
  return invoke<void>("allowlist_add", { server, senderDeviceId, fingerprint });
}

/** DELETE /api/v1/allowlist/{senderDeviceId}（幂等 200，无 404 面）。 */
export function allowlistDelete(server: string, senderDeviceId: string): Promise<void> {
  return invoke<void>("allowlist_delete", { server, senderDeviceId });
}

/** POST /api/v1/sessions/{id}/accept（无业务 body；409 SESSION_STATE_CONFLICT 透传
    ——弹窗 Fix-1 闸据 code 判「已 accepted，重试续走 offer 链」）。 */
export function sessionAccept(server: string, sessionId: string): Promise<void> {
  return invoke<void>("session_accept", { server, sessionId });
}

/** POST /api/v1/sessions/{id}/reject（body {reason}，非空 ≤256 契约 §3.6）。 */
export function sessionReject(server: string, sessionId: string, reason: string): Promise<void> {
  return invoke<void>("session_reject", { server, sessionId, reason });
}

/** 会话完成上报（UR-05）：收端 session-done 时调用；幂等面在服务端。 */
export function sessionComplete(
  server: string,
  sessionId: string,
  transferredBytes: number,
): Promise<unknown> {
  return invoke<unknown>("session_complete", {
    server,
    sessionId,
    transferredBytes,
  });
}

/* ---- 2026-09-28 hotfix（十一段）：诊断文件日志 invoke 面 ----
   弹窗链五轮热修后仍间歇不通，埋点统一经 diag_trace 落盘壳内文件
   （%LOCALAPPDATA%/com.aerofold.app/aerofold-debug.log）。G4/G3 红线：msg 由调用方
   构造，凭据（ticket/token/nonce/signature）与 payload 禁入——只记类型名/短码/sid
   前 8；fire-and-forget（不 await 不冒泡），诊断通道自身失败静默。 */

/** diag_trace 落盘（浏览器 demo 线无 invoke 桥，isTauri 短路——ws/dialog 埋点两侧共用）。 */
export function diagTrace(msg: string): void {
  if (!isTauri()) return;
  void invoke("diag_trace", { msg }).catch(() => {});
}

/* ---- UR-02：历史双屏 invoke 面 ---- */

/** 契约 §3.8 逐字：HistoryItem 11 字段（Rust HistoryItem 镜像） */
export interface HistoryItem {
  session_id: string;
  role: "sender" | "receiver";
  peer_device_id: string;
  key_type: string;
  state: string;
  path_type: string | null;
  total_bytes: number;
  transferred_bytes: number;
  created_at: string;
  accepted_at: string | null;
  ended_at: string | null;
}

/** 契约 §3.8 信封（next_cursor 无更多页为 null） */
export interface HistoryPage {
  items: HistoryItem[];
  next_cursor: string | null;
}

/** 历史分页查询（cursor 原始值透传，编码单点在 Rust core 内）。 */
export function getHistory(
  server: string,
  cursor?: string | null,
  limit?: number,
): Promise<HistoryPage> {
  return invoke<HistoryPage>("history_list", {
    server,
    cursor: cursor ?? null,
    limit: limit ?? null,
  });
}

/** invoke reject 形状归一（非 CmdError 形状——如漏注册的字符串——兜底 UNKNOWN）。
    批 0 T2（C-13）：归一消费类型含可选 retry_after_seconds（仅 Rust CmdError 携带
    且为 number 时透传，否则省略——键缺席即「无间隔」，429 展示面消费）。 */
export type CmdErrorInfo = {
  code: string;
  message: string;
  retry_after_seconds?: number;
};

export function toCmdError(e: unknown): CmdErrorInfo {
  if (e && typeof e === "object" && "code" in e && "message" in e) {
    const base = e as { code: string; message: string; retry_after_seconds?: unknown };
    // C-13 逐字：入参对象含该键且为 number 时携带，否则省略（防 string 等噪声入 TS 面）
    return typeof base.retry_after_seconds === "number"
      ? { code: base.code, message: base.message, retry_after_seconds: base.retry_after_seconds }
      : { code: base.code, message: base.message };
  }
  return { code: "UNKNOWN", message: String(e) };
}

/* ---- UR-03 T1（D2）：本机 device_id 只读快照 ---- */

/** 本机 device_id 只读快照（未注册 = null；不触发注册副作用）。 */
export function deviceIdGet(): Promise<string | null> {
  return invoke<string | null>("device_id_get");
}

/* ---- UR-04 T1：托盘闪烁投影 ---- */

/** 托盘闪烁投影（UR-04 T1）：pair.request 在案时置位；失焦判定在 Rust 侧。 */
export function pendingFlashSet(active: boolean): Promise<void> {
  return invoke<void>("pending_flash_set", { active });
}

/* ---- UC-04 A 档 T2（C2/C1）：待续收枚举 + resume-state 上报 ---- */

/** 待续收单文件（Rust PendingRecvFileState 同形镜像；serde camelCase 桥面；
    bitmapRanges = (idx, crc) 数组对原样透传，禁合并）。 */
export interface PendingRecvFile {
  fileId: number;
  name: string;
  size: number;
  contiguousOffset: number;
  bitmapRanges: [number, number][];
  verifiedOk: boolean;
}

/** 待续收单会话（Rust PendingRecvSession 同形镜像；磁盘残留 ∧ 服务端 paused 双条件）。 */
export interface PendingRecvSession {
  sessionId: string;
  files: PendingRecvFile[];
}

/** 磁盘残留待续收会话列表（recv root 枚举 + 逐会话 session_get paused 过滤全在
    Rust 侧；server 取 server_base 单源，前端零入参）。 */
export function pendingRecvList(): Promise<PendingRecvSession[]> {
  return invoke<PendingRecvSession[]>("pending_recv_list");
}

/** resume_state 入参（snake_case 形参面——PendingRecvFile 同构，调用方直接回传
    pendingRecvList 的行；桥面映射收口在本薄层）。 */
export interface ResumeStateFileIn {
  file_id: number;
  name: string;
  size: number;
  contiguous_offset: number;
  bitmap_ranges: [number, number][];
  verified_ok: boolean;
}

/** 逐文件上报续传进度（Rust 侧串行 POST /api/v1/sessions/{id}/resume-state ×N；
    任一失败 reject 带「第 N 个文件」+ 服务端错误原文）。 */
export function resumeState(sessionId: string, files: ResumeStateFileIn[]): Promise<void> {
  // 桥映射：顶层参 camelCase（answerStart 同判例）；嵌套对象 serde 直解，逐字段
  // snake→camel（file_id u8 → 桥面 number 原样，Rust 侧 to_string 出 wire）
  return invoke<void>("resume_state", {
    sessionId,
    files: files.map((f) => ({
      fileId: f.file_id,
      name: f.name,
      size: f.size,
      contiguousOffset: f.contiguous_offset,
      bitmapRanges: f.bitmap_ranges,
      verifiedOk: f.verified_ok,
    })),
  });
}

/* ---- 批 0 T1（C-1/C-10）：发送页文件大小 stat 回填 ---- */

/** 单文件 stat 结果（Rust FileStat 镜像；size=null 表 stat 失败——调用方过滤后回填）。 */
export interface FileStat {
  path: string;
  size: number | null;
}

/** 逐路径 stat（Rust 侧 std::fs::metadata 纯同步，顺序与输入一致，恒成功面——单路径
    失败折为 size=null）。SendScreen dialog/drop 双站点回填消费。 */
export function fileStats(paths: string[]): Promise<FileStat[]> {
  return invoke<FileStat[]>("file_stats", { paths });
}

/* ---- AN-06 T2（CTR-A2）：选件解析双臂（桌面 identity 直通/Android picked 副本）---- */

/** 选件解析结果（CTR-A2 逐字三键+uri，snake 键禁本地改名；cached_path = 后续
    file_stats/start_send/send_sessions 消费的本地路径——桌面=原路径，Android=
    picked/ 副本路径（FR-11.3）；size=null 语义同 FileStat 禁伪造数值）。 */
export interface PickedFile {
  uri: string;
  display_name: string;
  size: number | null;
  cached_path: string;
}

/** 选件解析（CTR-A2）：dialog/drop 选中 URI → 本地路径+展示名+size。桌面 identity
    直通（cached_path=原路径，用户原件不动）；Android 拷贝臂（SAF URI →
    {app_data_dir}/picked/{uri-hash8}-{sanitized-name} 副本）。任一 uri 失败整批拒绝
    （C-4 判例）。 */
export function resolveSendFiles(uris: string[]): Promise<PickedFile[]> {
  return invoke<PickedFile[]>("resolve_send_files", { uris });
}

/* ---- 批 0 T4（C-7/C-10）：待命页暂停接收卡 GET/PATCH /me invoke 面 ---- */

/** MeInfo（C-7 逐字：镜像 server me.go meResponse 五键，snake 键禁本地改名；
    GET 与 PATCH /me 的 200 同形——PATCH 端点 RETURNING 全形状）。 */
export interface MeInfo {
  device_id: string;
  name: string;
  platform: string;
  receiving_paused: boolean;
  created_at: string;
}

/** GET /api/v1/devices/me（server 取 server_base 单源；401 自愈在 Rust authed 统一层）。 */
export function getMe(): Promise<MeInfo> {
  return invoke<MeInfo>("get_me");
}

/* ---- PC-02 C7（UI-17 解封）：链路体检命令面 + 进度事件订阅 + 取消 emit ----
   DTO 逐键镜像 src-tauri/src/checkup.rs 报告族（serde snake_case 平铺零改写，禁本地
   改名）；G3：壳侧已结构性封口 sid/ticket 面（checkup.rs tests 安全断言），本面零新增
   标识字段。reachable 三态语义：null=undetermined（未公告/预算耗尽，归因区分按
   layer_b.budget_exhausted）；relay_loop=null=对照腿缺席（直连两腿仍在）。 */

/** 单桶每秒采样（Layer C 引擎 30 格=30s 上界不足补零；UI 桶聚合口径在 lib/checkup.ts）。 */
export interface CheckupBucketedDto {
  per_second: number[];
  bytes_total: number;
}

/** Layer B 单候选结果。punch_time_ms 为纯预测值（引擎 doc 钉：禁作建链承诺）。 */
export interface CheckupCandResultDto {
  addr: string;
  reachable: boolean | null;
  rtt_ms: number | null;
  punch_time_ms: number | null;
}

/** Layer A 本机网络画像（nat_type = 壳侧小写 snake 单源字符串）。 */
export interface CheckupLayerADto {
  ipv4_private: string[];
  ipv6_gua: string[];
  mtu: number | null;
  default_route: string | null;
  udp_outbound: boolean;
  signaling_rtt_ms: number | null;
  nat_type: string;
  cgnat: boolean;
  multi_nat_heuristic: boolean | null;
}

export interface CheckupLayerBDto {
  results: CheckupCandResultDto[];
  budget_exhausted: boolean;
}

/** Layer C 双向+环回（fast 档/直连两腿败 → layer_c=null 诚实缺席）。 */
export interface CheckupLayerCDto {
  send_to_recv: CheckupBucketedDto;
  recv_to_send: CheckupBucketedDto;
  relay_loop: CheckupBucketedDto | null;
  probe_selfharm_note: boolean;
}

export interface CheckupMetaDto {
  started_ms: number;
  duration_ms: number;
  tier: string;
  bytes_up_est: number;
  bytes_down_est: number;
}

export interface CheckupReportDto {
  layer_a: CheckupLayerADto;
  layer_b: CheckupLayerBDto;
  layer_c: CheckupLayerCDto | null;
  meta: CheckupMetaDto;
}

/** checkup-progress 载荷（壳 checkup.rs ProgressLayer/ProgressState serde 值域逐字：
    layer 大写单字母 × state 四态小写；Failed=壳侧 Err 补发专有）。 */
export type CheckupProgressPayload = {
  layer: "A" | "B" | "C";
  state: "running" | "ok" | "degraded" | "failed";
};

/** CostHint{metered, known}（契约逐字）：蜂窝 unknown → (true,false) 诚实未知；
    API 不可用降级=恒 (true,true) 确认计量。 */
export interface CostHint {
  metered: boolean;
  known: boolean;
}

/** 体检运行（session_id 空 = Layer A-only 设置页腿——壳 C6⑦ 语义单源；
    sessionId 顶层参 camelCase 映射，sendStart 同判例）。 */
export function checkupRun(sessionId: string, deep: boolean): Promise<CheckupReportDto> {
  return invoke<CheckupReportDto>("checkup_run", { sessionId, deep });
}

/** path profile 先验在档（30min TTL+出口 IP 变更失效在壳内判定；true=发送页可选路先验）。 */
export function checkupProfileValid(): Promise<boolean> {
  return invoke<boolean>("checkup_profile_valid");
}

/** 网络计量提示（恒成功：降级在值域内表达，见 CostHint 注）。 */
export function networkCostHint(): Promise<CostHint> {
  return invoke<CostHint>("network_cost_hint");
}

/** 订阅 checkup-progress（壳 AppHandle 广播；CheckupScreen 与设置页 Layer A 自检
    多播并存——onRecvEvent 同判例）。 */
export function onCheckupProgress(
  handler: (p: CheckupProgressPayload) => void,
): Promise<UnlistenFn> {
  return listen<CheckupProgressPayload>("checkup-progress", (e) => handler(e.payload));
}

/** 取消运行中体检（壳 listen checkup-cancel → CancellationToken.cancel，单槽幂等：
    无在册 run 为静默 no-op）。方向与仓内先例相反（前端 emit/壳 listen），壳侧
    register_cancel_listener 为框架正典注册面。 */
export function checkupCancel(): Promise<void> {
  return emit("checkup-cancel");
}

/** PATCH /api/v1/devices/me body 恒恰 {"receiving_paused":<bool>}——单键禁捎带 name
    （me.go patchMeHandler 未知字段/两字段全缺 → 400 VALIDATION_FAILED 面）。 */
export function meSetReceivingPaused(paused: boolean): Promise<MeInfo> {
  return invoke<MeInfo>("me_set_receiving_paused", { paused });
}
