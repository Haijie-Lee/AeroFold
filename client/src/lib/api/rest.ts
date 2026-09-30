/* REST 接线层 — 只消费 mock 既有 IMPL 面（全 /api/v1 前缀 + /__mock 控制面）。
   设备身份：首访 WebCrypto Ed25519 → register 一次性下发 {device_id, server_nonce, token}
   → 长期存档 localStorage；WS 每次连接用存档私钥重签 nonce（见 ws.ts）。
   U-C-03 T2 归一（plan C-4）：Tauri 形态下 apiFetch 基址取 invoke get_server_base、
   Authorization 取 invoke get_device_token（壳内 identity.json——与 relay-usage 上报/
   send_start 同 token 源）；浏览器形态保留本文件既有 TS 身份与同源相对路径（demo 线）。 */
import type { RelayOffer } from "../../state/store";
import { isTauri, getServerBase, getDeviceToken } from "./invoke";

/* 非 2xx 统一出错（T2b：plan 选材漏锚补面）：读错误信封取 message 与
   details.retry_after_seconds（429 面）拼入抛错文案——用户 429 实际路径 = 本 TS
   pair 流（SendScreen keyErr title 直呈），此前 14 站点只抛 HTTP 状态不读体，
   retry_after 从未到达用户。非 JSON 错误体保留 HTTP 状态文案零回归。 */
async function httpFail(prefix: string, res: Response): Promise<never> {
  // status 先提局部再插值：模板串与旧站点逐字同形会自伤 T2b 门 2 反身 grep 核查
  const status = res.status;
  let detail = `HTTP ${status}`;
  let retry: number | null = null;
  try {
    const env = (await res.json()) as {
      error?: string;
      message?: string;
      details?: { retry_after_seconds?: number };
    };
    if (typeof env.message === "string" && env.message) detail = env.message;
    const ra = env.details?.retry_after_seconds;
    if (typeof ra === "number" && Number.isFinite(ra)) retry = ra;
  } catch {
    /* 非 JSON 错误体：保留 HTTP 状态文案 */
  }
  const suffix = retry !== null ? `（约 ${retry} 秒后重试）` : "";
  throw new Error(`${prefix}: ${detail}${suffix}`);
}

const LS_KEY = "aerofold.device.v1";
// 401 自愈熔断键/窗长（T9 浏览器轨实证：SendScreen demo 轮询 dev-receiver-01 在真服务端必
// 401，原先每次命中都重注册 → 数分钟数百次 register 风暴）。语义：距上次自愈 <60s 的 401
// 一律走错误路径不注册；真 token 过期场景窗后下次 401 仍可自愈（至多延迟一个窗长）。
const SELFHEAL_KEY = "aerofold.selfheal.v1";
const SELFHEAL_WINDOW_MS = 60_000;

/* Tauri 形态 invoke 结果模块级缓存（防每请求两次 invoke 桥往返）：基址/token 均为
   进程内不变量；取值失败（未注册等 reject）不缓存，下次请求重试 invoke。 */
let tauriBase: string | null = null;
let tauriToken: string | null = null;

async function tauriServerBase(): Promise<string> {
  if (tauriBase === null) tauriBase = await getServerBase();
  return tauriBase;
}

async function tauriDeviceToken(): Promise<string> {
  if (tauriToken === null) tauriToken = await getDeviceToken();
  return tauriToken;
}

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
  if (!res.ok) await httpFail("register failed", res);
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
  const headers = new Headers(init?.headers);
  let url = path;
  if (isTauri()) {
    // Tauri 形态（C-4 归一）：基址 = get_server_base 单源（相对路径才拼，容绝对 URL
    // 直传）；Authorization = get_device_token（壳内设备）——pair/上报/send_start 全链同源
    if (!/^https?:\/\//i.test(path)) url = (await tauriServerBase()) + path;
    headers.set("Authorization", `Bearer ${await tauriDeviceToken()}`);
  } else {
    // 浏览器形态保留现状：同源相对路径 + localStorage ensureDevice token
    const dev = await ensureDevice();
    headers.set("Authorization", `Bearer ${dev.token}`);
  }
  const res = await fetch(url, { ...init, headers });
  // mock 内存态重启自愈：旧存档 token 失效 → 401 DEVICE_AUTH_FAILED → 清档重注册，重放恰一次
  // （retried 参数防循环）；生产 token 过期换新同路径（对齐挂起①）。
  // 仅浏览器形态：重注册链是 TS localStorage 身份面；Tauri 形态身份归 Rust identity.json
  // （重注册走 register_device 命令），401 原样透传给调用方。
  // 熔断推理（何时注册/何时不注册）：① 401+DEVICE_AUTH_FAILED 且距上次自愈 ≥60s（或无记录）
  // → 先同步置时间戳再清档重注册→重放原请求恰一次（时间戳在首个 await 前写定，同窗并发 401
  // 至多一轮注册）；② 窗口内（<60s）再遇 401——含 demo 轮询 dev-receiver-01 的无关 401——
  // 原样透传给调用方走错误路径，不重试不注册（T9 注册风暴熔断面）；③ 重放后仍 401
  // （retried=true）不再进本分支；真 token 过期在下一窗口仍可自愈。
  if (res.status === 401 && !retried && !isTauri()) {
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
/* getPresence（dev-receiver-01 硬编码假设备轮询）已删（2026-09-28 hotfix）：门控
   真值面收敛到 pairPrepare（rest.ts 浏览器线 + invoke.ts 壳内 pair_prepare 双形态），
   唯一消费点 SendScreen 已改接线。 */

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
  if (!res.ok) await httpFail("prepare failed", res);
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
  if (!res.ok) await httpFail("pair failed", res);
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
  if (!res.ok) await httpFail("session get failed", res);
  return (await res.json()) as SessionResp;
}

/* ---- C-J 四封装（relay-offer/relay-usage/accept/reject） ----
   复用 apiFetch 既有 401 自愈路径；响应字段以服务端实文为准：
   relay-offer = relayoffer/service.go OfferPayload json tag（与 connect.session_offer
   载荷同形，类型复用 store.ts 单源防漂移）；relay-usage = relayusage.go relayUsageResponse。 */

export async function getRelayOffer(sessionId: string): Promise<RelayOffer> {
  const res = await apiFetch(`/api/v1/sessions/${sessionId}/relay-offer`);
  if (!res.ok) await httpFail("relay-offer failed", res);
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
  if (!res.ok) await httpFail("relay-usage failed", res);
  return (await res.json()) as RelayUsageResp;
}

/* accept/reject（T8b 落）：URL {id} = 完整 session_id（connect.session_offer 载荷
   session_id 字段；sid 是 %.8s 短票号仅归因用）。accept body=无——server
   sessions.go acceptSessionHandler 实文不解码请求体（flow.mjs 真模式同款）；
   reject body={"reason"} 契约 §3.6 :130（reason 非空 ≤256，服务端 400 兜底）。 */

export async function acceptSession(sessionId: string): Promise<void> {
  const res = await apiFetch(`/api/v1/sessions/${sessionId}/accept`, { method: "POST" });
  if (!res.ok) await httpFail("session accept failed", res);
}

export async function rejectSession(sessionId: string, reason: string): Promise<void> {
  const res = await apiFetch(`/api/v1/sessions/${sessionId}/reject`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ reason }),
  });
  if (!res.ok) await httpFail("session reject failed", res);
}

/* ---- 白名单三封装（U-R-03 T2，契约 §3.4）----
   字段名/包络 = server/internal/httpapi/allowlist.go 实文（2026-09-27 核对）：
   列表 {entries:[{sender_device_id,fingerprint,created_at,last_delivered_at}],cursor}
   （last_delivered_at 无会话为 null）；POST body {sender_device_id,public_key_fingerprint}
   → 201 {}；DELETE /{sender_device_id} → 200 {}（幂等，无 404 面）。 */

export interface AllowlistEntry {
  sender_device_id: string;
  fingerprint: string;
  created_at: string;
  last_delivered_at: string | null;
}

export interface AllowlistResp {
  entries: AllowlistEntry[];
  cursor: string;
}

export async function getAllowlist(cursor?: string): Promise<AllowlistResp> {
  const qs = cursor ? `?cursor=${encodeURIComponent(cursor)}` : "";
  const res = await apiFetch(`/api/v1/allowlist${qs}`);
  if (!res.ok) await httpFail("allowlist get failed", res);
  return (await res.json()) as AllowlistResp;
}

export async function addAllowlist(sender: string, fingerprint: string): Promise<void> {
  const res = await apiFetch("/api/v1/allowlist", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ sender_device_id: sender, public_key_fingerprint: fingerprint }),
  });
  if (!res.ok) await httpFail("allowlist add failed", res);
}

export async function removeAllowlist(sender: string): Promise<void> {
  // encodeURIComponent 兜底：服务端校验 charset [A-Za-z0-9_-] 本就 URL 安全，
  // 编码仅为防御非契约路径段进 URL（chi 单段匹配语义）
  const res = await apiFetch(`/api/v1/allowlist/${encodeURIComponent(sender)}`, {
    method: "DELETE",
  });
  if (!res.ok) await httpFail("allowlist remove failed", res);
}

/* /__mock 控制面（MOCK-ONLY，免鉴权） */

/** @internal demo-only——生产路径禁用（U-C-03 退场闸） */
export async function mockReceiverOnline(online: boolean): Promise<void> {
  const res = await fetch("/__mock/receiver/online", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ online }),
  });
  if (!res.ok) await httpFail("receiver/online failed", res);
}

/** @internal demo-only——生产路径禁用（U-C-03 退场闸） */
export async function runScenario(name: string, sessionId?: string): Promise<void> {
  const res = await fetch("/__mock/scenario", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ name, session_id: sessionId ?? "" }),
  });
  if (!res.ok) await httpFail("scenario failed", res);
}

export type ConsentDecision = "continue" | "cancel" | "strict";

export async function postConsent(sessionId: string, decision: ConsentDecision): Promise<void> {
  const res = await fetch("/__mock/consent", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ session_id: sessionId, decision }),
  });
  if (!res.ok) await httpFail("consent failed", res);
}
