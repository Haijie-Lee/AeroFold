/* 链路体检屏（PC-02 C7/UI-17 解封）：三层递进探测（FR-9）消费壳命令面
   （checkup_run/checkup_profile_valid/network_cost_hint + checkup-progress/
   checkup-cancel 事件，见 lib/api/invoke.ts）。展示层纯函数在 lib/checkup.ts
   （规则表常量/桶聚合/衰减文本化/ETA/档位缺省——组件测试脚本直测面）。
   门控双闸：入口在发送页（对端在线才亮，FR-9.2）+ 本屏运行按钮 transferring 置灰
   （F-1 主防线：30s 全速探针与在途传输争带宽，污染传输+测量自失真双害）。
   会话态说明：壳侧 session_id 空 = Layer A-only（C6⑦ 语义单源）——无在案会话时
   本屏只测本机画像，诚实呈现不伪造路径面。 */
import { useEffect, useState } from "react";
import Button from "../components/ui/Button";
import ConfirmDialog from "../components/ui/ConfirmDialog";
import { useSenderStore, useSessionStore } from "../state/store";
import { formatBytes, maskSids } from "../lib/format";
import { codeText } from "../lib/copy";
import {
  checkupCancel,
  checkupProfileValid,
  checkupRun,
  isTauri,
  networkCostHint,
  onCheckupProgress,
  toCmdError,
  type CheckupProgressPayload,
  type CheckupReportDto,
  type CostHint,
} from "../lib/api/invoke";
import {
  aggregateBuckets,
  confirmNeeded,
  decayNarrative,
  dtoTier,
  defaultTier,
  diagnoseBottleneck,
  formatEta,
  recommendation,
  recommendedThroughput,
  reportToHuman,
  TIER_COST_NOTE,
  type CheckupTier,
} from "../lib/checkup";

/** 进度面四态值域（壳 checkup-progress 载荷逐字；null=该层未开始/未运行）。 */
export type LayerProgressState = "running" | "ok" | "degraded" | "failed" | null;
export type LayerProgress = Record<"A" | "B" | "C", LayerProgressState>;

const LAYER_LABEL: Record<"A" | "B" | "C", string> = {
  A: "本机画像",
  B: "候选路径",
  C: "带宽实测",
};
const STATE_TEXT: Record<"running" | "ok" | "degraded" | "failed", string> = {
  running: "探测中",
  ok: "正常",
  degraded: "受限",
  failed: "失败",
};

/** 三层进度面板（测试导出：进度四态渲染断言面）。 */
export function CheckupProgressPanel({ layers }: { layers: LayerProgress }) {
  return (
    <div>
      {(["A", "B", "C"] as const).map((l) => (
        <div key={l} className="af-statlist-row" data-checkup={`progress-${l}`}>
          <span>{`Layer ${l} · ${LAYER_LABEL[l]}`}</span>
          <b>{layers[l] === null ? "待探测" : STATE_TEXT[layers[l]]}</b>
        </div>
      ))}
    </div>
  );
}

const boxStyle: React.CSSProperties = {
  border: "1px solid var(--color-border)",
  borderRadius: "4px",
  padding: "var(--space-14) var(--space-16)",
  flex: "1 1 240px",
  minWidth: 0,
};

const annotStyle: React.CSSProperties = {
  fontSize: "var(--fs-12)",
  color: "var(--color-text-secondary)",
  marginTop: "var(--space-6)",
};

/** 直连/中继并列腿卡（FR-9.14：同卡并列不排序美化——两腿同权重同款式）。 */
function LegCard(props: {
  title: string;
  agg: ReturnType<typeof aggregateBuckets>;
  perSecond: number[];
}) {
  return (
    <div style={boxStyle}>
      <div style={{ fontWeight: 700 }}>{props.title}</div>
      <div className="af-num" style={{ marginTop: "var(--space-8)" }}>
        桶聚合 b1/b2/b3：{Math.round(props.agg.b1)} / {Math.round(props.agg.b2)} /{" "}
        {Math.round(props.agg.b3)} 字节/秒
      </div>
      <div style={annotStyle}>{decayNarrative(props.perSecond)}</div>
    </div>
  );
}

/** 四区报告卡（测试导出：FR-9.9①-④+并列腿+可复制锚的渲染断言面）。
    区一=路径表（reachable 三态诚实）；区二=瓶颈归属（规则表判定，磁盘行永不输出）；
    区三=预计耗时（待发总量÷推荐吞吐）；区四=推荐+理由；腿卡并列区附同卡底部。 */
export function CheckupReportCard(props: { report: CheckupReportDto; pendingBytes: number }) {
  const { report, pendingBytes } = props;
  const verdict = diagnoseBottleneck(report);
  const throughput = recommendedThroughput(report);
  const eta = formatEta(pendingBytes, throughput ?? 0);
  const rec = recommendation(report);
  const onCopy = () => {
    // 可复制=JSON+人读双段一次写入（剪贴板失败静默——demo 线无权限面，不打断阅读）
    void navigator.clipboard
      .writeText(`${JSON.stringify(report, null, 2)}\n\n${reportToHuman(report)}`)
      .catch(() => {});
  };
  return (
    <div className="af-card" style={{ marginTop: "var(--space-18)" }}>
      <div className="af-card-h">
        <span className="af-card-t">体检报告</span>
        <span className="af-tag">
          {dtoTier(report.meta.tier) === "deep" ? "深度档" : "快速档"} · 用时{" "}
          {Math.round(report.meta.duration_ms / 1000)} 秒
        </span>
        <div className="af-card-h-right">
          <Button variant="ghost" size="sm" data-checkup="copy" onClick={onCopy}>
            复制报告
          </Button>
        </div>
      </div>
      <div className="af-card-b">
        {/* 区一：路径表（Layer B）——reachable null=未定（未公告/预算耗尽），三态禁折叠 */}
        <div style={{ fontWeight: 700, marginBottom: "var(--space-8)" }}>
          ① 路径连通性（候选 {report.layer_b.results.length} 条）
        </div>
        {report.layer_b.results.length === 0 ? (
          <div style={annotStyle}>无候选路径数据（未关联会话或对端未公告候选）。</div>
        ) : (
          <div className="af-tbl-wrap">
            <table className="af-tbl">
              <thead>
                <tr>
                  <th>候选地址</th>
                  <th>可达性</th>
                  <th>RTT</th>
                  <th>打洞预测</th>
                </tr>
              </thead>
              <tbody>
                {report.layer_b.results.map((r) => (
                  <tr key={r.addr} data-reachable={String(r.reachable)}>
                    <td className="af-mono">{r.addr}</td>
                    <td data-checkup="reach-cell">
                      {r.reachable === true ? "可达" : r.reachable === false ? "不可达" : "未定"}
                    </td>
                    <td className="af-num">{r.rtt_ms === null ? "—" : `${r.rtt_ms} ms`}</td>
                    <td className="af-num">
                      {r.punch_time_ms === null ? "—" : `≈${r.punch_time_ms} ms`}
                      {r.punch_time_ms !== null && (
                        <span className="af-tag" style={{ marginLeft: "var(--space-6)" }}>
                          纯预测
                        </span>
                      )}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
        {report.layer_b.budget_exhausted && (
          <div style={annotStyle}>
            候选探测预算耗尽：未完成候选按「未定」呈现（禁把未探测谎报为不可达）。
          </div>
        )}

        {/* 区二：瓶颈归属（规则表首条命中；磁盘行挂起永不触发出件——lib/checkup.ts A-5 注） */}
        <div style={{ fontWeight: 700, margin: "var(--space-16) 0 var(--space-8)" }}>
          ② 瓶颈归属
        </div>
        <div data-checkup="verdict">
          <b>{verdict.label}</b>
          <div style={annotStyle}>{verdict.reason}</div>
        </div>
        {report.layer_c?.probe_selfharm_note && (
          <div style={{ ...annotStyle, color: "var(--color-text-primary)" }}>
            提示：全速探测与真实传输争带宽（探测自伤）——本次实测速率可能低估链路容量。
          </div>
        )}

        {/* 区三：预计耗时（待发总量÷推荐路径吞吐；无实测诚实缺席） */}
        <div style={{ fontWeight: 700, margin: "var(--space-16) 0 var(--space-8)" }}>
          ③ 预计耗时
        </div>
        <div data-checkup="eta">
          {/* 空值归因分离（C7 审查 LOW-1）：总量为零≠无实测——真因分报 */}
          {pendingBytes === 0
            ? "待发总量为零，无需估计（路径吞吐已实测）"
            : eta === ""
              ? `无实测吞吐，无法估计（待发总量 ${formatBytes(pendingBytes)}）`
              : `以当前待发总量 ${formatBytes(pendingBytes)} 计：${eta}（按推荐路径吞吐实测折算）`}
        </div>

        {/* 区四：推荐+理由 */}
        <div style={{ fontWeight: 700, margin: "var(--space-16) 0 var(--space-8)" }}>
          ④ 路径推荐
        </div>
        <div>
          <b>推荐：{rec.path}</b>
          <div style={annotStyle}>{rec.reason}</div>
        </div>

        {/* 腿卡并列区（FR-9.14）：直连与中继同权重并列，relay_loop=null 时直连仍显 */}
        <div style={{ fontWeight: 700, margin: "var(--space-16) 0 var(--space-8)" }}>
          附：双向实测腿（并列对照）
        </div>
        {report.layer_c ? (
          <div style={{ display: "flex", gap: "var(--space-14)", flexWrap: "wrap" }}>
            <LegCard
              title="直连腿"
              agg={aggregateBuckets(report.layer_c.send_to_recv.per_second)}
              perSecond={report.layer_c.send_to_recv.per_second}
            />
            {report.layer_c.relay_loop ? (
              <LegCard
                title="中继环回腿"
                agg={aggregateBuckets(report.layer_c.relay_loop.per_second)}
                perSecond={report.layer_c.relay_loop.per_second}
              />
            ) : (
              <div style={boxStyle}>
                <div style={{ fontWeight: 700 }}>中继环回腿</div>
                <div style={{ ...annotStyle, color: "var(--color-text-primary)" }}>
                  对照腿缺席（快速档不跑环回或取票失败）——直连结论无对照数据，按单腿采信。
                </div>
              </div>
            )}
          </div>
        ) : (
          <div style={annotStyle}>
            Layer C 未运行或直连两腿未成——无桶聚合/衰减面（禁伪造零值腿卡）。
          </div>
        )}
      </div>
    </div>
  );
}

type Phase = "idle" | "running" | "report" | "error";

export function CheckupScreen() {
  const sessionId = useSessionStore((s) => s.sessionId);
  const sessionState = useSessionStore((s) => s.state);
  const files = useSenderStore((s) => s.files);

  const [phase, setPhase] = useState<Phase>("idle");
  // 档位缺省勾选（FR-9.13）：待发总量<50MB → fast、≥50MB → deep；radio 用户可改
  const [tier, setTier] = useState<CheckupTier>(() =>
    defaultTier(files.reduce((sum, f) => sum + f.size, 0)),
  );
  const [layers, setLayers] = useState<LayerProgress>({ A: null, B: null, C: null });
  const [report, setReport] = useState<CheckupReportDto | null>(null);
  const [err, setErr] = useState<{ code: string; message: string } | null>(null);
  const [cancelledNote, setCancelledNote] = useState<string | null>(null);
  const [costHint, setCostHint] = useState<CostHint | null>(null);
  const [profileValid, setProfileValid] = useState<boolean | null>(null);
  const [confirmOpen, setConfirmOpen] = useState(false);

  const pendingBytes = files.reduce((sum, f) => sum + f.size, 0);

  useEffect(() => {
    // 先验在档 + 计量提示：两读面都恒成功（降级在值域内），catch 仅防未注册壳态
    if (!isTauri()) return;
    void checkupProfileValid()
      .then(setProfileValid)
      .catch(() => setProfileValid(null));
    void networkCostHint()
      .then(setCostHint)
      .catch(() => setCostHint(null));
  }, []);

  const doRun = () => {
    if (!isTauri()) return; // 浏览器 demo 线零 invoke 桥（按钮文案诚实标注），此处防御短路
    setPhase("running");
    setLayers({ A: null, B: null, C: null });
    setReport(null);
    setErr(null);
    setCancelledNote(null);
    // 进度订阅仅活本次 run（resolve 竞态自弃判例——SendBridge 同形）；终局在 finally 卸。
    // 卸订收口在 finishRun 非立即执行闭包内：IIFE 内联流分析会把 unlisten 收窄成 null
    // （赋值仅在 .then 回调发生），optional call 编译期即 TS2349——App.tsx 桥读点同在
    // 非 IIFE 清理闭包，判例同源。
    let alive = true;
    let unlisten: (() => void) | null = null;
    void onCheckupProgress((p: CheckupProgressPayload) => {
      setLayers((prev) => ({ ...prev, [p.layer]: p.state }));
    }).then((u) => {
      if (alive) unlisten = u;
      else u();
    });
    const finishRun = () => {
      alive = false;
      unlisten?.();
    };
    void (async () => {
      try {
        // sessionId null → 空串 = 壳侧 Layer A-only 语义（诚实降级，屏上提前标注）
        const dto = await checkupRun(useSessionStore.getState().sessionId ?? "", tier === "deep");
        setReport(dto);
        setPhase("report");
      } catch (e) {
        const ce = toCmdError(e);
        // 取消归位 idle（非错误面）；余码落错误卡（codeText 未收录码回退原串——copy.ts 判例）
        if (ce.code === "CHECKUP_CANCELLED") {
          setCancelledNote("体检已取消");
          setPhase("idle");
        } else {
          setErr({ code: ce.code, message: ce.message });
          setPhase("error");
        }
      } finally {
        finishRun();
      }
    })();
  };

  const onStart = () => {
    // 蜂窝/深度档二次确认：hint 未取到（unknown）也按计量保守弹窗（CostHint 诚实语义）
    if (costHint === null || confirmNeeded(costHint, tier)) {
      setConfirmOpen(true);
      return;
    }
    doRun();
  };

  const running = phase === "running";
  const locked = running || sessionState === "transferring"; // F-1：传输中硬置灰

  return (
    <section>
      <div className="af-page-title">链路体检</div>
      <div className="af-page-desc">
        发起传输前的三层递进探测：本机网络画像 / 候选路径连通性 / 双向带宽实测（FR-9）。
      </div>

      {!isTauri() && (
        <div className="af-card">
          <div className="af-card-b" style={{ color: "var(--color-text-secondary)" }}>
            浏览器预览形态无壳内体检能力，以下控件仅桌面应用内可用。
          </div>
        </div>
      )}

      {profileValid !== null && (
        <div className="af-annot" style={{ marginTop: "var(--space-12)" }}>
          {profileValid
            ? "30 分钟内的体检结果在档：下次发送将直接作为选路先验。"
            : "无有效先验在档（超 30 分钟或出口网络已变更）——建议发送前体检一次。"}
        </div>
      )}

      {sessionId === null && (
        <div
          className="af-annot"
          style={{
            marginTop: "var(--space-12)",
            padding: "var(--space-10) var(--space-16)",
            border: "1px dashed var(--color-text-secondary)",
            borderRadius: "4px",
          }}
        >
          未关联发送会话：本次仅测本机网络画像（Layer A）。对端路径连通性与带宽实测需先在
          「发送」页发起一次配对。
        </div>
      )}

      <div className="af-card" style={{ marginTop: "var(--space-18)" }}>
        <div className="af-card-h">
          <span className="af-card-t">体检档位</span>
        </div>
        <div className="af-card-b">
          <div style={{ display: "flex", gap: "var(--space-24)", flexWrap: "wrap" }}>
            <label style={{ display: "flex", alignItems: "center", gap: "var(--space-8)" }}>
              <input
                type="radio"
                name="checkup-tier"
                data-checkup="tier-fast"
                checked={tier === "fast"}
                onChange={() => setTier("fast")}
              />
              快速档（约 10 秒 · 仅上行实测）
            </label>
            <label style={{ display: "flex", alignItems: "center", gap: "var(--space-8)" }}>
              <input
                type="radio"
                name="checkup-tier"
                data-checkup="tier-deep"
                checked={tier === "deep"}
                onChange={() => setTier("deep")}
              />
              深度档（约 100 秒 · 双向+中继对照）
            </label>
          </div>
          {/* NFR-2.9：按档静态前置成本文案，无条件一行（选中档跟随切换） */}
          <div style={{ ...annotStyle, marginTop: "var(--space-10)" }}>{TIER_COST_NOTE[tier]}</div>
          {costHint !== null && costHint.metered && (
            <div style={{ ...annotStyle, color: "var(--color-text-primary)" }}>
              当前网络按计量计费{costHint.known ? "" : "（类型未知，按计量处理）"}
              ——深度档将二次确认。
            </div>
          )}
        </div>
      </div>

      <div
        style={{
          display: "flex",
          gap: "var(--space-14)",
          alignItems: "center",
          marginTop: "var(--space-18)",
          flexWrap: "wrap",
        }}
      >
        <Button variant="primary" data-checkup="run" disabled={locked} onClick={onStart}>
          {running ? "体检运行中…" : phase === "report" ? "重新体检" : "开始体检"}
        </Button>
        {running && (
          <Button
            variant="ghost"
            data-checkup="cancel"
            onClick={() => {
              if (isTauri()) void checkupCancel().catch(() => {});
            }}
          >
            取消体检
          </Button>
        )}
        {sessionState === "transferring" && (
          <span style={{ fontSize: "var(--fs-12)", color: "var(--color-text-secondary)" }}>
            传输进行中：体检已锁定（全速探针会与在途传输争带宽）。
          </span>
        )}
      </div>

      {cancelledNote !== null && (
        <div className="af-annot" style={{ marginTop: "var(--space-12)" }} role="status">
          {cancelledNote}
        </div>
      )}

      {err !== null && (
        <div
          role="alert"
          style={{
            marginTop: "var(--space-14)",
            padding: "var(--space-10) var(--space-16)",
            borderRadius: "4px",
            border: "1px solid var(--color-state-danger)",
            color: "var(--color-state-danger)",
            fontSize: "var(--fs-13)",
          }}
        >
          {codeText(err.code)}：{maskSids(err.message)}
        </div>
      )}

      {(running || phase === "report") && (
        <div className="af-card" style={{ marginTop: "var(--space-18)" }}>
          <div className="af-card-h">
            <span className="af-card-t">三层进度</span>
          </div>
          <div className="af-card-b">
            <CheckupProgressPanel layers={layers} />
          </div>
        </div>
      )}

      {phase === "report" && report !== null && (
        <CheckupReportCard report={report} pendingBytes={pendingBytes} />
      )}
      {/* 蜂窝/深度档二次确认（CostHint+流量预估静态文案；确认钮才起跑） */}
      <ConfirmDialog
        open={confirmOpen}
        onOpenChange={(o) => !o && setConfirmOpen(false)}
        title="深度档体检（计量网络）"
        description={`${TIER_COST_NOTE.deep} 当前网络按计量计费（或类型未知，按计量处理），确认消耗流量继续？`}
        confirmLabel="继续体检"
        cancelLabel="取消"
        onConfirm={() => {
          setConfirmOpen(false);
          doRun();
        }}
      />
    </section>
  );
}
