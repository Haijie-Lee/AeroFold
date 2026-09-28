/* WS 接线层 — mock 单连接语义（契约 §4）：升级后 5s 内发 device.auth 首帧，
   收 device.authed 后进入事件流；事件按「WS 事件→store 映射」全 16 条 mock 分发进
   sessionStore，另消费真服务端 connect.session_offer/pair.request（真/mock 按 type
   名自然分流）。
   鉴权通过后每 15s 发应用层心跳文本帧（浏览器 WebSocket 无法发协议层 ping；服务端
   45s 判死只看入站数据帧，未知 type 容忍不关连——文本帧即续命）。
   断线重连不封顶（2026-09-28 热修）：前 5 次 2s 快速间隔，之后转 30s 慢周期无限重试
   （转入慢周期那次 receiverOnline=false + console.error 降级，REST presence 轮询兜底
   照旧；原「耗尽即永久死亡」在长驻接收端呈假健康态——presence 在线由 Rust 侧独立
   连接维持，双机实证 2026-09-28）。
   U-C-03 T3（§9-2 裁定①）鉴权腿双态：Tauri = 真服务端扁平三键 {device_id,nonce,signature}
   （server httpapi/ws.go wsAuthFrame 实形；nonce 取自 challenge 新鲜下发，签名走 invoke
   sign_ws_nonce——Rust identity 私钥，前缀/编码 rest.rs 单源），鉴权成功=服务端静默，
   心跳即起；浏览器 = mock 专形 device.auth 信封（TS localStorage 身份 + crypto.subtle
   签名现状，demo 线零改动）。 */
import { isTauri, getServerBase, registerDevice, signWsNonce, punchPeerCandidates } from "./invoke";
import { ensureDevice, forgetDevice, apiFetch } from "./rest";
import {
  useSessionStore,
  type NarrativeStep,
  type PrevPoint,
  type RelayOffer,
} from "../../state/store";

export interface WSEvent {
  type: string;
  seq: number;
  ts: string;
  payload: Record<string, unknown>;
}

const RETRY_INTERVAL_MS = 2000;
const MAX_RETRIES = 5;
// 快速窗耗尽后的慢周期无限重试间隔（重连不封顶，2026-09-28 热修——值对齐 SendScreen
// presence 轮询 30s 节拍，两条腿同频不自旋）
const SLOW_RETRY_INTERVAL_MS = 30000;
const AUTH_DEADLINE_MS = 5000; // 对端 wsAuthTimeout 同值：超时未过验签即 4401
const HEARTBEAT_INTERVAL_MS = 15000; // C-I 定案：15s 双向心跳（值锚契约 :181）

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

function payloadStrArr(p: Record<string, unknown>, key: string): string[] {
  return Array.isArray(p[key]) ? (p[key] as unknown as string[]) : [];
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

/* WS 基址双态（U-C-03 T2，plan C-4① 归一）：Tauri 形态 = invoke get_server_base 单源
   取 host 按协议镜像 ws/wss（P3：http:// 覆盖态——自建/内网 http base——走 ws，恒 wss
   会让该形态的 WS 腿死在 TLS 握手）；浏览器形态保留现状（同源相对 host）。鉴权帧双态
   见头注（T3 §9-2 裁定①：Tauri 扁平三键走 Rust 签名，浏览器 mock 信封走 TS 身份）。 */
async function wsEndpoint(): Promise<string> {
  if (isTauri()) {
    const u = new URL(await getServerBase());
    return `${u.protocol === "https:" ? "wss" : "ws"}://${u.host}/api/v1/ws`;
  }
  return `${location.protocol === "https:" ? "wss" : "ws"}://${location.host}/api/v1/ws`;
}

/* Tauri 鉴权帧（§9-2 裁定①）：registerDevice 短路保身份在档（已注册零出站）→
   challenge 取新鲜 nonce（服务端 nonce 单次消费，注册期 server_nonce 不可复用——
   presence.rs 同判例）→ invoke sign_ws_nonce 签名 → 扁平三键（ws.go wsAuthFrame
   实形：无 type/payload 信封；last_seq 缺省 0 不补发，前端无 seq 消费点）。 */
async function tauriAuthFrame(): Promise<{
  device_id: string;
  nonce: string;
  signature: string;
}> {
  const base = await getServerBase();
  const dev = await registerDevice(base);
  const res = await apiFetch("/api/v1/devices/auth/challenge", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ device_id: dev.device_id }),
  });
  if (!res.ok) throw new Error(`challenge failed: HTTP ${res.status}`);
  const nonce = ((await res.json()) as { nonce?: string }).nonce ?? "";
  if (!nonce) throw new Error("challenge returned empty nonce");
  const signature = await signWsNonce(dev.device_id, nonce);
  return { device_id: dev.device_id, nonce, signature };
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
  // 身份预置双态：Tauri 走 Rust 身份（tauriAuthFrame 内 registerDevice 短路），浏览器
  // 保留 ensureDevice 预建 TS 身份（现状语义——连接前身份必须已落 localStorage）
  if (!isTauri()) await ensureDevice();
  // 基址双态（C-4①）：Tauri = get_server_base 绝对 wss；浏览器 = 同源相对（原现状）
  const ws = new WebSocket(await wsEndpoint());
  socket = ws;

  const authTimer = window.setTimeout(() => {
    if (ws.readyState !== WebSocket.OPEN) ws.close();
  }, AUTH_DEADLINE_MS);
  // 心跳定时器随连接生灭（闭包局部，onclose 清除；connectWS 幂等闸保证不叠加）；
  // armHeartbeat 幂等（device.authed 分支与 Tauri onopen 分支双入口不叠加）
  let heartbeatTimer: number | null = null;
  const armHeartbeat = () => {
    if (heartbeatTimer !== null) return;
    heartbeatTimer = window.setInterval(() => {
      if (ws.readyState === WebSocket.OPEN) ws.send('{"type":"heartbeat"}');
    }, HEARTBEAT_INTERVAL_MS);
  };

  ws.onopen = () => {
    void (async () => {
      if (isTauri()) {
        // 真服务端（§9-2 裁定①）：扁平三键帧 + 成功=静默无确认帧——心跳即起
        // （presence.rs 同语义；服务端 45s 判死窗自首帧起计，15s 间隔恒有 3x 余量）
        ws.send(JSON.stringify(await tauriAuthFrame()));
        armHeartbeat();
        return;
      }
      const d = await ensureDevice();
      const sig = await signNonce(d.privkey_b64, d.server_nonce);
      ws.send(JSON.stringify({ type: "device.auth", payload: { device_id: d.device_id, sig } }));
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
      // 鉴权通过才起跳（mock 线：服务端回 device.authed；Tauri 真线已在 onopen 起跳）
      armHeartbeat();
    } else {
      dispatchToStore(ev);
    }
    onEvent?.(ev);
  };

  ws.onclose = (e) => {
    window.clearTimeout(authTimer);
    if (heartbeatTimer !== null) window.clearInterval(heartbeatTimer); // 清点在守卫前：disposed 早退也不能漏
    if (disposed || socket !== ws) return;
    socket = null;
    if (e.code === 4401) {
      if (isTauri()) {
        // Tauri 形态 4401 = 壳内身份无效/被吊销（presence.rs 同判 fatal：吊销身份重试
        // 无意义）；TS localStorage 自愈链（forgetDevice/ensureDevice）不适用 Rust
        // identity——降级 REST 轮询兜底，不自动重注册
        useSessionStore.getState().set({ receiverOnline: false });
        console.error("[aerofold-ws] Tauri 4401（设备鉴权失败），不自动重试");
        return;
      }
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
    // 断线重连不封顶（2026-09-28 热修）：前 MAX_RETRIES 次 2s 快速重试，之后转 30s 慢
    // 周期无限重试。根因：原「耗尽即永久死亡」（onclose 不再重连）叠加 presence 在线
    // 由 Rust 侧独立连接（presence.rs）维持——长驻接收端 WS 腿死透后呈「显示在线却
    // 收不到 pair.request」假健康态（双机实证 2026-09-28）。retries 计数语义保留
    // （4401 自愈/device.authed 归零不动），仅转入慢周期那次落 receiverOnline=false
    // 降级真值（REST 轮询兜底）。
    if (retries < MAX_RETRIES) {
      retries += 1;
      window.setTimeout(() => void connectWS(onEvent), RETRY_INTERVAL_MS);
    } else {
      if (retries === MAX_RETRIES) {
        // 首转只报一次：30s 周期逐轮 error 会刷屏
        useSessionStore.getState().set({ receiverOnline: false });
        console.error("[aerofold-ws] 快速重连窗耗尽，转 30s 周期无限重试（REST 轮询兜底）");
      }
      retries += 1;
      window.setTimeout(() => void connectWS(onEvent), SLOW_RETRY_INTERVAL_MS);
    }
  };
}

/* WS 事件→store 映射（mock 全 16 接 + 真事件 connect.session_offer；device.authed 不入 store） */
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
      // 终审 Fix-2：过期会话若正挂着同意弹窗（incomingRequest 同 session），一并清位
      // 关窗——防幽灵弹窗（会话已 expired 仍可点接受，accept 必吃 409）。载荷恰 1 键
      // session_id（sweeper.go pairTimeoutEvent 实文）；不匹配（他窗会话）不动本窗。
      if (st.incomingRequest?.session_id === payloadStr(p, "session_id")) {
        st.set({ state: "expired", incomingRequest: null });
      } else {
        st.set({ state: "expired" });
      }
      break;
    case "connect.progress":
      st.set({ lastEvent: p }); // 仅透传，不驱动状态
      break;
    case "connect.candidates": {
      // U-C-04 T2（C-4）：对端候选帧仅 Tauri 形态转发 Rust strict_direct 候选缓冲
      // （REST 上报与 FPX 全在 Rust 侧，禁 TS 双上报通道——彩排 F10）；浏览器形态
      // 忽略（demo 线无严格直连面）。转发失败只归因不断链（G6 同口径）。
      if (isTauri()) {
        void punchPeerCandidates(payloadStr(p, "session_id"), p.candidates).catch((err) =>
          console.error("[aerofold-ws] connect.candidates 转发失败：", err),
        );
      }
      break;
    }
    case "connect.established":
      st.set({ pathType: payloadStr(p, "path_type") });
      break;
    case "connect.failed":
      st.set({ state: "failed", lastReason: payloadStr(p, "reason") });
      break;
    case "connect.session_offer": {
      // 真服务端 accept 推送（host/guest 角色裁剪单票）；宽容解析沿既有 case 惯例
      // （缺键落零值不炸），载荷入 relayOffer 位供 T8b 消费——空 handler 不算交付
      const offer: RelayOffer = {
        session_id: payloadStr(p, "session_id"),
        sid: payloadStr(p, "sid"),
        role: payloadStr(p, "role"),
        ticket: payloadStr(p, "ticket"),
        relay_urls: payloadStrArr(p, "relay_urls"),
        stun_servers: payloadStrArr(p, "stun_servers"),
        expires_at: payloadStr(p, "expires_at"),
        rate_hint: payloadNum(p, "rate_hint"),
      };
      st.set({ relayOffer: offer });
      break;
    }
    case "pair.request": {
      // U-R-02 T3（C-4/F1 重钉）：真服务端 temp 密钥链接收端开窗事件——载荷字段逐字
      // = pair.go pairRequestEvent 实文；入 incomingRequest 位供弹窗消费（不再等
      // offer：offer 只在 accept 后双推）。宽容解析沿既有 case 惯例（缺键落零值不炸）。
      const rawFiles = Array.isArray(p.files) ? (p.files as unknown[]) : [];
      // sender 三元组嵌套面：宽容解析（非对象落空对象 → 零值），避免对方载荷缺 sender 炸解析
      const sender = (p.sender ?? {}) as Record<string, unknown>;
      st.set({
        incomingRequest: {
          session_id: payloadStr(p, "session_id"),
          sender: {
            device_id: payloadStr(sender, "device_id"),
            name: payloadStr(sender, "name"),
            platform: payloadStr(sender, "platform"),
          },
          ip: payloadStr(p, "ip"),
          files: rawFiles.map((f) => {
            const o = (f ?? {}) as Record<string, unknown>;
            return {
              rel_path: payloadStr(o, "rel_path"),
              size: payloadNum(o, "size"),
              hash: payloadStr(o, "hash"),
            };
          }),
          total_bytes: payloadNum(p, "total_bytes"),
        },
      });
      break;
    }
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
