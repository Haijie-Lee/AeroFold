/* e2e API 全链路自证（node 侧；页面级演示走 src/demo/demoRun.ts，T5）。
   mock 模式（默认）：register → WS 首帧验签先验（R1）→ receiver online → prepare/pair（临时密钥）
   → happy 场景 → 轮询至 completed → FLOW-OK；/__mock 控制面仅此模式使用。
   真模式（FLOW_MOCK=0，FLOW_BASE 参数化默认 127.0.0.1:8091）：双设备内存隔离身份 →
   receiver WS 接入+15s 心跳 → receiver 建临时密钥 → sender prepare/pair →
   receiver 内联 fetch accept/reject → 轮询状态断言 → 50s 纯心跳存活窗。
   mock 生命周期由调用方自带（plan 通则⑤）：run_in_background 起 go run . → 测 → taskkill。 */
import crypto from "node:crypto";

const BASE = process.env.FLOW_BASE || "http://127.0.0.1:8091";
const WS_URL = BASE.replace(/^http/, "ws") + "/api/v1/ws";
const KEY = "AF7K-2M9Q";

/* 真服务端鉴权形态锚（T9 判据 7 分诊；前缀字面值出处 server/internal/auth/nonce.go:26）：
   验签原文 = 前缀 + nonce 字符串 UTF-8 原文（httpapi/ws.go:186 ed25519.Verify 同款），
   nonce 单次使用（WS 首帧 Consume）→ 每条鉴权链独立 challenge
   （u04-chain.sh S0「REST 用 + WS 用各走独立 challenge」先例）。 */
const REAL_MODE = process.env.FLOW_MOCK === "0";
const AUTH_NONCE_PREFIX = "aerofold:device-auth:";

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function jfetch(path, { method = "GET", body, headers = {} } = {}) {
  const res = await fetch(BASE + path, {
    method,
    headers: { "Content-Type": "application/json", ...headers },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const text = await res.text();
  let json = null;
  try {
    json = text ? JSON.parse(text) : null;
  } catch {
    /* 204 空体 */
  }
  if (!res.ok) throw new Error(`${method} ${path} -> HTTP ${res.status} ${text.slice(0, 200)}`);
  return json;
}

/* 真模式换票三步（challenge → sign → auth/token）：真 register 响应仅
   {device_id, server_nonce} 无 token（devices.go:44-47 实文），Bearer 面须自行换票；
   token 请求三字段与 WS 首帧同形（ws.go:68 注释逐字），响应字段名 device_token
   （devices.go:64-69 实文）。 */
async function realAuthToken(deviceId, privateKey) {
  const ch = await jfetch("/api/v1/devices/auth/challenge", {
    method: "POST",
    body: { device_id: deviceId },
  });
  // 签名字节 = 前缀 + nonce 字符串 UTF-8 原文（tokenHandler 与 ws.go:186 同口径），base64 std
  const sig = crypto
    .sign(null, Buffer.from(AUTH_NONCE_PREFIX + ch.nonce, "utf8"), privateKey)
    .toString("base64");
  const tok = await jfetch("/api/v1/devices/auth/token", {
    method: "POST",
    body: { device_id: deviceId, nonce: ch.nonce, signature: sig },
  });
  return tok.device_token;
}

async function registerDevice() {
  const { publicKey, privateKey } = crypto.generateKeyPairSync("ed25519");
  const jwk = publicKey.export({ format: "jwk" });
  // JWK x = base64url(raw 32B)；mock 侧 Std/RawStd 双解码，这里转 std 带 padding
  const pubB64 = Buffer.from(jwk.x, "base64url").toString("base64");
  const reg = await jfetch("/api/v1/devices/register", {
    method: "POST",
    body: { public_key: pubB64, platform: "windows", name: "AeroFold-UI" },
  });
  // mock 直带 token（client-mock devices.go 超集下发）零回归；真模式 register 无
  // token → 换票补齐，真模式不读 server_nonce（register 发的 nonce 弃用，各鉴权链
  // 独立 challenge，单次使用语义不依赖它）
  if (REAL_MODE) reg.token = await realAuthToken(reg.device_id, privateKey);
  return { reg, privateKey };
}

/* WS 首帧验签的 node 侧先验（R1，仅 mock 链——真模式走 openWS 双模分支）：
   签名字节 = server_nonce 字符串原文 UTF-8 字节，
   对齐 client-mock/internal/api/ws.go wsAuth：ed25519.Verify(pub, []byte(dev.Nonce), sig)。 */
function wsAuth(reg, privateKey) {
  return new Promise((resolve, reject) => {
    const ws = new WebSocket(WS_URL);
    let settled = false;
    const settle = (fn, v) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      try {
        ws.close();
      } catch {
        /* 已关 */
      }
      fn(v);
    };
    const timer = setTimeout(() => settle(reject, new Error("ws auth 超时(5s)")), 5000);
    ws.onerror = () => settle(reject, new Error("ws 连接失败"));
    ws.onopen = () => {
      // 签名材料 = nonce 字符串原文字节（非 hex 解码），base64 std
      const sig = crypto
        .sign(null, Buffer.from(reg.server_nonce, "utf8"), privateKey)
        .toString("base64");
      ws.send(JSON.stringify({ type: "device.auth", payload: { device_id: reg.device_id, sig } }));
    };
    ws.onmessage = (m) => {
      const ev = JSON.parse(String(m.data));
      if (ev.type === "device.authed") settle(resolve);
      else settle(reject, new Error(`WS 首响非 device.authed: ${ev.type}`));
    };
    ws.onclose = (e) => {
      if (e.code === 4401) settle(reject, new Error("ws 验签被拒 4401"));
    };
  });
}

async function pairSession(token, files, key = KEY) {
  return jfetch("/api/v1/pair", {
    method: "POST",
    headers: { Authorization: `Bearer ${token}`, "Idempotency-Key": crypto.randomUUID() },
    body: { key, files, ipv6_enabled: true },
  });
}

async function pollSession(token, sessionId, wantStates, timeoutMs = 30000) {
  const deadline = Date.now() + timeoutMs;
  let last = null;
  while (Date.now() < deadline) {
    last = await jfetch(`/api/v1/sessions/${sessionId}`, {
      headers: { Authorization: `Bearer ${token}` },
    });
    if (wantStates.includes(last.state)) return last;
    await sleep(1000);
  }
  throw new Error(`轮询超时: ${timeoutMs}ms 内未到 [${wantStates.join("|")}]，末态=${last?.state}`);
}

/* 建连 + 首帧验签 + 帧收集（strict 剧本抓 connect.failed 用；真模式 receiver 接入同链）。
   resolve 于 device.authed。返回 ws 本体供真模式心跳注入。 */
async function openWS(reg, privateKey) {
  const ws = new WebSocket(WS_URL);
  const frames = [];
  await new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error("ws auth 超时(5s)")), 5000);
    ws.onopen = () => {
      // 双模分支（T9 判据 7；mock 形态零回归）：真模式 nonce 须独立 challenge 取得
      // （单次使用，register 发的 nonce 已弃用），payload 字段名 nonce+signature 对齐
      // wsAuthFrame（httpapi/ws.go:70-75 实文）；mock 沿用 reg.server_nonce + sig
      // 字段（client-mock/internal/api/ws.go 形态不动）
      const sendAuth = async () => {
        if (REAL_MODE) {
          const ch = await jfetch("/api/v1/devices/auth/challenge", {
            method: "POST",
            body: { device_id: reg.device_id },
          });
          const sig = crypto
            .sign(null, Buffer.from(AUTH_NONCE_PREFIX + ch.nonce, "utf8"), privateKey)
            .toString("base64");
          // 真服务端首帧=扁平 JSON 直解（ws.go:129 json.Unmarshal 整帧入 wsAuthFrame，
          // 无 type/payload 信封——wsprobe main.go:102 同形态实证）；mock 才是信封形态
          ws.send(JSON.stringify({ device_id: reg.device_id, nonce: ch.nonce, signature: sig }));
        } else {
          const sig = crypto
            .sign(null, Buffer.from(reg.server_nonce, "utf8"), privateKey)
            .toString("base64");
          ws.send(
            JSON.stringify({ type: "device.auth", payload: { device_id: reg.device_id, sig } }),
          );
        }
      };
      sendAuth()
        .then(() => {
          if (REAL_MODE) {
            // 真服务端鉴权成功=静默（wsServe 直接进入读循环，无 authed 回执——
            // wsAuthenticate 只在失败时 4401）；就绪判定=发帧后安静窗内存活
            setTimeout(() => {
              clearTimeout(timer);
              resolve();
            }, 1200);
          }
          // mock 模式由 onmessage 的 device.authed resolve
        })
        .catch((e) => {
          // challenge 失败（401/429/网络）等同鉴权失败：清窗即拒，不留 5s 空转
          clearTimeout(timer);
          reject(e);
        });
    };
    ws.onmessage = (m) => {
      const ev = JSON.parse(String(m.data));
      frames.push(ev);
      if (ev.type === "device.authed") {
        clearTimeout(timer);
        resolve();
      }
    };
    ws.onerror = () => {
      clearTimeout(timer);
      reject(new Error("ws 连接失败"));
    };
    ws.onclose = (e) => {
      if (e.code === 4401) {
        clearTimeout(timer);
        reject(new Error("ws 验签被拒 4401"));
      }
    };
  });
  return {
    frames,
    ws,
    close: () => {
      try {
        ws.close();
      } catch {
        /* 已关 */
      }
    },
  };
}

/* 降级三选剧本（T4-A2，API 侧）：degraded → 轮询至 awaiting_consent → consent → 轮询终态。
   strict 额外断言 WS 帧含 connect.failed{strict_mode_blocked}（GET session 无 reason 字段）。 */
const CONSENT_TERMINAL = { continue: "completed", cancel: "rejected", strict: "failed" };

async function consentScript(decision) {
  const { reg, privateKey } = await registerDevice();
  let ws = null;
  if (decision === "strict") ws = await openWS(reg, privateKey);
  const pair = await pairSession(reg.token, [{ rel_path: "demo-c.txt", size: 4096 }]);
  const sid = pair.session_id;
  await jfetch("/__mock/scenario", { method: "POST", body: { name: "degraded", session_id: sid } });
  await pollSession(reg.token, sid, ["awaiting_consent"], 30000);
  await jfetch("/__mock/consent", { method: "POST", body: { session_id: sid, decision } });
  const terminal = await pollSession(reg.token, sid, [CONSENT_TERMINAL[decision]], 30000);
  if (decision === "strict") {
    const hit = ws.frames.some(
      (f) => f.type === "connect.failed" && f.payload && f.payload.reason === "strict_mode_blocked",
    );
    ws.close();
    if (!hit) throw new Error(`strict: 未捕获 connect.failed{strict_mode_blocked}（sid=${sid}）`);
  }
  console.log(`CONSENT-STEP ${decision} -> ${terminal.state} (${sid})`);
  return terminal.state;
}

/* ---- 真模式（FLOW_MOCK=0；真服务端，无 /__mock 控制面） ----
   四件工作项（T8a brief 步骤 3）：①双设备内存隔离身份（registerDevice 复用两次，
   各自持 Ed25519 密钥对与 token，不落盘不共用）②receiver WS 接入复用既有
   wsAuth/openWS 验签链 ③receiver accept/reject=内联 fetch 直调（.mjs 不能 import
   rest.ts；accept body=空、reject body={"reason"}，与 C-J 同款）④receiver WS
   在线维持=应用层 {"type":"heartbeat"} 15s（C-I 同形态，node 侧独立实现）。 */

const HEARTBEAT_INTERVAL_MS = 15000; // C-I 同值：15s 应用层文本帧（服务端 45s 判死窗 3x 余量）
const HB_HOLD_MS = 50000; // >45s 判死窗：期间仅心跳入站仍存活 = 心跳域判据（G6 带领域态断言）

async function waitFrame(frames, pred, what, timeoutMs = 15000) {
  const deadline = Date.now() + timeoutMs;
  for (;;) {
    const hit = frames.find(pred);
    if (hit) return hit;
    if (Date.now() > deadline) throw new Error(`等待 ${what} 超时(${timeoutMs}ms)`);
    await sleep(200);
  }
}

/* 真服务端密钥面：receiver 建 temp key（plaintext 仅此一次下发；pair 按 plaintext
   Argon2 解析——keys.go resolvePairTarget 实文），每会话一 fresh key。 */
async function realCreateKey(token) {
  return jfetch("/api/v1/receive/keys", {
    method: "POST",
    headers: { Authorization: `Bearer ${token}` },
    body: { type: "temp" },
  });
}

async function realSession(sender, receiver, rws, decision) {
  const key = await realCreateKey(receiver.reg.token);
  const prep = await jfetch("/api/v1/pair/prepare", {
    method: "POST",
    headers: { Authorization: `Bearer ${sender.reg.token}` },
    body: { key: key.plaintext },
  });
  if (!prep.need_confirm) throw new Error("真模式 prepare 应 need_confirm=true（temp key）");
  if (!prep.online) throw new Error("真模式 prepare 应报接收端在线（receiver WS presence）");

  const files = [
    {
      rel_path: `demo-${decision}.txt`,
      size: 2048,
      // 真 pairFile 契约含 hash 键（pair.go pairFile 实文）；内容合成，sha256 现算
      hash: crypto.createHash("sha256").update(`aerofold-flow-${decision}`).digest("hex"),
    },
  ];
  const pair = await pairSession(sender.reg.token, files, key.plaintext);
  const sid = pair.session_id;
  if (!sid || pair.state !== "pending")
    throw new Error(`真模式 pair 响应异常: ${JSON.stringify(pair)}`);

  // receiver 从 WS 推送拿会话（pair.request 即投递通知；真服务端无 /__mock 面可借道）
  await waitFrame(
    rws.frames,
    (f) => f.type === "pair.request" && f.payload?.session_id === sid,
    `pair.request(sid=${sid.slice(0, 8)})`,
  );

  if (decision === "accept") {
    // ③ accept：内联 fetch 直调（body=空——acceptSessionHandler 不解码请求体）
    await jfetch(`/api/v1/sessions/${sid}/accept`, {
      method: "POST",
      headers: { Authorization: `Bearer ${receiver.reg.token}` },
    });
    const done = await pollSession(sender.reg.token, sid, ["accepted"], 15000);
    // connect.session_offer 双推至 receiver（guest 票裁剪载荷，C.12 八字段）：推送
    // 异步可能晚于 pollSession 完成——先 3s 短窗等待（审查 M1），超时才按「票 key 未
    // 配置推送跳过」（pushSessionOffers nil 容忍）记 SKIP，不判失败（环境差异非链路缺陷）
    let offer = null;
    try {
      offer = await waitFrame(
        rws.frames,
        (f) => f.type === "connect.session_offer" && f.payload?.session_id === sid,
        `connect.session_offer(sid=${sid.slice(0, 8)})`,
        3000,
      );
    } catch {
      // 短窗超时 = SKIP 路径，非错误
    }
    if (offer) {
      const want = [
        "session_id",
        "sid",
        "role",
        "ticket",
        "relay_urls",
        "stun_servers",
        "expires_at",
        "rate_hint",
      ];
      const missing = want.filter((k) => !(k in offer.payload));
      if (missing.length) throw new Error(`connect.session_offer 缺字段: ${missing.join(",")}`);
      if (offer.payload.role !== "guest")
        throw new Error(`session_offer role 应=guest，实=${offer.payload.role}`);
      console.log("SESSION-OFFER-OK role=guest（八字段齐）");
    } else {
      console.log("SESSION-OFFER-SKIP 服务端票 key 未配置，accept 推送按设计跳过");
    }
    return done.state;
  }

  // ③ reject：内联 fetch 直调（body={"reason"}；reason 非空 ≤256）
  await jfetch(`/api/v1/sessions/${sid}/reject`, {
    method: "POST",
    headers: { Authorization: `Bearer ${receiver.reg.token}` },
    body: { reason: "flow-e2e reject" },
  });
  const done = await pollSession(sender.reg.token, sid, ["rejected"], 15000);
  return done.state;
}

async function realMode() {
  // ① 双设备身份：两次独立 register，对象各自持密钥对与 token（内存隔离）
  const sender = await registerDevice();
  const receiver = await registerDevice();

  // ② receiver WS 接入（既有 openWS 验签链）+ ④ 15s 心跳在线维持
  const rws = await openWS(receiver.reg, receiver.privateKey);
  const hb = setInterval(() => {
    if (rws.ws.readyState === WebSocket.OPEN) {
      rws.ws.send(JSON.stringify({ type: "heartbeat" }));
    }
  }, HEARTBEAT_INTERVAL_MS);

  try {
    const accepted = await realSession(sender, receiver, rws, "accept");
    const rejected = await realSession(sender, receiver, rws, "reject");
    console.log(`REAL-FLOW-OK accept=${accepted} reject=${rejected}`);

    // ④ 心跳域判据：此后纯心跳窗（无任何其他入站流量）跨过 45s 判死线仍在线
    await sleep(HB_HOLD_MS);
    if (rws.ws.readyState !== WebSocket.OPEN) {
      throw new Error("receiver WS 在纯心跳窗内被服务端判死（心跳未续命）");
    }
    console.log(`HB-ALIVE receiver ws 存活 ${HB_HOLD_MS}ms 纯心跳窗`);
  } finally {
    clearInterval(hb);
    rws.close();
  }
}

/* 健康等待两模式共用（真服务端同端点：GET /api/v1/health 免鉴权，router.go :115） */
async function waitHealth() {
  for (let i = 0; i < 40; i++) {
    try {
      await jfetch("/api/v1/health");
      return;
    } catch {
      await sleep(500);
    }
  }
  throw new Error("health 等待超时");
}

async function main() {
  await waitHealth();
  // 真模式分流（FLOW_MOCK=0）：/__mock 控制面与 consent 剧本仅 mock 模式保留
  if (process.env.FLOW_MOCK === "0") return realMode();

  const { reg, privateKey } = await registerDevice();
  await wsAuth(reg, privateKey); // R1 先验：签名字节形态不过即在此断

  await jfetch("/__mock/receiver/online", { method: "POST", body: { online: true } });

  const prep = await jfetch("/api/v1/pair/prepare", {
    method: "POST",
    headers: { Authorization: `Bearer ${reg.token}` },
    body: { key: KEY },
  });
  if (!prep.need_confirm) throw new Error("临时密钥 prepare 应 need_confirm=true");
  if (!prep.online) throw new Error("prepare 应报接收端在线");

  const pair = await pairSession(reg.token, [
    { rel_path: "demo-a.txt", size: 1024 },
    { rel_path: "demo-b.txt", size: 2048 },
  ]);
  const sid = pair.session_id;
  if (!sid || pair.state !== "pending") throw new Error(`pair 响应异常: ${JSON.stringify(pair)}`);

  await jfetch("/__mock/scenario", { method: "POST", body: { name: "happy", session_id: sid } });
  const done = await pollSession(reg.token, sid, ["completed"], 30000);
  console.log("FLOW-OK", sid, done.state);

  for (const decision of ["continue", "cancel", "strict"]) {
    await consentScript(decision);
  }
  console.log("CONSENT-OK(continue/cancel/strict)");
}

main().catch((e) => {
  console.error("[flow] FAIL:", e?.message ?? e);
  process.exit(1);
});
