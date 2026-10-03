/* 链路体检展示层纯函数（PC-02 C7/UI-17）：DTO→文案的映射全部收口本模块——
   规则表常量驱动（瓶颈归属）、桶聚合半开区间口径（b1/b2/b3）、衰减曲线文本化、
   预计耗时、档位缺省勾选、人读报告。零 React 零 Tauri 依赖：组件测试脚本
   （scripts/checkup-component-test.mjs）可直接编译后断言。
   G3：消费 DTO=壳侧已封口面（checkup.rs tests 断言零 sid），本模块零新增标识字段。 */
import type { CheckupReportDto } from "./api/invoke";

/** UI 档位（radio/缺省勾选/确认闸本地词汇 fast|deep）。
 *  注意：DTO meta.tier 是引擎值域 "fast"|"full"|"layer_a_only"（C4 三值），
 *  与 UI 词汇不同——跨界面经 dtoTier() 归一（终审 Important-1：曾直比致
 *  deep 档报告头错标「快速档」）。 */
export type CheckupTier = "fast" | "deep";

/** DTO 引擎 tier → UI 档位归一（full=深度档；layer_a_only/fast→快速档面）。 */
export function dtoTier(tier: string): CheckupTier {
  return tier === "full" ? "deep" : "fast";
}

/** 50MB 阈值（FR-9.13：待发总量<50MB 默认快速档、≥50MB 默认深度档；契约常量逐字）。 */
export const DEEP_TIER_THRESHOLD_BYTES = 50 * 1024 * 1024;

/** 桶聚合（plan Layer C 行口径逐字）：b1=Σ[0..5)÷5、b2=Σ[5..15)÷10、b3=Σ[15..30)÷15
    半开区间字节/秒均值；不足 30 格按 0 补齐（引擎侧补零口径的展示层防御重申）。 */
export interface BucketAgg {
  b1: number;
  b2: number;
  b3: number;
}

const cell = (perSecond: number[], i: number): number =>
  i < perSecond.length && Number.isFinite(perSecond[i]) ? perSecond[i] : 0;

export function aggregateBuckets(perSecond: number[]): BucketAgg {
  const sum = (from: number, to: number): number => {
    let s = 0;
    for (let i = from; i < to; i++) s += cell(perSecond, i);
    return s;
  };
  // 分母按窗口宽固定（5/10/15）而非实采格数——引擎补零口径在展示层重申，短序列不放大均值
  return { b1: sum(0, 5) / 5, b2: sum(5, 15) / 10, b3: sum(15, 30) / 15 };
}

/** 衰减曲线文本化（FR-9.9：无图表，文本呈现前/中/后段均值与趋势判定；
    后段/前段 ≤0.7 判衰减、≥1.3 判上升，区间内=平稳）。 */
export function decayNarrative(perSecond: number[]): string {
  const agg = aggregateBuckets(perSecond);
  const f = (v: number): string => String(Math.round(v));
  let trend: string;
  if (agg.b1 <= 0) {
    trend = "前段无有效采样——趋势不可判";
  } else {
    const ratio = agg.b3 / agg.b1;
    trend =
      ratio <= 0.7
        ? "衰减（速率随时间下降，疑似被限速）"
        : ratio >= 1.3
          ? "上升（慢启动特征）"
          : "平稳";
  }
  return `前 5s 均值 ${f(agg.b1)} · 中 10s 均值 ${f(agg.b2)} · 后 15s 均值 ${f(agg.b3)} 字节/秒——趋势：${trend}`;
}

// ---- 瓶颈归属规则表（plan C7②：上行受限/QoS/下行按 Layer C 双向+中继三角推断；
//      规则表常量+组件测试；磁盘行定义保留但永不触发出件——A-5 钉口径） ----

/** 判定输入（展示层从 DTO 派生，规则表只看本面——表测试无需构 DTO）。 */
export interface BottleneckCtx {
  /** 发起侧发送方向聚合（send_to_recv b2，字节/秒）——数据传输主导方向。 */
  upBytesPerSec: number;
  /** 对端→本机方向聚合（recv_to_send b2，字节/秒）。 */
  downBytesPerSec: number;
  /** 中继环回聚合（relay_loop b2；null=对照腿缺席）。 */
  relayBytesPerSec: number | null;
  /** 后段/前段速率比（b3÷b1；null=前段均值为 0 不可判）。 */
  upDecayRatio: number | null;
  downDecayRatio: number | null;
}

export interface BottleneckVerdict {
  /** 稳定 id（测试锚/将来埋点用）；disk=本机磁盘写入。 */
  id: string;
  label: string;
  /** 归因理由（呈现于报告卡第二区，含数字依据）。 */
  reason: string;
}

export interface BottleneckRule {
  id: string;
  /** 磁盘行挂起闸（A-5）：磁盘侧测量信号未落（壳侧无落盘计时源），双向+中继三角
      不可证伪——enabled=false 的行 diagnoseBottleneck 永不触发出件，报告卡与复制面
      零「磁盘」字样。数据源落地批（触发=下次触及发送引擎 IO 面的批）翻转此位即可，
      规则语义不重写。 */
  enabled: boolean;
  label: string;
  when: (ctx: BottleneckCtx) => boolean;
  reason: (ctx: BottleneckCtx) => string;
}

// 阈值常量（表上方集中）：方向受限=一腿低于对向 60%；QoS=后段≤前段 70%；
// 中继三角=环回低于直连双腿较小者 50%。
const DIRECTION_LIMIT_RATIO = 0.6;
const QOS_DECAY_RATIO = 0.7;
const RELAY_TRIANGLE_RATIO = 0.5;

const pct = (v: number): string => `${Math.round(v * 100)}%`;
const bps = (v: number): string =>
  v >= 1024 * 1024
    ? `${(v / (1024 * 1024)).toFixed(1)} MB/s`
    : v >= 1024
      ? `${Math.round(v / 1024)} KB/s`
      : `${Math.round(v)} B/s`;

/** 规则表常量（顺序=判定优先级：方向受限→QoS 衰减→中继三角→磁盘（挂起））。 */
export const BOTTLENECK_RULES: readonly BottleneckRule[] = [
  {
    id: "uplink_limited",
    enabled: true,
    label: "上行受限",
    // 双向都有有效采样才可比——零速率腿是「无数据」非「受限」，禁误判
    when: (c) =>
      c.upBytesPerSec > 0 &&
      c.downBytesPerSec > 0 &&
      c.upBytesPerSec < DIRECTION_LIMIT_RATIO * c.downBytesPerSec,
    reason: (c) =>
      `发送方向实测 ${bps(c.upBytesPerSec)}，仅为对向（${bps(c.downBytesPerSec)}）的 ${pct(c.upBytesPerSec / c.downBytesPerSec)}——上行接入带宽是瓶颈`,
  },
  {
    id: "downlink_limited",
    enabled: true,
    label: "下行受限",
    when: (c) =>
      c.upBytesPerSec > 0 &&
      c.downBytesPerSec > 0 &&
      c.downBytesPerSec < DIRECTION_LIMIT_RATIO * c.upBytesPerSec,
    reason: (c) =>
      `接收方向实测 ${bps(c.downBytesPerSec)}，仅为对向（${bps(c.upBytesPerSec)}）的 ${pct(c.downBytesPerSec / c.upBytesPerSec)}——下行接入带宽是瓶颈`,
  },
  {
    id: "qos_throttle",
    enabled: true,
    label: "疑似运营商 QoS 限速",
    when: (c) =>
      (c.upDecayRatio !== null && c.upDecayRatio < QOS_DECAY_RATIO) ||
      (c.downDecayRatio !== null && c.downDecayRatio < QOS_DECAY_RATIO),
    reason: (c) => {
      const r =
        c.upDecayRatio !== null && c.upDecayRatio < QOS_DECAY_RATIO
          ? c.upDecayRatio
          : (c.downDecayRatio as number);
      return `满速探测后段速率降至前段的 ${pct(r)}——对称满速下单向持续衰减是运营商 QoS 限速的典型特征`;
    },
  },
  {
    id: "relay_path",
    enabled: true,
    label: "中继路径受限",
    when: (c) =>
      c.relayBytesPerSec !== null &&
      Math.min(c.upBytesPerSec, c.downBytesPerSec) > 0 &&
      c.relayBytesPerSec < RELAY_TRIANGLE_RATIO * Math.min(c.upBytesPerSec, c.downBytesPerSec),
    reason: (c) =>
      `中继环回实测 ${bps(c.relayBytesPerSec ?? 0)}，不足直连双腿较小值（${bps(Math.min(c.upBytesPerSec, c.downBytesPerSec))}）的一半——瓶颈在中继路径而非本端接入链路`,
  },
  {
    id: "disk",
    enabled: false, // A-5 挂起：无磁盘侧测量信号，本行永不触发出件（见 BottleneckRule.enabled 注）
    label: "本机磁盘写入",
    when: () => false,
    reason: () => "保留行——磁盘写入计时数据源挂起（plan A-5），落地批翻转 enabled 即生效",
  },
];

const NONE_VERDICT: BottleneckVerdict = {
  id: "none",
  label: "未见明显瓶颈",
  reason: "双向实测对称且无衰减——未检出单侧受限特征",
};

/** 判定输入派生（DTO → BottleneckCtx；layer_c 缺席=全零 ctx，规则表全不命中）。 */
export function bottleneckCtx(report: CheckupReportDto): BottleneckCtx {
  const c = report.layer_c;
  if (!c) {
    return {
      upBytesPerSec: 0,
      downBytesPerSec: 0,
      relayBytesPerSec: null,
      upDecayRatio: null,
      downDecayRatio: null,
    };
  }
  const s = aggregateBuckets(c.send_to_recv.per_second);
  const r = aggregateBuckets(c.recv_to_send.per_second);
  const rel = c.relay_loop ? aggregateBuckets(c.relay_loop.per_second) : null;
  return {
    upBytesPerSec: s.b2,
    downBytesPerSec: r.b2,
    relayBytesPerSec: rel ? rel.b2 : null,
    upDecayRatio: s.b1 > 0 ? s.b3 / s.b1 : null,
    downDecayRatio: r.b1 > 0 ? r.b3 / r.b1 : null,
  };
}

/** 主判定（首条命中即返；全不命中回退「未见明显瓶颈」）。 */
export function diagnoseBottleneck(report: CheckupReportDto): BottleneckVerdict {
  const ctx = bottleneckCtx(report);
  const hit = BOTTLENECK_RULES.find((rule) => rule.enabled && rule.when(ctx));
  return hit ? { id: hit.id, label: hit.label, reason: hit.reason(ctx) } : NONE_VERDICT;
}

// ---- 档位与耗时 ----

/** 档位缺省勾选（FR-9.13）：待发总量<50MB → fast、≥50MB → deep；用户可改在 UI。 */
export function defaultTier(pendingBytes: number): CheckupTier {
  return pendingBytes >= DEEP_TIER_THRESHOLD_BYTES ? "deep" : "fast";
}

/** 预计耗时=待发总量÷推荐路径吞吐（FR-9.9③逐字）；吞吐/总量≤0 → 空串（诚实缺席，
    禁伪造估计——recvProgress bytes_total「0=隐藏」同纪律）。<2 分钟出秒、其余出分。 */
export function formatEta(pendingBytes: number, throughputBytesPerSec: number): string {
  if (!(throughputBytesPerSec > 0) || !(pendingBytes > 0)) return "";
  const secs = Math.ceil(pendingBytes / throughputBytesPerSec);
  return secs < 120 ? `约 ${secs} 秒` : `约 ${Math.round(secs / 60)} 分钟`;
}

/** 推荐路径吞吐（数据传输主导方向=发起侧发送，取 send_to_recv b2；无实测 → null）。 */
export function recommendedThroughput(report: CheckupReportDto): number | null {
  if (!report.layer_c) return null;
  const up = aggregateBuckets(report.layer_c.send_to_recv.per_second).b2;
  return up > 0 ? up : null;
}

/** 推荐+理由（FR-9.9④）：直连/中继按实测吞吐比较；对照腿缺席时诚实降级不排序美化。 */
export function recommendation(report: CheckupReportDto): { path: string; reason: string } {
  const c = report.layer_c;
  if (!c) {
    const reachable = report.layer_b.results.filter((r) => r.reachable === true).length;
    return reachable > 0
      ? {
          path: "直连优先",
          reason: `带宽未实测（Layer C 未成）；${reachable} 个候选可达，发送时将自动探测路径`,
        }
      : {
          path: "无法推荐",
          reason: "无候选可达数据——建议切深度档复测，或检查对端网络",
        };
  }
  const up = aggregateBuckets(c.send_to_recv.per_second).b2;
  const relay = c.relay_loop ? aggregateBuckets(c.relay_loop.per_second).b2 : null;
  if (relay === null) {
    return {
      path: "直连",
      reason: "对照腿缺席（快速档不跑环回或取票失败）：仅直连腿实测，无对照数据",
    };
  }
  return up >= relay
    ? {
        path: "直连",
        reason: `直连实测 ${bps(up)} 不低于中继环回 ${bps(relay)}——直连无劣势`,
      }
    : {
        path: "中继",
        reason: `中继环回实测 ${bps(relay)} 高于直连 ${bps(up)}——直连疑受运营商限制`,
      };
}

// ---- 成本提示 ----

/** 按档静态前置成本文案（NFR-2.9 无条件执行前预估——A-4 钉口径：按档常量，禁现算
    假精确；量级与 C4 dur 派生对齐：fast=10s 单向上行、deep=双向各 30s+环回+冷却）。 */
export const TIER_COST_NOTE: Record<CheckupTier, string> = {
  fast: "快速档前置成本：约 10 秒单向上行满速探测，计量网络下预计消耗流量至多数十 MB。",
  deep: "深度档前置成本：约 100 秒双向满速探测+中继环回对照（30 秒×3 顺序：双向两腿+环回，另 Layer A/B），计量网络下预计消耗流量可达数百 MB。",
};

/** 蜂窝/深度档二次确认闸：metered 且 deep 才弹（CostHint known=false 仍按计量处理
    ——壳侧诚实降级语义的 UI 延续；fast 只看前置成本文案行，不弹窗）。 */
export function confirmNeeded(hint: { metered: boolean }, tier: CheckupTier): boolean {
  return hint.metered && tier === "deep";
}

// ---- 人读报告 ----

const boolCn = (b: boolean): string => (b ? "是" : "否");
const optCn = (v: number | null, unit: string): string => (v === null ? "—" : `${v}${unit}`);

/** 人读段（可复制文本=JSON+人读双段的人读半边；G3：DTO 无 sid 面，本函数零新增标识）。 */
export function reportToHuman(report: CheckupReportDto): string {
  const a = report.layer_a;
  const b = report.layer_b;
  const c = report.layer_c;
  const verdict = diagnoseBottleneck(report);
  // 人读段无待发总量面（纯报告侧）：有吞吐时诚实说「总量未知」，禁伪造估计
  const hasThroughput = recommendedThroughput(report) !== null;
  const rec = recommendation(report);
  const reach = {
    yes: b.results.filter((r) => r.reachable === true).length,
    no: b.results.filter((r) => r.reachable === false).length,
    unknown: b.results.filter((r) => r.reachable === null).length,
  };
  const lines = [
    "== AeroFold 链路体检（人读） ==",
    `档位：${dtoTier(report.meta.tier) === "deep" ? "深度档" : "快速档"} · 用时 ${Math.round(report.meta.duration_ms / 1000)} 秒`,
    `[画像 Layer A] UDP 出站：${a.udp_outbound ? "通" : "停"} · NAT：${a.nat_type} · CGNAT：${boolCn(a.cgnat)} · MTU：${optCn(a.mtu, "")} · 信令 RTT：${optCn(a.signaling_rtt_ms, "ms")}`,
    `[路径 Layer B] 候选 ${b.results.length} 条（可达 ${reach.yes} · 不可达 ${reach.no} · 未定 ${reach.unknown}）· 预算耗尽：${boolCn(b.budget_exhausted)}`,
  ];
  if (c) {
    const up = aggregateBuckets(c.send_to_recv.per_second).b2;
    const down = aggregateBuckets(c.recv_to_send.per_second).b2;
    lines.push(
      `[实测 Layer C] 直连 ↑${bps(up)} ↓${bps(down)} · 中继环回：${c.relay_loop ? bps(aggregateBuckets(c.relay_loop.per_second).b2) : "对照腿缺席"}`,
    );
    if (c.probe_selfharm_note)
      lines.push("[提示] 全速探测与真实传输争带宽：实测速率可能低估链路容量");
  } else {
    lines.push("[实测 Layer C] 未运行或直连两腿未成——无带宽数据");
  }
  lines.push(`[瓶颈] ${verdict.label}——${verdict.reason}`);
  lines.push(
    `[预计耗时] ${hasThroughput ? "待发总量未知（从发送页发起体检可估）" : "无实测吞吐，无法估计"}`,
  );
  lines.push(`[推荐] ${rec.path}——${rec.reason}`);
  return lines.join("\n");
}
