/* e2e API 全链路自证（node 侧；页面级演示走 src/demo/demoRun.ts，T5）。
   覆盖：register → WS 首帧验签先验（R1）→ receiver online → prepare/pair（临时密钥）
   → happy 场景 → 轮询至 completed → FLOW-OK。
   mock 生命周期由调用方自带（plan 通则⑤）：run_in_background 起 go run . → 测 → taskkill。 */
import crypto from "node:crypto";

const BASE = "http://127.0.0.1:8091";
const KEY = "AF7K-2M9Q";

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

async function registerDevice() {
  const { publicKey, privateKey } = crypto.generateKeyPairSync("ed25519");
  const jwk = publicKey.export({ format: "jwk" });
  // JWK x = base64url(raw 32B)；mock 侧 Std/RawStd 双解码，这里转 std 带 padding
  const pubB64 = Buffer.from(jwk.x, "base64url").toString("base64");
  const reg = await jfetch("/api/v1/devices/register", {
    method: "POST",
    body: { public_key: pubB64, platform: "windows", name: "AeroFold-UI" },
  });
  return { reg, privateKey };
}

/* WS 首帧验签的 node 侧先验（R1）：签名字节 = server_nonce 字符串原文 UTF-8 字节，
   对齐 client-mock/internal/api/ws.go wsAuth：ed25519.Verify(pub, []byte(dev.Nonce), sig)。 */
function wsAuth(reg, privateKey) {
  return new Promise((resolve, reject) => {
    const ws = new WebSocket(`ws://127.0.0.1:8091/api/v1/ws`);
    let settled = false;
    const settle = (fn, v) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      try { ws.close(); } catch { /* 已关 */ }
      fn(v);
    };
    const timer = setTimeout(() => settle(reject, new Error("ws auth 超时(5s)")), 5000);
    ws.onerror = () => settle(reject, new Error("ws 连接失败"));
    ws.onopen = () => {
      // 签名材料 = nonce 字符串原文字节（非 hex 解码），base64 std
      const sig = crypto.sign(null, Buffer.from(reg.server_nonce, "utf8"), privateKey).toString("base64");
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

async function pairSession(token, files) {
  return jfetch("/api/v1/pair", {
    method: "POST",
    headers: { Authorization: `Bearer ${token}`, "Idempotency-Key": crypto.randomUUID() },
    body: { key: KEY, files, ipv6_enabled: true },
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
  throw new Error(`轮询超时: 30s 内未到 [${wantStates.join("|")}]，末态=${last?.state}`);
}

/* 建连 + 首帧验签 + 帧收集（strict 剧本抓 connect.failed 用）。resolve 于 device.authed。 */
async function openWS(reg, privateKey) {
  const ws = new WebSocket(`ws://127.0.0.1:8091/api/v1/ws`);
  const frames = [];
  await new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error("ws auth 超时(5s)")), 5000);
    ws.onopen = () => {
      const sig = crypto.sign(null, Buffer.from(reg.server_nonce, "utf8"), privateKey).toString("base64");
      ws.send(JSON.stringify({ type: "device.auth", payload: { device_id: reg.device_id, sig } }));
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
  return { frames, close: () => { try { ws.close(); } catch { /* 已关 */ } } };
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

async function main() {
  await (async function waitHealth() {
    for (let i = 0; i < 40; i++) {
      try {
        await jfetch("/api/v1/health");
        return;
      } catch {
        await sleep(500);
      }
    }
    throw new Error("mock health 等待超时");
  })();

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
