/* demo 驱动器 — 仅 ?demo=N 时由 main.tsx 动态 import；非 demo 路径零自动动作。
   mock 剧本，生产传输链见 send-event（U-C-03 C-6 退场闸：生产路径零 mock 调用）。
   定位一律走 [data-demo=...]；断言失败 = throw（录证以 DEMO:FAIL 标题 + console 可见）。
   剧本：1=happy 2=degraded 知情三选(continue) 3=负路径（>9 整批拒 + 目录拒）。
   依据 U-UI-01 R8：OS 级合成输入对 WebView2 失效 → 页内合成 DataTransfer drop 走真实 handler。 */

import { useSessionStore } from "../state/store";
import { mockReceiverOnline, runScenario } from "../lib/api/rest";

const KEY = "AF7K-2M9Q";
const MSG_TOO_MANY = "单次最多 9 个文件";
const MSG_DIR = "暂不支持文件夹";

const sleep = (ms: number) => new Promise<void>((r) => window.setTimeout(r, ms));

/* 关键步标记：document.title = "DEMO:<step>"；每步间隔 ≥800ms 保证录证可读 */
async function step(title: string): Promise<void> {
  document.title = `DEMO:${title}`;
  console.info("[demo]", `DEMO:${title}`);
  await sleep(800);
}

function q(selector: string): HTMLElement {
  const el = document.querySelector(selector);
  if (!el) throw new Error(`demo 定位失败: ${selector}`);
  return el as HTMLElement;
}

function textOf(selector: string): string {
  return q(selector).textContent ?? "";
}

/* 页内合成 drop：DataTransfer 携带 File 走真实 React onDrop handler */
async function dropFiles(files: File[]): Promise<void> {
  const dz = q('[data-demo="dropzone"]');
  const dt = new DataTransfer();
  for (const f of files) dt.items.add(f);
  dz.dispatchEvent(new DragEvent("drop", { bubbles: true, cancelable: true, dataTransfer: dt }));
  await sleep(120);
}

/* React 受控 input 填值：native setter 绕过值拦截 + input 事件触发 onChange */
function fillKey(value: string): void {
  const el = q('[data-demo="key"]') as HTMLInputElement;
  const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")?.set;
  setter?.call(el, value);
  el.dispatchEvent(new Event("input", { bubbles: true }));
}

async function waitState(states: string[], timeoutMs = 30000): Promise<void> {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (states.includes(useSessionStore.getState().state)) return;
    await sleep(200);
  }
  throw new Error(
    `等待 state [${states.join("|")}] 超时（当前 ${useSessionStore.getState().state}）`,
  );
}

/* 剧本 A（?demo=1）happy：上线→drop 2 文件→填密钥→发送→runScenario happy→completed */
async function scenarioA(): Promise<void> {
  await mockReceiverOnline(true); // 控制面上线，会同步广播 device.presence 到 WS
  await step("receiver-online");
  await dropFiles([
    new File([new Uint8Array(1024)], "demo-a.txt"),
    new File([new Uint8Array(2048)], "demo-b.txt"),
  ]);
  await step("files-dropped");
  fillKey(KEY);
  await step("key-filled");
  q('[data-demo="send"]').click(); // 真实 handler：prepare → pair → pending
  await waitState(["pending"]);
  await step("pair-pending");
  const sessionId = useSessionStore.getState().sessionId;
  if (!sessionId) throw new Error("pair 后 sessionId 缺失");
  await runScenario("happy", sessionId);
  await step("scenario-happy");
  await waitState(["completed"]);
  await step("completed");
}

/* 剧本 B（?demo=2）degraded：等 awaiting_consent → 知情框点「继续」→ completed */
async function scenarioB(): Promise<void> {
  await mockReceiverOnline(true);
  await step("receiver-online");
  await dropFiles([new File([new Uint8Array(4096)], "demo-c.txt")]);
  await step("files-dropped");
  fillKey(KEY);
  await step("key-filled");
  q('[data-demo="send"]').click();
  await waitState(["pending"]);
  await step("pair-pending");
  const sessionId = useSessionStore.getState().sessionId;
  if (!sessionId) throw new Error("pair 后 sessionId 缺失");
  await runScenario("degraded", sessionId);
  await step("scenario-degraded");
  await waitState(["awaiting_consent"]); // 知情框受控 open 弹出
  await step("consent-dialog-open");
  q('[data-demo="consent-continue"]').click();
  await step("consent-continue");
  await waitState(["completed"]);
  await step("completed");
}

/* 剧本 C（?demo=3）负路径：drop 10 文件 → 整批拒文案；再 drop 目录项 → 目录拒文案 */
async function scenarioC(): Promise<void> {
  await step("negative-start");
  const ten = Array.from({ length: 10 }, (_, i) => new File([new Uint8Array(16)], `f${i}.txt`));
  await dropFiles(ten);
  const tooMany = textOf('[data-demo="reject-reason"]');
  if (!tooMany.includes(MSG_TOO_MANY)) throw new Error(`>9 整批拒绝文案不符: "${tooMany}"`);
  await step("too-many-rejected");

  // 目录项无法 OS 级合成（R8），临时替换 webkitGetAsEntry 供给目录形态，仍走真实 drop handler
  const proto = DataTransferItem.prototype as unknown as {
    webkitGetAsEntry: () => unknown;
  };
  const original = proto.webkitGetAsEntry;
  proto.webkitGetAsEntry = () => ({
    isDirectory: true,
    file: (cb: (f: File) => void) => cb(new File([], "demo-dir")),
  });
  try {
    await dropFiles([new File([new Uint8Array(8)], "whatever.txt")]);
  } finally {
    proto.webkitGetAsEntry = original;
  }
  const dirMsg = textOf('[data-demo="reject-reason"]');
  if (!dirMsg.includes(MSG_DIR)) throw new Error(`目录拒绝文案不符: "${dirMsg}"`);
  await step("dir-rejected");
}

export function run(demo: string): void {
  void (async () => {
    try {
      if (demo === "1") await scenarioA();
      else if (demo === "2") await scenarioB();
      else if (demo === "3") await scenarioC();
      else throw new Error(`未知 demo 剧本: ${demo}`);
      document.title = "DEMO:DONE";
      console.info("[demo] 剧本完成");
    } catch (err) {
      document.title = "DEMO:FAIL";
      console.error("[demo] 剧本失败:", err);
      throw err;
    }
  })();
}
