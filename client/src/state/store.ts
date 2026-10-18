import { create } from "zustand";

/* 双端角色模型（frontend-handoff §1 / UR-03 D8 收敛两值）：同一套 UI 按角色裁剪导航。 */
export type EndId = "sender" | "receiver";

export type ViewId =
  | "send"
  | "transfer"
  | "checkup"
  | "send-history"
  | "send-settings"
  | "standby"
  // UC-01 恢复（UR-03 曾删；收件箱真化重建）
  | "inbox"
  | "recv-history"
  | "recv-settings"
  // AN-08 T2（C5）：移动三员——更多枢纽 + 双端合段历史/设置；仅底导航可达
  //（>720px 断点外底导航隐藏，桌面不可达，GC3 口径）
  | "more"
  | "m-history"
  | "m-settings";

const END_DEFAULT_VIEW: Record<EndId, ViewId> = {
  sender: "send",
  receiver: "standby",
};

interface AppState {
  end: EndId;
  view: ViewId;
  // 批 0 T3（C-6）：本机设备 ID——Onboarding 注册成功后回写，SideInfo 订阅消费；
  // null = 未注册（浏览器 demo 线无人回写，恒 null 零回归）
  deviceId: string | null;
  setDeviceId: (id: string | null) => void;
  setEnd: (end: EndId) => void;
  setView: (view: ViewId) => void;
  // AN-08 T2（C4）：底导航统一入口——端异先 setEnd 再 setView（setEnd 无条件重置 view，
  // 只调 setEnd 会丢目标视图）；体内含 viaShare 清除臂（C13，T6 置位序钉死先 navGo 后置位）
  navGo: (end: EndId, view: ViewId) => void;
}

export const useAppStore = create<AppState>((set, get) => ({
  end: "sender",
  view: "send",
  deviceId: null,
  setEnd: (end) => set({ end, view: END_DEFAULT_VIEW[end] }),
  setView: (view) => set({ view }),
  setDeviceId: (deviceId) => set({ deviceId }),
  navGo: (end, view) => {
    // 端异先走 setEnd 语义（含默认视图重置）再补 setView 收敛到目标视图，顺序不可反
    if (get().end !== end) set({ end, view: END_DEFAULT_VIEW[end] });
    set({ view });
    // C13 清除臂：useSenderStore 声明在本文件后部，此处运行期（点击时）才触达，无 TDZ 问题
    useSenderStore.getState().setViaShare(false);
  },
}));

/* ---- sessionStore（U-UI-03 状态机消费面；schema 按 plan 契约矩阵） ---- */

export type SessionPhase =
  | "idle"
  | "pending"
  | "connecting"
  | "relay_verifying"
  | "awaiting_consent"
  | "transferring"
  | "paused"
  | "completed"
  | "rejected"
  | "failed"
  | "expired";

export interface Progress {
  bytes_sent: number;
  total_bytes: number;
}

export interface PrevPoint {
  bytes_sent: number;
  ts: number;
}

export interface AwaitingConsent {
  relay_region: string;
  measured_mbps: number;
}

export interface NarrativeStep {
  stage: string;
  outcome: string;
  detail: string;
}

export interface Narrative {
  steps: NarrativeStep[];
  eta_seconds: number;
}

/* relay-offer 载荷（真服务端 connect.session_offer 事件与 GET relay-offer 响应同形）：
   八字段 json tag 逐字 = server/internal/relayoffer/service.go OfferPayload 实文
   （C.12 口径），ws.ts 解析后写入 relayOffer 位，供 T8b consent 弹窗/降级确认 UI 消费。 */
export interface RelayOffer {
  session_id: string;
  sid: string;
  role: string;
  ticket: string;
  relay_urls: string[];
  stun_servers: string[];
  expires_at: string; // RFC3339
  rate_hint: number;
}

/* pair.request 载荷（U-R-02 T3，C-4/F1 重钉）：六字段 json tag 逐字 =
   server/internal/httpapi/pair.go pairRequestEvent/wsSenderFull/wsFileFull 实文
   （temp 密钥需确认链的接收端开窗源）。ws.ts 解析写入 incomingRequest 位，
   AwaitingConsentDialog 消费；mock 线不发该事件，恒 null 零回归。 */
export interface PairRequestPayload {
  session_id: string;
  sender: { device_id: string; name: string; platform: string };
  ip: string;
  files: Array<{ rel_path: string; size: number; hash: string }>;
  total_bytes: number;
}

/* 接收进度位（U-R-02 T3，F10 落点）：recv-event 引擎事件的 UI 聚合——file-progress
   刷分片计数、file-verified 累计已校验文件、session-done 置 done。非 null 即接收
   会话活跃（SessionCard 接收卡判据，发送线恒 null 零回归）。 */
export interface RecvProgress {
  file_id: number;
  acked_in_file: number;
  total_in_file: number;
  files_verified: number;
  done: boolean;
  // 接收总字节（终审 Fix-4）：session-done 事件落档（App.tsx RecvBridge），接收卡
  // completed 字节面唯一 recv 源——send 线 progress 对接收线恒 0（0B 卡根因）；
  // 0=引擎无源，UI 隐藏字节数（禁伪造 0B）
  bytes_total: number;
  // 会话清单总字节先验（AN-11 T3）：session-started 载荷 total_bytes 落档（bytes_total
  // 语义不动——终值校正面独占），计量切换弹窗「预估剩余流量」唯一 recv 源；渲染零消费
  total_bytes_hint: number;
  // 单文件粒度位（U-R-03 T4，C-6/F14）：file_id → 该文件分片计数+校验态；分片字段名
  // 逐字对齐 recv_answer.rs file-progress 载荷（acked_in_file/total_in_file）。
  // SessionCard 每文件行与总进度（Σ 分片占比）唯一数据源；载荷无文件名/字节面（G4），
  // 行键 = file_id
  files: Record<number, { acked_in_file: number; total_in_file: number; verified: boolean }>;
}

/* LAN 路径观测（K8）：path-established 帧的 UI 消费面。字段映射逐字（K7→K8）：
   punch_ms→punchMs / fpx_ms→fpxMs / punch_timeouts→punchTimeouts，path/outcome/reason
   原名直传，null 原样传 null。清除点=会话发起触发位（App.tsx sendStart 闸 invoke 前 /
   AwaitingConsentDialog accept→answerStart 链，S1 裁定）——session-started 与终态臂均
   不清：帧恒先于 session-started 到达（引擎 spawn 前 emit），彼处清=抹掉新鲜值；完成卡
   信息行保留至上会话下次发起。 */
export interface PathMetrics {
  path: string;
  outcome: string;
  punchMs: number | null;
  fpxMs: number | null;
  punchTimeouts: number;
  reason: string | null;
}

interface SessionStore {
  sessionId: string | null;
  state: SessionPhase;
  progress: Progress;
  // prev = 上一 transfer.progress 帧差分基点（ws.ts progress 分支维护），SessionCard 出 mbps 用
  prev: PrevPoint | null;
  pathType: string | null;
  awaiting: AwaitingConsent | null;
  // 真服务端 connect.session_offer 消费位（mock 线不发该事件，恒 null 零回归）
  relayOffer: RelayOffer | null;
  // 真服务端 pair.request 消费位（U-R-02 T3）：接收端同意弹窗开窗源（F1 重钉——
  // 弹窗不再等 offer，accept 后 offer 才双推）
  incomingRequest: PairRequestPayload | null;
  // 引擎接收进度聚合位（U-R-02 T3）：App.tsx RecvBridge 消费 recv-event 写入
  recvProgress: RecvProgress | null;
  narrative: Narrative | null;
  resumeHint: string | null;
  receiverOnline: boolean;
  // UI-01 UI-5 传输层健康三态 wsHealth（connecting/up/down）：与 receiverOnline 业务位
  // 分离——receiverOnline=presence 业务真值（语义零改），wsHealth 只随 WS 传输腿存亡
  wsHealth: "connecting" | "up" | "down";
  lastReason: string | null;
  // 批 0 T2（C-12）：429 信封 retry_after_seconds（秒）——SendBridge/handleResume
  // catch 透传入位；终态清除与 lastReason 同点。null = 无重试间隔面
  lastRetryAfter: number | null;
  // LAN-02 P1：macOS 本地网络授权缺失 hint 布尔位——App.tsx sendStart catch 正则
  // 判读 CmdError.message 落位（message 本体 G4 不入 store）；清除与 lastReason 同点
  lastLocalNetHint: boolean;
  // connect.progress 仅透传（不驱动状态），供调试/后续 UI 消费
  lastEvent: Record<string, unknown> | null;
  // UC-04 A 档 T4（plan §3 裁定 3）：会话级 sendStart file_paths 快照——SendBridge
  // 起跑成功处落档，「继续发送」按钮唯一消费源；与 senderStore 暂存区彻底解耦
  //（A15：暂存清单无 session_id 关联且可被用户随时增删，禁作续传来源）。
  // null = 无快照（按钮不渲染，不留灰按钮）；会话终态 completed/failed/cancelled 清 null。
  lastSendPaths: string[] | null;
  // LAN 路径观测位（K8，类型见 PathMetrics）：null=无帧（徽标现状回退、信息行不渲染）
  pathMetrics: PathMetrics | null;
  set: (patch: Partial<Omit<SessionStore, "set">>) => void;
}

export const useSessionStore = create<SessionStore>((set) => ({
  sessionId: null,
  state: "idle",
  progress: { bytes_sent: 0, total_bytes: 0 },
  prev: null,
  pathType: null,
  awaiting: null,
  relayOffer: null,
  incomingRequest: null,
  recvProgress: null,
  narrative: null,
  resumeHint: null,
  lastSendPaths: null,
  receiverOnline: false,
  // 初值 "connecting" 非 "down"：防首连前横幅闪现（UI-5 契约）；ws.ts onopen 翻 up、断线翻 down
  wsHealth: "connecting",
  lastReason: null,
  lastRetryAfter: null,
  lastLocalNetHint: false,
  lastEvent: null,
  pathMetrics: null,
  set: (patch) => set(patch),
}));

/* ---- senderStore（发送屏清单/密钥） ---- */

export interface SenderFile {
  rel_path: string;
  size: number;
  id: string;
  // 绝对路径（U-C-03 T3，C-4/F6）：Tauri onDragDropEvent 载荷供给，send_start 的
  // file_paths 唯一来源；浏览器 HTML5 drop 无绝对路径（demo 线恒 undefined）。
  // size=0 占位（Tauri drop 载荷无字节面）：真实字节由 Rust build_manifest 实测，
  // UI 清单大小列在 Tauri 形态显示 0 B——清单可用性优先，实测值经 send-event
  // session-started 的 total_bytes 入进度（§9 报备面）。
  abs_path?: string;
}

interface SenderStore {
  files: SenderFile[];
  keyInput: string;
  needConfirm: boolean;
  addFiles: (fs: Array<{ rel_path: string; size: number; abs_path?: string }>) => void;
  // 批 0 T1（C-5）：file_stats stat 回填（SendScreen dialog/drop 双站点）——按
  // abs_path 命中才覆写 size，无 abs_path 项天然跳过，已删项匹配不上原样保留
  applyFileSizes: (entries: Array<{ abs_path: string; size: number }>) => void;
  removeFile: (id: string) => void;
  // KI-059①（T4）：失效条目回收——SendBridge 发送前预检缺失集按 abs_path 批量移除；
  // 程序性回收非「用户亲自变更」，故不清 shareNotice（调用点紧随 setShareNotice 落提示）
  removeFiles: (absPaths: string[]) => void;
  clearFiles: () => void;
  setKeyInput: (k: string) => void;
  setNeedConfirm: (b: boolean) => void;
  // AN-08 T2（C13）：分享落地标记位——T6 shareBridge 进件成功后置 true，SendScreen 确认行
  // 唯一消费；一次性语义经 navGo 清除臂实现。本任务只产字段+action 供 navGo 调用
  viaShare: boolean;
  setViaShare: (v: boolean) => void;
  // AN-08 T6 审查 M1/M2：分享进件反馈位——shareBridge（React 外）闸拒/解析失败经此
  // 送达 SendScreen 既有 rejectMsg 面（rejectMsg 系组件内 state 桥不可写，store =
  // 最小挂接面）；用户亲自变更清单（add/remove/clear）即清 = 提示使命完成
  shareNotice: string | null;
  setShareNotice: (msg: string | null) => void;
}

export const useSenderStore = create<SenderStore>((set) => ({
  files: [],
  keyInput: "",
  needConfirm: false,
  addFiles: (fs) =>
    set((s) => ({
      files: [...s.files, ...fs.map((f) => ({ ...f, id: crypto.randomUUID() }))],
      shareNotice: null, // 审查 M1/M2：用户亲自进件 = 反馈位使命完成
    })),
  applyFileSizes: (entries) =>
    set((s) => ({
      // map 内命中覆写（C-5 逐字）：浏览器线无 abs_path（undefined !== string）不误伤
      files: s.files.map((f) => {
        const hit = entries.find((e) => e.abs_path === f.abs_path);
        return hit ? { ...f, size: hit.size } : f;
      }),
    })),
  removeFile: (id) =>
    set((s) => ({ files: s.files.filter((f) => f.id !== id), shareNotice: null })),
  // 按 abs_path 集合过滤删除（Set 查找 O(1)；filter 语义天然幂等——已删路径再删为空集
  // 零变化）；无 abs_path 项（浏览器 demo 线）不在回收面，原样保留
  removeFiles: (absPaths) =>
    set((s) => {
      const dead = new Set(absPaths);
      return {
        files: s.files.filter((f) => f.abs_path === undefined || !dead.has(f.abs_path)),
      };
    }),
  clearFiles: () => set({ files: [], shareNotice: null }),
  setKeyInput: (keyInput) => set({ keyInput }),
  setNeedConfirm: (needConfirm) => set({ needConfirm }),
  viaShare: false,
  setViaShare: (viaShare) => set({ viaShare }),
  shareNotice: null,
  setShareNotice: (shareNotice) => set({ shareNotice }),
}));
