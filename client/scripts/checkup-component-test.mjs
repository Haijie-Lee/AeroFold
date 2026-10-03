/* CheckupScreen 组件断言脚本（PC-02 C7/UI-17）——前端零测试框架（package.json scripts
   首跑核实：无 test/vitest/jest 面，UI-01..05 先例口径=「tsc+手工 DOM 断言脚本」；
   禁引入 vitest 等新依赖，UI-01 G4 逐字）。
   形态：npx tsc 把被测面（CheckupScreen.tsx + lib/checkup.ts 及其传递依赖）编译到
   临时目录（CJS），再以 react-dom/server renderToStaticMarkup 出 HTML 串做 DOM
   断言（renderToStaticMarkup 不跑 effect——Tauri invoke/listen 零触达，node 纯净）。
   TDD 纪律：本脚本先于实现见红（桩实现断言失败），GREEN 以本脚本全 PASS 判。 */
import { spawnSync } from "node:child_process";
import { mkdirSync, rmSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const CLIENT_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const ENTRY = join(CLIENT_ROOT, "src", "screens", "CheckupScreen.tsx");

// ---- 1) tsc 编译被测面（文件列表模式下 tsconfig.json 不生效，CLI 旗标单源） ----
// 产物落 node_modules/.cache（临时清建）：裸依赖沿父目录链解析到 client/node_modules，
// 与本脚本的 react require 恒同副本（系统临时目录会触发双 React——hook 调用崩，
// 2026-10-02 首跑实证），跑完即删
const outDir = join(CLIENT_ROOT, "node_modules", ".cache", "checkup-component-test");
rmSync(outDir, { recursive: true, force: true });
mkdirSync(outDir, { recursive: true });
const tsc = spawnSync(
  "npx",
  [
    "tsc",
    "--outDir",
    outDir,
    "--rootDir",
    join(CLIENT_ROOT, "src"),
    "--module",
    "commonjs",
    "--moduleResolution",
    "node",
    "--target",
    "ES2022",
    "--lib",
    "ES2022,DOM,DOM.Iterable",
    "--jsx",
    "react-jsx",
    "--strict",
    "--esModuleInterop",
    "--skipLibCheck",
    ENTRY,
  ],
  { cwd: CLIENT_ROOT, encoding: "utf8", shell: true },
);
if (tsc.status !== 0) {
  console.error(tsc.stdout);
  console.error(tsc.stderr);
  console.error("FAIL <compile> 被测面 tsc 编译失败");
  process.exit(1);
}

// ---- 2) 装载编译产物（CJS require：react/zustand/@tauri-apps/api 均带 CJS 出口） ----
const require2 = createRequire(import.meta.url);
const React = require2(join(CLIENT_ROOT, "node_modules", "react"));
// zustand v5 的 useSyncExternalStore server 快照恒取 getInitialState（SSR 语义）——
// renderToStaticMarkup 属服务端渲染，整屏门控测试需现态快照：本进程内把 server 快照
// 换成 getSnapshot（仅测试进程，生产零影响）。必须在装载 zustand 消费模块前打补丁。
const origUseSES = React.useSyncExternalStore;
React.useSyncExternalStore = (subscribe, getSnapshot) =>
  origUseSES(subscribe, getSnapshot, getSnapshot);
const { renderToStaticMarkup } = require2(
  join(CLIENT_ROOT, "node_modules", "react-dom", "server.node"),
);
const screen = require2(join(outDir, "screens", "CheckupScreen.js"));
const lib = require2(join(outDir, "lib", "checkup.js"));
const store = require2(join(outDir, "state", "store.js"));

const h = (el) => renderToStaticMarkup(el);

// ---- 3) 微型断言 harness ----
let failed = 0;
let passed = 0;
/** 单用例：PASS/FAIL 逐行出（GREEN 判绿行证据形态）。 */
function t(name, fn) {
  try {
    fn();
    passed += 1;
    console.log(`PASS ${name}`);
  } catch (e) {
    failed += 1;
    console.error(`FAIL ${name}\n  ${e && e.message ? e.message : String(e)}`);
  }
}
function assert(cond, msg) {
  if (!cond) throw new Error(msg || "assertion failed");
}

// ---- 4) 夹具（合成 DTO，形态对齐壳 checkup.rs DTO serde 平铺面） ----
const bucket = (perSecond) => ({
  per_second: perSecond,
  bytes_total: perSecond.reduce((a, b) => a + b, 0),
});
const MB = 1024 * 1024;
/** 基准报告：双腿对称 1000 B/s 平稳 + 环回 500 B/s（各用例按 overlay 覆写）。 */
function report(over = {}) {
  return {
    layer_a: {
      ipv4_private: ["192.168.1.10"],
      ipv6_gua: [],
      mtu: 1500,
      default_route: "203.0.113.7",
      udp_outbound: true,
      signaling_rtt_ms: 23,
      nat_type: "full_cone",
      cgnat: false,
      multi_nat_heuristic: null,
    },
    layer_b: {
      results: [{ addr: "203.0.113.9:50001", reachable: true, rtt_ms: 42, punch_time_ms: 88 }],
      budget_exhausted: false,
    },
    layer_c: {
      send_to_recv: bucket(new Array(30).fill(1000)),
      recv_to_send: bucket(new Array(30).fill(1000)),
      relay_loop: bucket(new Array(30).fill(500)),
      probe_selfharm_note: false,
    },
    meta: {
      started_ms: 0,
      duration_ms: 70000,
      tier: "deep",
      bytes_up_est: 30000,
      bytes_down_est: 30000,
    },
    ...over,
  };
}
const flat = (v) => new Array(30).fill(v);
/** n 格定长段（桶窗口夹具：30 格=5+10+15 精确切窗）。 */
const seg = (n, v) => new Array(n).fill(v);
/** 前半 high 后半 low 的衰减序列（b1≠b3 的 QoS 判定夹具）。 */
const decaying = (high, low) => [...flat(high).slice(0, 15), ...flat(low).slice(0, 15)];

// ---- 5) 瓶颈映射规则表（表测试优先；两腿红锚=上行受限/下行受限） ----
t("规则表·上行受限：发送方向显著低于对向", () => {
  const v = lib.diagnoseBottleneck(
    report({
      layer_c: {
        send_to_recv: bucket(flat(400)),
        recv_to_send: bucket(flat(1000)),
        relay_loop: bucket(flat(500)),
        probe_selfharm_note: false,
      },
    }),
  );
  assert(v.id === "uplink_limited", `期望 uplink_limited，得 ${v.id}`);
  assert(v.label === "上行受限", `期望 label 上行受限，得 ${v.label}`);
});
t("规则表·下行受限：对向显著低于发送方向", () => {
  const v = lib.diagnoseBottleneck(
    report({
      layer_c: {
        send_to_recv: bucket(flat(1000)),
        recv_to_send: bucket(flat(300)),
        relay_loop: bucket(flat(500)),
        probe_selfharm_note: false,
      },
    }),
  );
  assert(v.id === "downlink_limited", `期望 downlink_limited，得 ${v.id}`);
});
t("规则表·QoS 限速：双腿对称但后段明显衰减", () => {
  const v = lib.diagnoseBottleneck(
    report({
      layer_c: {
        send_to_recv: bucket(decaying(1000, 200)),
        recv_to_send: bucket(decaying(1000, 200)),
        relay_loop: bucket(flat(500)),
        probe_selfharm_note: false,
      },
    }),
  );
  assert(v.id === "qos_throttle", `期望 qos_throttle，得 ${v.id}（${v.label}）`);
});
t("规则表·中继三角：直连双腿优于环回时瓶颈在中继路径", () => {
  const v = lib.diagnoseBottleneck(
    report({
      layer_c: {
        send_to_recv: bucket(flat(1000)),
        recv_to_send: bucket(flat(1000)),
        relay_loop: bucket(flat(100)),
        probe_selfharm_note: false,
      },
    }),
  );
  assert(v.id === "relay_path", `期望 relay_path，得 ${v.id}`);
});
t("规则表·对称满速无衰减 → 未见明显瓶颈", () => {
  const v = lib.diagnoseBottleneck(report());
  assert(v.id === "none", `期望 none，得 ${v.id}`);
});
t("规则表·磁盘行定义保留但永不触发出件（A-5 挂起口径）", () => {
  const disk = lib.BOTTLENECK_RULES.find((r) => r.id === "disk");
  assert(disk !== undefined, "规则表必须保留 disk 行定义（挂起不删）");
  assert(disk.enabled === false, "disk 行必须 enabled=false（无数据源不可证伪，禁出件）");
  // 极端夹具全扫：任何 ctx 都不得出 disk 判定
  const ctxs = [
    {
      upBytesPerSec: 0,
      downBytesPerSec: 0,
      relayBytesPerSec: null,
      upDecayRatio: null,
      downDecayRatio: null,
    },
    {
      upBytesPerSec: 1,
      downBytesPerSec: 10000,
      relayBytesPerSec: 10000,
      upDecayRatio: 0.01,
      downDecayRatio: 1,
    },
    {
      upBytesPerSec: 10000,
      downBytesPerSec: 1,
      relayBytesPerSec: 1,
      upDecayRatio: 1,
      downDecayRatio: 0.01,
    },
  ];
  for (const c of ctxs) {
    const hit = lib.BOTTLENECK_RULES.filter((r) => r.enabled && r.when(c));
    assert(
      hit.every((r) => r.id !== "disk"),
      `disk 行被触发：${hit.map((r) => r.id).join(",")}`,
    );
  }
});

// ---- 6) 进度四态渲染（进度面板组件） ----
t("进度渲染·running=探测中 / 未开始=待探测", () => {
  const out = h(
    React.createElement(screen.CheckupProgressPanel, {
      layers: { A: "running", B: null, C: null },
    }),
  );
  assert(out.includes("探测中"), `running 缺「探测中」: ${out}`);
  assert(out.includes("待探测"), `null 缺「待探测」: ${out}`);
});
t("进度渲染·ok=正常", () => {
  const out = h(
    React.createElement(screen.CheckupProgressPanel, {
      layers: { A: "ok", B: "ok", C: "ok" },
    }),
  );
  assert(out.includes("正常"), `ok 缺「正常」: ${out}`);
});
t("进度渲染·degraded=受限", () => {
  const out = h(
    React.createElement(screen.CheckupProgressPanel, {
      layers: { A: "ok", B: "degraded", C: "degraded" },
    }),
  );
  assert(out.includes("受限"), `degraded 缺「受限」: ${out}`);
});
t("进度渲染·failed=失败", () => {
  const out = h(
    React.createElement(screen.CheckupProgressPanel, {
      layers: { A: "failed", B: null, C: null },
    }),
  );
  assert(out.includes("失败"), `failed 缺「失败」: ${out}`);
});

// ---- 7) 报告卡四区（FR-9.9①-④）+ 并列 + 三态 + 磁盘零出件（渲染级） ----
t("报告卡·reachable 三态诚实呈现（可达/不可达/未定）", () => {
  const r = report({
    layer_b: {
      results: [
        { addr: "203.0.113.9:50001", reachable: true, rtt_ms: 42, punch_time_ms: 88 },
        { addr: "203.0.113.9:50002", reachable: false, rtt_ms: null, punch_time_ms: null },
        { addr: "203.0.113.9:50003", reachable: null, rtt_ms: null, punch_time_ms: null },
      ],
      budget_exhausted: false,
    },
  });
  const out = h(React.createElement(screen.CheckupReportCard, { report: r, pendingBytes: 0 }));
  assert(out.includes("可达"), "缺「可达」");
  assert(out.includes("不可达"), "缺「不可达」");
  assert(out.includes("未定"), "null 缺「未定」（三态诚实）");
  assert(/data-reachable="true"/.test(out), '缺 data-reachable="true"');
  assert(/data-reachable="false"/.test(out), '缺 data-reachable="false"');
  assert(/data-reachable="null"/.test(out), '缺 data-reachable="null"');
});
t("报告卡·预算耗尽标注（undetermined 归因面）", () => {
  const r = report({ layer_b: { results: [], budget_exhausted: true } });
  const out = h(React.createElement(screen.CheckupReportCard, { report: r, pendingBytes: 0 }));
  assert(out.includes("预算耗尽"), "缺「预算耗尽」标注");
});
t("报告卡·relay_loop=null：直连腿仍在+对照腿缺席诚实标注", () => {
  const r = report({
    layer_c: {
      send_to_recv: bucket(flat(1000)),
      recv_to_send: bucket(flat(1000)),
      relay_loop: null,
      probe_selfharm_note: false,
    },
  });
  const out = h(React.createElement(screen.CheckupReportCard, { report: r, pendingBytes: 0 }));
  assert(out.includes("直连"), "relay_loop=null 时直连腿必须仍显");
  assert(out.includes("对照腿缺席"), "缺「对照腿缺席」标注");
});
t("报告卡·直连中继同卡并列（两腿齐显，FR-9.14）", () => {
  const out = h(
    React.createElement(screen.CheckupReportCard, { report: report(), pendingBytes: 0 }),
  );
  assert(out.includes("直连"), "缺直连腿");
  assert(out.includes("中继环回"), "缺中继环回腿");
});
t("报告卡·瓶颈区渲染判定文案", () => {
  const r = report({
    layer_c: {
      send_to_recv: bucket(flat(400)),
      recv_to_send: bucket(flat(1000)),
      relay_loop: bucket(flat(500)),
      probe_selfharm_note: false,
    },
  });
  const out = h(React.createElement(screen.CheckupReportCard, { report: r, pendingBytes: 0 }));
  assert(out.includes("上行受限"), "瓶颈区缺判定文案「上行受限」");
});
t("报告卡·磁盘行永不输出（极端报告渲染面零「磁盘」字样）", () => {
  const r = report({
    layer_c: {
      send_to_recv: bucket(flat(1)),
      recv_to_send: bucket(flat(10000)),
      relay_loop: bucket(flat(10000)),
      probe_selfharm_note: true,
    },
  });
  const out = h(React.createElement(screen.CheckupReportCard, { report: r, pendingBytes: 0 }));
  assert(!out.includes("磁盘"), "渲染面出现「磁盘」——违反 A-5 挂起口径");
});
t("报告卡·预计耗时=待发总量÷推荐吞吐（FR-9.9③）", () => {
  // send_to_recv 平稳 1 MB/s，待发 60MB → 约 60 秒
  const r = report({
    layer_c: {
      send_to_recv: bucket(flat(MB)),
      recv_to_send: bucket(flat(MB)),
      relay_loop: null,
      probe_selfharm_note: false,
    },
  });
  const out = h(
    React.createElement(screen.CheckupReportCard, { report: r, pendingBytes: 60 * MB }),
  );
  assert(out.includes("60 秒"), `缺「60 秒」ETA: ${out}`);
});
t("报告卡·无 Layer C 实测 → 预计耗时诚实缺席", () => {
  const r = report({ layer_c: null });
  const out = h(
    React.createElement(screen.CheckupReportCard, { report: r, pendingBytes: 60 * MB }),
  );
  assert(out.includes("无实测"), "缺「无实测」诚实缺席文案");
});
t("报告卡·自伤提示（probe_selfharm_note=true 出警示行）", () => {
  const r = report();
  r.layer_c.probe_selfharm_note = true;
  const out = h(React.createElement(screen.CheckupReportCard, { report: r, pendingBytes: 0 }));
  assert(out.includes("自伤") || out.includes("低估"), "缺探测自伤警示行");
});
t("报告卡·可复制锚（JSON+人读双段）", () => {
  const out = h(
    React.createElement(screen.CheckupReportCard, { report: report(), pendingBytes: 0 }),
  );
  assert(/data-checkup="copy"/.test(out), "缺复制按钮 data-checkup=copy 锚");
});

// ---- 8) 桶聚合与衰减文本化（纯函数） ----
t("桶聚合·b1/b2/b3 半开区间口径（[0,5)/[5,15)/[15,30)）", () => {
  const agg = lib.aggregateBuckets([
    ...seg(5, 5), // cells 0..4 → b1=5
    ...seg(10, 10), // cells 5..14 → b2=10
    ...seg(15, 15), // cells 15..29 → b3=15
  ]);
  assert(agg.b1 === 5 && agg.b2 === 10 && agg.b3 === 15, `得 ${JSON.stringify(agg)}`);
});
t("桶聚合·不足 30 格按 0 补齐", () => {
  const agg = lib.aggregateBuckets([6, 6, 6, 6, 6]);
  assert(agg.b1 === 6 && agg.b2 === 0 && agg.b3 === 0, `得 ${JSON.stringify(agg)}`);
});
t("衰减文本化·平稳/衰减两态可辨", () => {
  assert(lib.decayNarrative(flat(100)).includes("平稳"), "平稳序列缺「平稳」");
  assert(lib.decayNarrative(decaying(1000, 200)).includes("衰减"), "衰减序列缺「衰减」");
});

// ---- 9) 档位缺省勾选 + ETA + 人读 + 确认闸（纯函数） ----
t("档位缺省·<50MB→fast、≥50MB→deep（FR-9.13 阈值常量 50*1024*1024）", () => {
  assert(lib.DEEP_TIER_THRESHOLD_BYTES === 50 * 1024 * 1024, "阈值常量值不符");
  assert(lib.defaultTier(0) === "fast", "0 → fast");
  assert(lib.defaultTier(50 * MB - 1) === "fast", "<50MB → fast");
  assert(lib.defaultTier(50 * MB) === "deep", "≥50MB → deep");
});
t("按档静态前置成本文案两档齐备（NFR-2.9）", () => {
  assert(lib.TIER_COST_NOTE.fast.includes("流量"), "fast 文案缺流量面");
  assert(lib.TIER_COST_NOTE.deep.includes("流量"), "deep 文案缺流量面");
});
t("蜂窝二次确认闸·metered∧deep 才弹（unknown 按计量）", () => {
  assert(lib.confirmNeeded({ metered: true }, "deep") === true, "metered+deep 应弹");
  assert(lib.confirmNeeded({ metered: true }, "fast") === false, "metered+fast 不弹");
  assert(lib.confirmNeeded({ metered: false }, "deep") === false, "非计量不弹");
});
t("预计耗时格式化·秒/分钟分段", () => {
  assert(lib.formatEta(90 * MB, MB) === "约 90 秒", `得 ${lib.formatEta(90 * MB, MB)}`);
  assert(lib.formatEta(120 * MB, MB).includes("分钟"), "≥2 分钟应出分钟面");
  assert(lib.formatEta(60 * MB, 0) === "", "吞吐 0 → 空串（诚实缺席）");
});
t("人读报告·含推荐与瓶颈面（可复制文本的人读半边）", () => {
  const text = lib.reportToHuman(report());
  assert(text.includes("链路体检"), "缺标题行");
  assert(text.includes("推荐"), "缺推荐区");
  assert(text.includes("未见明显瓶颈"), "缺瓶颈判定行");
});

// ---- 10) 整屏门控（transferring 置灰 F-1 / 无会话诚实提示 / 默认快速档文案） ----
function renderScreen() {
  return h(React.createElement(screen.CheckupScreen));
}
function runBtnTag(out) {
  const m = out.match(/<button[^>]*data-checkup="run"[^>]*>/);
  assert(m !== null, `整屏缺 run 按钮锚: ${out.slice(0, 400)}`);
  return m[0];
}
t("整屏·会话 transferring → run 按钮置灰（F-1 主防线）", () => {
  store.useSessionStore.getState().set({ state: "transferring" });
  try {
    const out = renderScreen();
    assert(runBtnTag(out).includes("disabled"), "transferring 态 run 按钮未置灰");
  } finally {
    store.useSessionStore.getState().set({ state: "idle" });
  }
});
t("整屏·空闲态 run 按钮可用+无会话仅画像诚实提示", () => {
  store.useSessionStore.getState().set({ state: "idle", sessionId: null });
  const out = renderScreen();
  assert(!runBtnTag(out).includes("disabled"), "空闲态 run 按钮不应置灰");
  assert(out.includes("仅测本机网络画像"), "无会话缺 Layer A-only 诚实提示");
});
t("整屏·默认档=快速档（空待发总量）且前置成本文案在屏", () => {
  store.useSessionStore.getState().set({ state: "idle", sessionId: null });
  const out = renderScreen();
  assert(out.includes("快速档"), "缺快速档默认勾选面");
  assert(out.includes("前置成本"), "缺前置成本文案行");
});

// ---- 收口 ----
rmSync(outDir, { recursive: true, force: true });
console.error(`\n${passed} passed, ${failed} failed`);
process.exit(failed === 0 ? 0 : 1);
