/* REST 接线层 — 只消费 mock 既有 IMPL 面（全 /api/v1 前缀 + /__mock 控制面）。
   设备身份：首访 WebCrypto Ed25519 → register 一次性下发 {device_id, server_nonce, token}
   → 长期存档 localStorage；WS 每次连接用存档私钥重签 nonce（见 ws.ts）。 */
import type { RelayOffer } from "../../state/store";

const LS_KEY = "aerofold.device.v1";
// 401 自愈熔断键/窗长（T9 浏览器轨实证：SendScreen demo 轮询 dev-receiver-01 在真服务端必
// 401，原先每次命中都重注册 → 数分钟数百次 register 风暴）。语义：距上次自愈 <60s 的 401
// 一律走错误路径不注册；真 token 过期场景窗后下次 401 仍可自愈（至多延迟一个窗长）。
const SELFHEAL_KEY = "aerofold.selfheal.v1";
const SELFHEAL_WINDOW_MS = 60_000;

export interface DeviceIdentity {
  device_id: string;
  token: string;
  privkey_b64: string; // pkcs8 DER
  pubkey_b64: string; // raw 32B
  server_nonce: string; // 32 hex 字符，注册一次性下发
}

function bytesToB64(bytes: Uint8Array): string {
  let s = "";
  for (const b of bytes) s += String.fromCharCode(b);
  return btoa(s);
}

let identity: DeviceIdentity | null = null;

/* 清档：模块缓存 + localStorage 一并弃用（调用方随后 ensureDevice 重建） */
export function forgetDevice(): void {
  identity = null;
  localStorage.removeItem(LS_KEY);
}

export async function ensureDevice(): Promise<DeviceIdentity> {
  if (identity) return identity;
  const cached = localStorage.getItem(LS_KEY);
  if (cached) {
    identity = JSON.parse(cached) as DeviceIdentity;
    return identity;
  }
  const pair = (await crypto.subtle.generateKey({ name: "Ed25519" }, true, [
    "sign",
    "verify",
  ])) as CryptoKeyPair;
  const rawPub = new Uint8Array(await crypto.subtle.exportKey("raw", pair.publicKey));
  const pkcs8 = new Uint8Array(await crypto.subtle.exportKey("pkcs8", pair.privateKey));
  // register 免鉴权（mock authExempt 面）；响应是契约 §3.2 超集（多 token，永不过期）
  const res = await fetch("/api/v1/devices/register", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({
      public_key: bytesToB64(rawPub),
      platform: "windows",
      name: "AeroFold-UI",
    }),
  });
  if (!res.ok) throw new Error(`register failed: HTTP ${res.status}`);
  const reg = (await res.json()) as { device_id: string; server_nonce: string; token: string };
  identity = {
    device_id: reg.device_id,
    token: reg.token,
    privkey_b64: bytesToB64(pkcs8),
    pubkey_b64: bytesToB64(rawPub),
    server_nonce: reg.server_nonce,
  };
  localStorage.setItem(LS_KEY, JSON.stringify(identity));
  return identity;
}

export async function apiFetch(
  path: string,
  init?: RequestInit,
  retried = false,
): Promise<Response> {
  const dev = await ensureDevice();
  const headers = new Headers(init?.headers);
  headers.set("Authorization", `Bearer ${dev.token}`);
  const res = await fetch(path, { ...init, headers });
  // mock 内存态重启自愈：旧存档 token 失效 → 401 DEVICE_AUTH_FAILED → 清档重注册，重放恰一次
  // （retried 参数防循环）；生产 token 过期换新同路径（对齐挂起①）。
  // 熔断推理（何时注册/何时不注册）：① 401+DEVICE_AUTH_FAILED 且距上次自愈 ≥60s（或无记录）
  // → 先同步置时间戳再清档重注册→重放原请求恰一次（时间戳在首个 await 前写定，同窗并发 401
  // 至多一轮注册）；② 窗口内（<60s）再遇 401——含 demo 轮询 dev-receiver-01 的无关 401——
  // 原样透传给调用方走错误路径，不重试不注册（T9 注册风暴熔断面）；③ 重放后仍 401
  // （retried=true）不再进本分支；真 token 过期在下一窗口仍可自愈。
  if (res.status === 401 && !retried) {
    const body = (await res.json().catch(() => null)) as { error?: string } | null;
    // `|| 0` 兜 null/垃圾值：无记录按 0 → Date.now()-0 恒 ≥ 窗长，首次自愈必放行
    const cooled =
      Date.now() - (Number(localStorage.getItem(SELFHEAL_KEY)) || 0) >= SELFHEAL_WINDOW_MS;
    if (body?.error === "DEVICE_AUTH_FAILED" && cooled) {
      // 先置位再自愈：时间戳同步落盘，防同窗并发 401 各自触发一轮注册
      localStorage.setItem(SELFHEAL_KEY, String(Date.now()));
      forgetDevice();
      await ensureDevice();
      return apiFetch(path, init, true);
    }
  }
  return res;
}

/* ---- 七封装（plan 契约矩阵 REST 面，路径逐字） ---- */

export interface PresenceResp {
  device_id: string;
  online: boolean;
  last_seen_at: string | null;
}

export async function getPresence(): Promise<PresenceResp> {
  const res = await apiFetch("/api/v1/devices/dev-receiver-01/presence");
  if (!res.ok) throw new Error(`presence failed: HTTP ${res.status}`);
  return (await res.json()) as PresenceResp;
}

export interface PairPrepareResp {
  receiver: { device_id: string; name: string; platform: string };
  online: boolean;
  need_confirm: boolean;
}

export async function pairPrepare(key: string): Promise<PairPrepareResp> {
  const res = await apiFetch("/api/v1/pair/prepare", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ key }),
  });
  if (!res.ok) throw new Error(`prepare failed: HTTP ${res.status}`);
  return (await res.json()) as PairPrepareResp;
}

export interface PairFile {
  rel_path: string;
  size: number;
}

export interface PairResp {
  session_id: string;
  state?: string;
  expires_at?: string;
  confirm_timeout_seconds?: number;
}

export async function pair(key: string, files: PairFile[]): Promise<PairResp> {
  const res = await apiFetch("/api/v1/pair", {
    method: "POST",
    // Idempotency-Key 契约 §3.5 强制面；幂等语义 = 重放回放首次 2xx 响应
    headers: { "Content-Type": "application/json", "Idempotency-Key": crypto.randomUUID() },
    body: JSON.stringify({ key, files, ipv6_enabled: true }),
  });
  if (!res.ok) throw new Error(`pair failed: HTTP ${res.status}`);
  return (await res.json()) as PairResp;
}

export interface SessionResp {
  session_id: string;
  state: string;
  progress: { bytes_sent: number; total_bytes: number };
  path_type?: string;
  updated_at: string;
}

export async function getSession(sessionId: string): Promise<SessionResp> {
  const res = await apiFetch(`/api/v1/sessions/${sessionId}`);
  if (!res.ok) throw new Error(`session get failed: HTTP ${res.status}`);
  return (await res.json()) as SessionResp;
}

/* ---- C-J 四封装（relay-offer/relay-usage/accept/reject） ----
   复用 apiFetch 既有 401 自愈路径；响应字段以服务端实文为准：
   relay-offer = relayoffer/service.go OfferPayload json tag（与 connect.session_offer
   载荷同形，类型复用 store.ts 单源防漂移）；relay-usage = relayusage.go relayUsageResponse。 */

export async function getRelayOffer(sessionId: string): Promise<RelayOffer> {
  const res = await apiFetch(`/api/v1/sessions/${sessionId}/relay-offer`);
  if (!res.ok) throw new Error(`relay-offer failed: HTTP ${res.status}`);
  return (await res.json()) as RelayOffer;
}

export interface RelayUsageResp {
  quota_bytes: number;
  used: number;
  left: number;
  unlimited: boolean;
}

export async function getRelayUsage(sessionId: string): Promise<RelayUsageResp> {
  const res = await apiFetch(`/api/v1/sessions/${sessionId}/relay-usage`);
  if (!res.ok) throw new Error(`relay-usage failed: HTTP ${res.status}`);
  return (await res.json()) as RelayUsageResp;
}

/* accept/reject（T8b 落）：URL {id} = 完整 session_id（connect.session_offer 载荷
   session_id 字段；sid 是 %.8s 短票号仅归因用）。accept body=无——server
   sessions.go acceptSessionHandler 实文不解码请求体（flow.mjs 真模式同款）；
   reject body={"reason"} 契约 §3.6 :130（reason 非空 ≤256，服务端 400 兜底）。 */

export async function acceptSession(sessionId: string): Promise<void> {
  const res = await apiFetch(`/api/v1/sessions/${sessionId}/accept`, { method: "POST" });
  if (!res.ok) throw new Error(`session accept failed: HTTP ${res.status}`);
}

export async function rejectSession(sessionId: string, reason: string): Promise<void> {
  const res = await apiFetch(`/api/v1/sessions/${sessionId}/reject`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ reason }),
  });
  if (!res.ok) throw new Error(`session reject failed: HTTP ${res.status}`);
}

/* /__mock 控制面（MOCK-ONLY，免鉴权） */

export async function mockReceiverOnline(online: boolean): Promise<void> {
  const res = await fetch("/__mock/receiver/online", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ online }),
  });
  if (!res.ok) throw new Error(`receiver/online failed: HTTP ${res.status}`);
}

export async function runScenario(name: string, sessionId?: string): Promise<void> {
  const res = await fetch("/__mock/scenario", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ name, session_id: sessionId ?? "" }),
  });
  if (!res.ok) throw new Error(`scenario failed: HTTP ${res.status}`);
}

export type ConsentDecision = "continue" | "cancel" | "strict";

export async function postConsent(sessionId: string, decision: ConsentDecision): Promise<void> {
  const res = await fetch("/__mock/consent", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ session_id: sessionId, decision }),
  });
  if (!res.ok) throw new Error(`consent failed: HTTP ${res.status}`);
}
