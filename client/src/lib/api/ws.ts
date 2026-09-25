/* WS 接线层 — mock 单连接语义（契约 §4）：升级后 5s 内发 device.auth 首帧，
   收 device.authed 后进入事件流；事件按「WS 事件→store 映射」全 16 条分发进 sessionStore。
   断线重连 2s 间隔上限 5 次；耗尽 → receiverOnline=false + console.error + REST 轮询兜底
   （SendScreen 的 5s presence 轮询通道承担）。 */
import { ensureDevice, forgetDevice } from "./rest";
import { useSessionStore, type NarrativeStep, type PrevPoint } from "../../state/store";

export interface WSEvent {
  type: string;
  seq: number;
  ts: string;
  payload: Record<string, unknown>;
}

const RETRY_INTERVAL_MS = 2000;
const MAX_RETRIES = 5;
const AUTH_DEADLINE_MS = 5000; // 对端 wsAuthTimeout 同值：超时未过验签即 4401

let socket: WebSocket | null = null;
let retries = 0;
let disposed = false;
let lastFrame: PrevPoint | null = null; // 上一 transfer.progress 帧基点（模块级，帧间隔期间驻留）

function payloadStr(p: Record<string, unknown>, key: string): string {
  return typeof p[key] === "string" ? (p[key] as string) : "";
}

function payloadNum(p: Record<string, unknown>, key: string): number {
  return typeof p[key] === "number" ? (p[key] as number) : 0;
}

function b64Of(bytes: Uint8Array): string {
  let s = "";
  for (const b of bytes) s += String.fromCharCode(b);
  return btoa(s);
}

async function importPrivKey(privkeyB64: string): Promise<CryptoKey> {
  const der = Uint8Array.from(atob(privkeyB64), (c) => c.charCodeAt(0));
  return crypto.subtle.importKey("pkcs8", der, { name: "Ed25519" }, false, ["sign"]);
}

/* 签名材料 = server_nonce 字符串的原文 UTF-8 字节（NOT hex 解码字节）——
   对齐 client-mock/internal/api/ws.go wsAuth：ed25519.Verify(dev.PublicKey, []byte(dev.Nonce), sig)，
   sig 为 base64（mock Std/RawStd 双解码兼容，这里恒 std 带 padding）。 */
async function signNonce(privkeyB64: string, serverNonce: string): Promise<string> {
  const key = await importPrivKey(privkeyB64);
  const msg = new TextEncoder().encode(serverNonce);
  const sig = await crypto.subtle.sign("Ed25519", key, msg);
  return b64Of(new Uint8Array(sig));
}

export function disconnectWS(): void {
  disposed = true;
  socket?.close();
  socket = null;
}

export async function connectWS(onEvent?: (ev: WSEvent) => void): Promise<void> {
  // 幂等：StrictMode 双挂载 / 重连竞态下不重复建连
  if (
    socket &&
    (socket.readyState === WebSocket.OPEN || socket.readyState === WebSocket.CONNECTING)
  ) {
    return;
  }
  disposed = false;
  const dev = await ensureDevice();
  const ws = new WebSocket(
    `${location.protocol === "https:" ? "wss" : "ws"}://${location.host}/api/v1/ws`,
  );
  socket = ws;

  const authTimer = window.setTimeout(() => {
    if (ws.readyState !== WebSocket.OPEN) ws.close();
  }, AUTH_DEADLINE_MS);

  ws.onopen = () => {
    void (async () => {
      const sig = await signNonce(dev.privkey_b64, dev.server_nonce);
      ws.send(JSON.stringify({ type: "device.auth", payload: { device_id: dev.device_id, sig } }));
    })().catch(() => ws.close());
  };

  ws.onmessage = (m) => {
    let ev: WSEvent;
    try {
      ev = JSON.parse(String(m.data)) as WSEvent;
    } catch {
      return;
    }
    if (ev.type === "device.authed") {
      retries = 0;
      window.clearTimeout(authTimer);
    } else {
      dispatchToStore(ev);
    }
    onEvent?.(ev);
  };

  ws.onclose = (e) => {
    window.clearTimeout(authTimer);
    if (disposed || socket !== ws) return;
    socket = null;
    if (e.code === 4401) {
      // 鉴权失效自愈（mock 内存态重启 → 旧 nonce/token 全废；生产 token 过期换新同路径，
      // 对齐挂起①）：清档重注册后重连，自愈重置重连预算（与 2s×5 协同）
      retries = 0;
      void (async () => {
        forgetDevice();
        await ensureDevice();
        await connectWS(onEvent);
      })().catch((err) => {
        console.error("[aerofold-ws] 4401 自愈失败：", err);
        useSessionStore.getState().set({ receiverOnline: false });
      });
      return;
    }
    if (retries < MAX_RETRIES) {
      retries += 1;
      window.setTimeout(() => void connectWS(onEvent), RETRY_INTERVAL_MS);
    } else {
      // 重连耗尽：在线态降级交给 REST presence 轮询兜底
      useSessionStore.getState().set({ receiverOnline: false });
      console.error("[aerofold-ws] 重连耗尽（5 次），降级 REST 轮询兜底");
    }
  };
}

/* WS 事件→store 映射（全 16 接；device.authed 不入 store） */
function dispatchToStore(ev: WSEvent): void {
  const st = useSessionStore.getState();
  const p = ev.payload ?? {};
  switch (ev.type) {
    case "device.presence":
      st.set({ receiverOnline: p.online === true });
      break;
    case "pair.accepted":
      st.set({ state: "connecting" });
      break;
    case "pair.rejected":
      st.set({ state: "rejected", lastReason: payloadStr(p, "reason") });
      break;
    case "pair.timeout":
      st.set({ state: "expired" });
      break;
    case "connect.progress":
      st.set({ lastEvent: p }); // 仅透传，不驱动状态
      break;
    case "connect.established":
      st.set({ pathType: payloadStr(p, "path_type") });
      break;
    case "connect.failed":
      st.set({ state: "failed", lastReason: payloadStr(p, "reason") });
      break;
    case "path.changed":
      st.set({ pathType: payloadStr(p, "to") });
      break;
    case "fallback.verifying":
      st.set({ state: "relay_verifying" });
      break;
    case "fallback.verdict":
      if (p.verdict === "accepted") {
        st.set({ state: "transferring", pathType: "relay" });
      } else if (p.verdict === "below_floor") {
        // awaiting 快照键名对齐 client-mock/internal/api/scenario.go fallback.verdict 载荷
        st.set({
          state: "awaiting_consent",
          awaiting: {
            relay_region: payloadStr(p, "relay_region"),
            measured_mbps: payloadNum(p, "measured_mbps"),
          },
        });
      }
      break;
    case "degrade.narrative": {
      const steps = Array.isArray(p.steps) ? (p.steps as unknown as NarrativeStep[]) : [];
      st.set({ narrative: { steps, eta_seconds: payloadNum(p, "eta_seconds") } });
      break;
    }
    case "transfer.progress": {
      // prev 基点 = 上一帧（首帧无基点保持 null）；SessionCard 用 Δbytes/Δt 出 mbps
      const prev = lastFrame;
      lastFrame = { bytes_sent: payloadNum(p, "bytes_sent"), ts: Date.now() };
      st.set({
        progress: {
          bytes_sent: payloadNum(p, "bytes_sent"),
          total_bytes: payloadNum(p, "total_bytes"),
        },
        prev,
      });
      break;
    }
    case "transfer.paused":
      st.set({ state: "paused", lastReason: payloadStr(p, "reason") }); // reason 原文直存直显
      break;
    case "resume.state":
      // state 不变，仅提示条（矩阵：resumeHint 显示）
      st.set({
        resumeHint: `续传点已确认：file ${payloadStr(p, "file_id")} @ ${payloadNum(p, "contiguous_offset")} 字节`,
      });
      break;
    case "transfer.completed":
      st.set({ state: "completed" });
      break;
    case "transfer.failed":
      st.set({ state: "failed", lastReason: payloadStr(p, "reason") });
      break;
    default:
      break;
  }
}
