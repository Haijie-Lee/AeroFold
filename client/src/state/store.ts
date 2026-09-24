import { create } from "zustand";

export type ViewId = "send" | "receive" | "settings";

interface AppState {
  view: ViewId;
  setView: (v: ViewId) => void;
}

export const useAppStore = create<AppState>((set) => ({
  view: "send",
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

interface SessionStore {
  sessionId: string | null;
  state: SessionPhase;
  progress: Progress;
  // prev = 上一 transfer.progress 帧差分基点（ws.ts progress 分支维护），SessionCard 出 mbps 用
  prev: PrevPoint | null;
  pathType: string | null;
  awaiting: AwaitingConsent | null;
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
