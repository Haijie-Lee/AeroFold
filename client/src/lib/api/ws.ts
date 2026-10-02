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
   （server httpapi/ws.go wsAuthFrame 实形；2026-09-28 十段起整帧由壳内命令 ws_auth_frame
   现做——identity load/challenge/签名全 Rust 侧。原 TS apiFetch challenge 在壳内对公网
   base 跨源确定性必挂（U-C-01 T9 判例）→ 鉴权帧材料永远拿不到 → WS 永不完成鉴权 →
   pair.request/connect.session_offer 全收不到，弹窗链根因），鉴权成功=服务端静默，
   心跳即起；浏览器 = mock 专形 device.auth 信封（TS localStorage 身份 + crypto.subtle
   签名现状，demo 线零改动）。 */
import { isTauri, getServerBase, wsAuthFrame, punchPeerCandidates, diagTrace } from "./invoke";
import * as autoResume from "../autoResume";
import { ensureDevice, forgetDevice } from "./rest";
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
let pendingProg: { bytes_sent: number; total_bytes: number } | null = null;
let progressTimer: number | null = null; // 类型沿 :140 heartbeatTimer 先例（DOM number）

function payloadStr(p: Record<string, unknown>, key: string): string {
  return typeof p[key] === "string" ? (p[key] as string) : "";
}

function payloadNum(p: Record<string, unknown>, key: string): number {
  return typeof p[key] === "number" ? (p[key] as number) : 0;
}

function payloadStrArr(p: Record<string, unknown>, key: string): string[] {
  return Array.isArray(p[key]) ? (p[key] as unknown as string[]) : [];
}

/* 诊断埋点错误短码（2026-09-28 hotfix 十一段）：只取 CmdError.code——invoke 报错
   message 可能含路径/nonce 原文（G3 红线），禁入日志。 */
function diagErrCode(err: unknown): string {
  if (typeof err === "object" && err !== null && "code" in err) {
    const c = (err as { code: unknown }).code;
    if (typeof c === "string") return c;
  }
  return "UNKNOWN";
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
  if (progressTimer !== null) {
    clearTimeout(progressTimer);
    progressTimer = null;
  }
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

/* Tauri 鉴权帧（2026-09-28 十段）：原 tauriAuthFrame（registerDevice 短路 → apiFetch
   challenge → sign_ws_nonce）整体删除——challenge POST 走 apiFetch 在壳内对公网 base
   跨源确定性必挂（U-C-01 T9 判例），鉴权材料永远拿不到=永不鉴权根因；onopen 直取
   壳内 ws_auth_frame 整帧（见头注）。未注册 IDENTITY_MISSING 冒泡下方 catch →
   ws.close → 重连链（未注册用户应走引导，不在此静默重注册）。 */

export async function connectWS(onEvent?: (ev: WSEvent) => void): Promise<void> {
  // 幂等：StrictMode 双挂载 / 重连竞态下不重复建连
  if (
    socket &&
    (socket.readyState === WebSocket.OPEN || socket.readyState === WebSocket.CONNECTING)
  ) {
    return;
  }
  disposed = false;
  // 身份预置双态：Tauri 侧身份在 Rust identity（ws_auth_frame 的 IDENTITY_MISSING
  // 错误面承担未注册语义，见头注），浏览器保留 ensureDevice 预建 TS 身份（现状语义
  // ——连接前身份必须已落 localStorage）
  if (!isTauri()) await ensureDevice();
  // 基址双态（C-4①）：Tauri = get_server_base 绝对 wss；浏览器 = 同源相对（原现状）。
  // 表达式拆出仅为落 base 埋点（host only——URL host 无 path 无凭据，G4 面）。
  const endpoint = await wsEndpoint();
  diagTrace(`[ws] connect base=${new URL(endpoint).host}`);
  const ws = new WebSocket(endpoint);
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
    diagTrace("[ws] open");
    // U4 传输层语义：握手完成即 "up"（鉴权成败另算——4401 自愈链断线点会再翻 down）
    useSessionStore.getState().set({ wsHealth: "up" });
    void (async () => {
      if (isTauri()) {
        // 真服务端（§9-2 裁定①）：扁平三键帧 + 成功=静默无确认帧——心跳即起
        // （presence.rs 同语义；服务端 45s 判死窗自首帧起计，15s 间隔恒有 3x 余量）。
        // 帧源 = 壳内 ws_auth_frame 整帧（十段起，原 apiFetch challenge 跨源挂已清场）。
        // 十一段埋点：ok/err=<code>——nonce/signature 禁入日志（G3），只记短码；
        // rethrow 保持原 reject→close 语义（埋点零行为变更）
        try {
          const frame = await wsAuthFrame();
          ws.send(JSON.stringify(frame));
          diagTrace("[ws] auth frame ok");
        } catch (err) {
          diagTrace(`[ws] auth frame err=${diagErrCode(err)}`);
          throw err;
        }
        armHeartbeat();
        return;
      }
      const d = await ensureDevice();
      const sig = await signNonce(d.privkey_b64, d.server_nonce);
      ws.send(JSON.stringify({ type: "device.auth", payload: { device_id: d.device_id, sig } }));
    })().catch(() => ws.close());
  };

  // 十一段埋点：error 事件原无 handler（error 后必随 onclose，本 handler 纯观测零行为）
  ws.onerror = () => {
    diagTrace("[ws] error");
  };

  ws.onmessage = (m) => {
    let ev: WSEvent;
    try {
      ev = JSON.parse(String(m.data)) as WSEvent;
    } catch {
      return;
    }
    // 十一段埋点：只记 type 不记 payload（G4——transfer.progress 等载荷含字节面，禁入日志）
    diagTrace(`[ws] rx type=${ev.type}`);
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
    // 十一段埋点：close 码 + 当时重试计数（disposed/4401 早退分支也留痕——弹窗链
    // 间歇断因常在「没走到重连分支」的那次 close）
    diagTrace(`[ws] close code=${e.code} retries=${retries}`);
    window.clearTimeout(authTimer);
    if (heartbeatTimer !== null) window.clearInterval(heartbeatTimer); // 清点在守卫前：disposed 早退也不能漏
    if (progressTimer !== null) {
      clearTimeout(progressTimer);
      progressTimer = null;
    }
    if (disposed || socket !== ws) return;
    socket = null;
    if (e.code === 4401) {
      if (isTauri()) {
        // Tauri 形态 4401 = 壳内身份无效/被吊销（presence.rs 同判 fatal：吊销身份重试
        // 无意义）；TS localStorage 自愈链（forgetDevice/ensureDevice）不适用 Rust
        // identity——降级 REST 轮询兜底，不自动重注册
        useSessionStore.getState().set({ receiverOnline: false, wsHealth: "down" });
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
        useSessionStore.getState().set({ receiverOnline: false, wsHealth: "down" });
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
        useSessionStore.getState().set({ receiverOnline: false, wsHealth: "down" });
        console.error("[aerofold-ws] 快速重连窗耗尽，转 30s 周期无限重试（REST 轮询兜底）");
      }
      retries += 1;
      window.setTimeout(() => void connectWS(onEvent), SLOW_RETRY_INTERVAL_MS);
    }
  };
}

/* transfer.progress 合帧 flush（UI-05）：st 为 dispatchToStore 局部 const，模块外
   取 store 沿 :214 getState().set 先例；prev=上一渲染帧基点，lastFrame 随迁更新。 */
function flushProgress() {
  progressTimer = null;
  if (pendingProg === null) return;
  const prev = lastFrame;
  lastFrame = { bytes_sent: pendingProg.bytes_sent, ts: Date.now() };
  useSessionStore.getState().set({
    progress: { bytes_sent: pendingProg.bytes_sent, total_bytes: pendingProg.total_bytes },
    prev,
  });
  pendingProg = null;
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
      // FI-2（GUI 验收）：else 臂原无条件翻 expired——发送端二次发起后废弃孪生会话的
      // timeout 会打翻已完成当前会话的显示；收窄为仅本会话过期才落位。
      if (st.incomingRequest?.session_id === payloadStr(p, "session_id")) {
        st.set({ state: "expired", incomingRequest: null });
      } else if (st.sessionId === payloadStr(p, "session_id")) {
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
      // 十一段埋点：role+sid 前 8（短标识面；ticket/relay_urls 载荷禁入日志）
      diagTrace(`[ws] dispatch session_offer role=${offer.role} sid=${offer.sid.slice(0, 8)}`);
      break;
    }
    case "pair.request": {
      // U-R-02 T3（C-4/F1 重钉）：真服务端 temp 密钥链接收端开窗事件——载荷字段逐字
      // = pair.go pairRequestEvent 实文；入 incomingRequest 位供弹窗消费（不再等
      // offer：offer 只在 accept 后双推）。宽容解析沿既有 case 惯例（缺键落零值不炸）。
      const rawFiles = Array.isArray(p.files) ? (p.files as unknown[]) : [];
      // sender 三元组嵌套面：宽容解析（非对象落空对象 → 零值），避免对方载荷缺 sender 炸解析
      const sender = (p.sender ?? {}) as Record<string, unknown>;
      // 十一段埋点：开窗事件入 store 即打点（sid 前 8；sender/ip/files 载荷禁入日志）
      diagTrace(`[ws] dispatch pair.request sid=${payloadStr(p, "session_id").slice(0, 8)}`);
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
      // 100ms 合帧（UI-05）：pending 覆写+timer 单飞；flush 时 prev=lastFrame、
      // lastFrame=本帧——基点语义=上一渲染帧（mbps 窗口 ≥100ms 更稳）
      pendingProg = {
        bytes_sent: payloadNum(p, "bytes_sent"),
        total_bytes: payloadNum(p, "total_bytes"),
      };
      if (progressTimer === null) {
        progressTimer = setTimeout(flushProgress, 100);
      }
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
      // FR-6.15 发端自动腿（RB-02 C5）：auto_resume off 时腿内首闸即退，上方手动
      // 提示不受影响；payload 确含 session_id（server sessions.go:465-471 结构体 +
      // :642-648 Hub.Send 转发）。防重入三闸（resuming/抑制窗/idle）在腿内。
      void autoResume.onResumeState(payloadStr(p, "session_id"));
      break;
    case "transfer.completed":
      // 终态清 UC-04 lastSendPaths 快照（T4：completed/failed 清 null——paused 保留）；
      // 批 0 T2（C-12）：lastRetryAfter 终态清除与 lastReason 同点
      st.set({ state: "completed", lastSendPaths: null, lastRetryAfter: null });
      break;
    case "transfer.failed":
      st.set({
        state: "failed",
        lastReason: payloadStr(p, "reason"),
        lastSendPaths: null,
        lastRetryAfter: null, // 批 0 T2（C-12）：终态清除（reason 是 WS 面，无 429 间隔）
      });
      break;
    default:
      break;
  }
}
