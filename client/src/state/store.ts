import { create } from "zustand";

/* 三端角色模型（frontend-handoff §1）：同一套 UI 按角色裁剪导航。
   cloud 端无侧栏壳（hifi #end-cloud 无 shell），view 固定 cloud-dashboard。 */
export type EndId = "sender" | "receiver" | "cloud";

export type ViewId =
  | "send"
  | "transfer"
  | "checkup"
  | "send-history"
  | "send-settings"
  | "standby"
  | "inbox"
  | "browser"
  | "recv-history"
  | "recv-settings"
  | "cloud-dashboard";

const END_DEFAULT_VIEW: Record<EndId, ViewId> = {
  sender: "send",
  receiver: "standby",
  cloud: "cloud-dashboard",
};

interface AppState {
  end: EndId;
  view: ViewId;
  setEnd: (end: EndId) => void;
  setView: (view: ViewId) => void;
}

export const useAppStore = create<AppState>((set) => ({
  end: "sender",
  view: "send",
  setEnd: (end) => set({ end, view: END_DEFAULT_VIEW[end] }),
  setView: (view) => set({ view }),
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
  narrative: Narrative | null;
  resumeHint: string | null;
  receiverOnline: boolean;
  lastReason: string | null;
  // connect.progress 仅透传（不驱动状态），供调试/后续 UI 消费
  lastEvent: Record<string, unknown> | null;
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
  narrative: null,
  resumeHint: null,
  receiverOnline: false,
  lastReason: null,
  lastEvent: null,
  set: (patch) => set(patch),
}));

/* ---- senderStore（发送屏清单/密钥；checkbox 上线提醒 = 组件 useState，不进 store） ---- */

export interface SenderFile {
  rel_path: string;
  size: number;
  id: string;
}

interface SenderStore {
  files: SenderFile[];
  keyInput: string;
  needConfirm: boolean;
  addFiles: (fs: Array<{ rel_path: string; size: number }>) => void;
  removeFile: (id: string) => void;
  clearFiles: () => void;
  setKeyInput: (k: string) => void;
  setNeedConfirm: (b: boolean) => void;
}

export const useSenderStore = create<SenderStore>((set) => ({
  files: [],
  keyInput: "",
  needConfirm: false,
  addFiles: (fs) =>
    set((s) => ({
      files: [...s.files, ...fs.map((f) => ({ ...f, id: crypto.randomUUID() }))],
    })),
  removeFile: (id) => set((s) => ({ files: s.files.filter((f) => f.id !== id) })),
  clearFiles: () => set({ files: [] }),
  setKeyInput: (keyInput) => set({ keyInput }),
  setNeedConfirm: (needConfirm) => set({ needConfirm }),
}));
