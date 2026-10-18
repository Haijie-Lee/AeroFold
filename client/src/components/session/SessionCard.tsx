import { useState } from "react";
import { useShallow } from "zustand/react/shallow";
import {
  useSessionStore,
  type PrevPoint,
  type Progress,
  type PathMetrics,
  type RecvProgress,
} from "../../state/store";
import DegradeNarrative from "./DegradeNarrative";
import Button from "../ui/Button";
import ConfirmDialog from "../ui/ConfirmDialog";
import {
  isTauri,
  sendCancel,
  answerCancel,
  openRecvDir,
  getServerBase,
  getSettings,
  fetchRelayOffer,
  sendStart,
  toCmdError,
} from "../../lib/api/invoke";
import { formatBytes, maskSids } from "../../lib/format";
import { gateMeteredSend } from "../../lib/meteredGate";
// 仅导 codeText：phaseText 禁连带——:219 局部 const phaseText 同名遮罩（UI-03 T2 import 限定）
import { codeText } from "../../lib/copy";

/* 会话状态卡 — 按 plan「状态→UI」矩阵逐态渲染。
   进度数字全部来自 mock 帧（progress/prev），本地只做差分换算，禁伪造/随机。 */

const PATH_LABEL: Record<string, string> = {
  lan: "局域网",
  udp_punch: "P2P打洞",
  tcp_punch: "TCP打洞",
  relay: "中继兜底 · 占服务端带宽",
};

const PHASE_TEXT: Partial<Record<string, string>> = {
  pending: "等待对方确认",
  connecting: "正在尝试直连…",
  relay_verifying: "正在测速…",
  awaiting_consent: "直连未达标，等待降级确认",
};

/* 严格直连三分类码中文映射（U-C-04 T5/C-6）：码面 = FR-10.9 逐字闭集（Rust
   strict_direct.rs CODE_* 单源镜像，经 CmdError.code 到 lastReason）；原因措辞对齐
   FR-8.8「NAT 类型 / UDP 被拦截」原文语气。命中即换「直连失败（原因）——提示」，
   未命中码不走此表（ws 层 reason / 引擎变体码保持原样直显）。 */
const STRICT_CODE_TEXT: Record<string, string> = {
  nat_symmetric_bilateral: "对称型 NAT 无法打洞",
  udp_blocked: "UDP 被网络拦截",
  punch_timeout: "打洞超时（对端无响应）",
};

/* K9 徽标句（S2 裁定）：pathMetrics 在场按 path 改显——direct→「直连」，relay→既有
   中继文案（PATH_LABEL.relay 语义）；缺席→现状面不变（pathType 徽标 / 既有回退词）。
   消「选路中」与「直连」同屏矛盾：帧恒先于传输帧到达，在场即权威。 */
function pathBadge(pm: PathMetrics | null, pathType: string | null, fallback: string): string {
  if (pm !== null) return pm.path === "direct" ? "直连" : PATH_LABEL.relay;
  return pathType !== null ? (PATH_LABEL[pathType] ?? pathType) : fallback;
}

/* K9 信息行（模板逐字，数值直接插值禁换算禁伪造）：direct+confirmed / direct+partial /
   relay（reason==direct_unavailable_relay 加括注，null/其他变体仅「中继」）；
   punch_timeouts>0 行尾追加超时累计。耗时 null 以「-」占位（K10 diag 同款防御面，
   confirmed/partial 实际恒有值）；direct+none 无 K9 模板，最小退避裸「直连」。
   调用方判 null 不渲染（K9：缺席无信息行）。 */
function pathInfoLine(pm: PathMetrics): string {
  const punch = pm.punchMs !== null ? String(pm.punchMs) : "-";
  const fpx = pm.fpxMs !== null ? String(pm.fpxMs) : "-";
  let line: string;
  if (pm.path === "direct") {
    line =
      pm.outcome === "confirmed"
        ? `直连 · 打洞 ${punch}ms · FPX ${fpx}ms`
        : pm.outcome === "partial"
          ? `直连（单向建链）· 打洞 ${punch}ms · FPX ${fpx}ms`
          : "直连";
  } else {
    line = pm.reason === "direct_unavailable_relay" ? "中继（直连不可用，已回退）" : "中继";
  }
  if (pm.punchTimeouts > 0) line += ` · 打洞超时累计 ${pm.punchTimeouts}`;
  return line;
}

/* 速率差分（契约 §2.4 十进制兆比特）：Δbytes 来自相邻 progress 帧，Δt 用本地时钟。
   示例锚：Δbytes=1,048,576 跨 1000ms → 8.389 mbps */
function calcMbps(prev: PrevPoint | null, progress: Progress): number | null {
  if (!prev) return null;
  const dtMs = Date.now() - prev.ts;
  if (dtMs <= 0) return null;
  return ((progress.bytes_sent - prev.bytes_sent) * 8) / (dtMs / 1000) / 1_000_000;
}

const barWrap: React.CSSProperties = {
  height: "8px",
  borderRadius: "4px",
  background: "var(--color-bg-muted)",
  overflow: "hidden",
  marginTop: "var(--space-12)",
};

export default function SessionCard() {
  const {
    sessionId,
    state,
    progress,
    prev,
    pathType,
    lastReason,
    lastRetryAfter,
    lastLocalNetHint,
    resumeHint,
    recvProgress,
    lastSendPaths,
    pathMetrics,
  } = useSessionStore(
    useShallow((s) => ({
      sessionId: s.sessionId,
      state: s.state,
      progress: s.progress,
      prev: s.prev,
      pathType: s.pathType,
      lastReason: s.lastReason,
      lastRetryAfter: s.lastRetryAfter,
      lastLocalNetHint: s.lastLocalNetHint,
      resumeHint: s.resumeHint,
      recvProgress: s.recvProgress,
      lastSendPaths: s.lastSendPaths,
      pathMetrics: s.pathMetrics,
    })),
  );
  const [cancelling, setCancelling] = useState(false);
  // 打开目录（U-R-03 T3/F9）：失败落 code 短行（message 可含路径——G4 面不入 UI 态）
  const [opening, setOpening] = useState(false);
  const [dirErr, setDirErr] = useState<string | null>(null);
  // 「继续发送」（UC-04 T4/U2）：loading 至 sendStart resolve；失败行内错误原文
  //（本屏无 toast 设施，沿 dirErr 行内短行形态；过 maskSids 截断 sid——G3）
  const [resuming, setResuming] = useState(false);
  const [resumeErr, setResumeErr] = useState<string | null>(null);
  // 取消失败行内错误短码（UI-3）：沿 dirErr/resumeErr 行内形态；局部瞬态不落 store
  const [cancelErr, setCancelErr] = useState<string | null>(null);
  // 危险动作二次确认（UI-02 T2/UI-4）："send"/"recv" 记录待确认臂，null=弹窗关；
  // 确认分发在弹窗包裹层，onCancel/onCancelRecv 函数体零改动（UI-01 catch 链保持）
  const [confirmAction, setConfirmAction] = useState<"send" | "recv" | null>(null);

  /* 取消与复位（U-C-03 T3）：isTauri 且 transferring 态接 sendCancel（幂等，返回是否
     确有会话被取消）；成功即整卡复位（idle 可重发）并清 relayOffer——防触发闸凭残票
     重跑（Rust 侧 done 幂等闸本可拦，清位是 UI 语义收口）。取消后引擎不发终态事件
     （send_engine 取消臂静默 mark_done），复位必须 UI 侧自理。 */
  const onCancel = () => {
    if (!sessionId || cancelling) return;
    setCancelling(true);
    setCancelErr(null); // 新操作先清上一次失败短码
    void sendCancel(sessionId)
      .then((ok) => {
        if (ok) {
          useSessionStore.getState().set({
            state: "idle",
            sessionId: null,
            relayOffer: null,
            prev: null,
            lastReason: null,
            lastRetryAfter: null, // 批 0 T2（C-12）：清除点与 lastReason 同步
            resumeHint: null,
            lastSendPaths: null, // cancelled 终态清 UC-04 快照（T4）
          });
        }
      })
      // 取消失败落卡头短码（UI-3）：toCmdError+maskSids 沿 resumeErr 先例，message 不直显
      .catch((err) => {
        const e = toCmdError(err);
        setCancelErr(`${codeText(e.code)}：${maskSids(e.message)}`);
      })
      .finally(() => setCancelling(false));
  };

  /* 「继续发送」（UC-04 T4/U2）两步编排：① GET relay-offer（A4：状态门
     transferring/paused 放行，本端票按角色）→ ② sendStart 七参全给（A7：薄壳零逻辑，
     不会自己取 offer）。禁把 offer 写 store.relayOffer——SendBridge 触发闸（A17）会
     竞态自动双起跑；strict 沿本端 settings；成功后卡态由 WS 事件自然驱动回 transferring。 */
  const onResumeSend = () => {
    if (!sessionId || resuming || lastSendPaths === null) return;
    setResuming(true);
    setResumeErr(null);
    void (async () => {
      try {
        const base = await getServerBase();
        const offer = await fetchRelayOffer(base, sessionId);
        // T4 F（C2 表）：strict/prefer_direct 双键同读透传（App.tsx 触发闸同链形态）
        const { strict_direct: strict, prefer_direct } = await getSettings();
        // AN-11 T2：续传路径同闸（FR-9.16「一切产生流量的操作」堵漏——F2 修正锚，
        // 与 App.tsx SendBridge 同一闸函数）：预估=剩余字节（paused 卡 progress 帧保有
        // total/sent 差值）；取消=停留 paused 不发（零 store 副作用）
        if (!(await gateMeteredSend(Math.max(0, progress.total_bytes - progress.bytes_sent))))
          return;
        await sendStart({
          session_id: sessionId,
          ticket: offer.ticket,
          relay_urls: offer.relay_urls,
          sid: offer.sid,
          // offer 载荷缺 rate_hint 时宽容解析落 0：0 视为未设 → null（引擎默认）
          rate_hint: offer.rate_hint > 0 ? offer.rate_hint : null,
          file_paths: lastSendPaths,
          strict,
          prefer_direct,
          stun_servers: offer.stun_servers,
        });
      } catch (err) {
        // 契约 code 前缀 + 原文截断，与 InboxScreen「继续」错误行同形态
        const e = toCmdError(err);
        setResumeErr(`${codeText(e.code)}：${maskSids(e.message)}`);
        // 批 0 T2（T2-5 同形）：429 携带 retry_after_seconds 则透传入 store 供原因行
        // 展示；不存在显式置 null——与终态清除同义，防上一次残留
        useSessionStore.getState().set({ lastRetryAfter: e.retry_after_seconds ?? null });
      } finally {
        setResuming(false);
      }
    })();
  };

  /* 接收会话取消（U-R-02 T3 最小分支）：answerCancel 幂等对偶（recvProgress 判据——
     发送线恒 null 不走此臂）；成功复位清接收两位（引擎取消臂同样静默，UI 自理）。 */
  const onCancelRecv = () => {
    if (!sessionId || cancelling) return;
    setCancelling(true);
    setCancelErr(null); // 新操作先清上一次失败短码
    void answerCancel(sessionId)
      .then((ok) => {
        if (ok) {
          useSessionStore.getState().set({
            state: "idle",
            sessionId: null,
            recvProgress: null,
            incomingRequest: null,
            lastReason: null,
            lastRetryAfter: null, // 批 0 T2（C-12）：清除点与 lastReason 同步
          });
        }
      })
      // 取消失败落卡头短码（UI-3）：toCmdError+maskSids 沿 resumeErr 先例，message 不直显
      .catch((err) => {
        const e = toCmdError(err);
        setCancelErr(`${codeText(e.code)}：${maskSids(e.message)}`);
      })
      .finally(() => setCancelling(false));
  };

  /* 打开接收目录（U-R-03 T3/F9）：接收完成卡一键直达落盘位置；RECV_DIR_MISSING/
     NOT_DIR 直显 code（目录未建时提示语义自明）。 */
  const onOpenDir = () => {
    if (opening) return;
    setOpening(true);
    setDirErr(null);
    void openRecvDir()
      .catch((err) => {
        setDirErr(
          typeof err === "object" && err !== null && "code" in err
            ? codeText(String((err as { code: unknown }).code))
            : "INTERNAL_ERROR",
        );
      })
      .finally(() => setOpening(false));
  };

  if (!sessionId || state === "idle") return null;

  const pct = progress.total_bytes > 0 ? (progress.bytes_sent / progress.total_bytes) * 100 : 0;
  const mbps = calcMbps(prev, progress);
  const phaseText = PHASE_TEXT[state];

  return (
    <div data-demo="session-card" className="af-card" style={{ marginTop: "var(--space-18)" }}>
      <div className="af-card-h">
        <span className="af-card-t">传输会话</span>
        <span className="af-tag af-mono">{sessionId}</span>
        {isTauri() && state === "transferring" && (
          <div className="af-card-h-right">
            <Button
              variant="ghost"
              size="sm"
              disabled={cancelling}
              onClick={() => setConfirmAction(recvProgress ? "recv" : "send")}
            >
              {cancelling ? "取消中…" : recvProgress ? "取消接收" : "取消发送"}
            </Button>
            {cancelErr !== null && (
              <span
                className="af-mono"
                style={{ fontSize: "var(--fs-11)", color: "var(--color-state-danger)" }}
              >
                {cancelErr}
              </span>
            )}
          </div>
        )}
      </div>
      <div className="af-card-b">
        {phaseText && (
          <div style={{ fontSize: "var(--fs-14)", color: "var(--color-text-primary)" }}>
            {phaseText}
          </div>
        )}

        {state === "transferring" && recvProgress && (
          <RecvTransferBody
            recv={recvProgress}
            pathText={pathBadge(pathMetrics, pathType, "接收中")}
            infoLine={pathMetrics !== null ? pathInfoLine(pathMetrics) : null}
          />
        )}

        {state === "transferring" && !recvProgress && (
          <div>
            <div
              style={{ display: "flex", justifyContent: "space-between", fontSize: "var(--fs-13)" }}
            >
              <span>
                <b>{formatBytes(progress.bytes_sent)}</b> / {formatBytes(progress.total_bytes)}
              </span>
              <span className="af-num">
                {mbps !== null ? `${mbps.toFixed(1)} Mbps` : "测速中…"}
              </span>
            </div>
            <div style={barWrap}>
              <div
                style={{
                  height: "100%",
                  width: `${Math.min(100, Math.max(0, pct))}%`,
                  background: "var(--color-action-primary)",
                  transition: "width 400ms linear",
                }}
              />
            </div>
            <div style={{ marginTop: "var(--space-10)" }}>
              <span className="af-badge af-badge-solid">
                {pathBadge(pathMetrics, pathType, "选路中")}
              </span>
            </div>
            {/* K9 信息行（传输中）：帧在案即渲染（缺席不渲染）；S1 清除点=发起触发位，
                本行随帧到达出现、随下次发起消失 */}
            {pathMetrics !== null && (
              <div className="af-annot" style={{ marginTop: "var(--space-6)" }}>
                {pathInfoLine(pathMetrics)}
              </div>
            )}
          </div>
        )}

        {state === "paused" && (
          <div style={{ marginTop: "8px", fontSize: "var(--fs-13)" }}>
            <b>等待对端上线 · 进度保留</b>
            {lastReason && (
              <div style={{ color: "var(--color-text-secondary)", marginTop: "4px" }}>
                原因：{codeText(lastReason)}
                {/* 批 0 T2：429 retry_after_seconds 展示面（C-12/T2-7）——null 不渲染 */}
                {lastRetryAfter !== null && `（约 ${lastRetryAfter} 秒后重试）`}
              </div>
            )}
            {/* 「继续发送」（UC-04 T4/U2）：仅快照在档渲染（null 不渲染，不留灰按钮）；
                resumeHint 横幅保持纯文案（下方既有渲染臂）。 */}
            {isTauri() && lastSendPaths !== null && (
              <div
                style={{
                  marginTop: "var(--space-12)",
                  display: "flex",
                  alignItems: "center",
                  gap: "var(--space-10)",
                }}
              >
                <Button variant="default" size="sm" disabled={resuming} onClick={onResumeSend}>
                  {resuming ? "续传发起中…" : "继续发送"}
                </Button>
                {resumeErr !== null && (
                  <span
                    className="af-mono"
                    style={{ fontSize: "var(--fs-11)", color: "var(--color-state-danger)" }}
                  >
                    {resumeErr}
                  </span>
                )}
              </div>
            )}
          </div>
        )}

        {(state === "completed" ||
          state === "rejected" ||
          state === "failed" ||
          state === "expired") && (
          <div style={{ marginTop: "8px", fontSize: "var(--fs-14)" }}>
            {state === "completed" ? (
              <b style={{ color: "var(--color-state-success)" }}>
                {/* 终审 Fix-4：字节面按线取源——接收会话（recvProgress 非空）用 recv 线
                    session-done 落档 bytes_total（send 线 progress 对接收线恒 0 → 0B 卡
                    根因）；引擎无源（0）隐藏字节数，禁伪造 0B（G 纪律）。发送线不变。 */}
                传输完成
                {recvProgress
                  ? recvProgress.bytes_total > 0 && ` · 共 ${formatBytes(recvProgress.bytes_total)}`
                  : ` · 共 ${formatBytes(progress.total_bytes)}`}
              </b>
            ) : (
              <b style={{ color: "var(--color-state-danger)" }}>
                {state === "rejected"
                  ? "对端已拒绝"
                  : state === "failed"
                    ? "传输失败"
                    : "会话已过期"}
              </b>
            )}
            {/* K9 信息行（完成态）：S1 裁定终态臂不清 pathMetrics——本行保留至上会话
                下次发起（清除点=发起触发位），完成卡路径耗时判读面不灭 */}
            {pathMetrics !== null && (
              <div className="af-annot" style={{ marginTop: "var(--space-6)" }}>
                {pathInfoLine(pathMetrics)}
              </div>
            )}
            {/* U-R-03 T3（F9）：接收完成卡「打开目录」——open_recv_dir 命令（explorer
                拉起，壳内 recv 根目录源）；仅接收线（recvProgress 非空）与 Tauri 形态 */}
            {isTauri() && state === "completed" && recvProgress !== null && (
              <div
                style={{
                  marginTop: "var(--space-12)",
                  display: "flex",
                  alignItems: "center",
                  gap: "var(--space-10)",
                }}
              >
                <Button variant="default" size="sm" disabled={opening} onClick={onOpenDir}>
                  {opening ? "打开中…" : "打开目录"}
                </Button>
                {dirErr !== null && (
                  <span
                    className="af-mono"
                    style={{ fontSize: "var(--fs-11)", color: "var(--color-state-danger)" }}
                  >
                    {dirErr}
                  </span>
                )}
              </div>
            )}
            {/* 引擎变体码判别行（PC-02 GUI 验收实证：失败卡无详情抹掉唯一判别信息
                ——lastReason 过 codeText 映射（KI-063②：CODE_TEXT 命中换中文，未
                命中回退原串），STRICT 三分类口径同面统一） */}
            {state === "failed" && lastReason !== null && !lastReason.startsWith("重试中") && (
              <div
                className="af-mono"
                style={{
                  fontSize: "var(--fs-11)",
                  color: "var(--color-state-danger)",
                  marginTop: "4px",
                }}
              >
                {codeText(lastReason)}
              </div>
            )}
            {state === "failed" && lastReason === "strict_mode_blocked" && (
              <div style={{ color: "var(--color-state-danger)", marginTop: "4px" }}>
                已按你的严格直连选择终止：无法建立直连（strict_mode_blocked）
              </div>
            )}
            {/* U-C-04 T5（C-6）：strict start_send reject 落的三分类码 → 中文原因 +
                FR-10.9 提示语；未命中码不进此臂（lastReason 原样面归下方既有呈现） */}
            {state === "failed" && lastReason !== null && STRICT_CODE_TEXT[lastReason] && (
              <>
                <div style={{ color: "var(--color-state-danger)", marginTop: "4px" }}>
                  直连失败（{STRICT_CODE_TEXT[lastReason]}）——可关闭严格模式以启用中继兜底
                </div>
                {/* LAN-02 P1：本地网络权限 hint——仅 punch_timeout 且 sendStart catch 正则
                    命中 macOS 签名时追加（纯超时零误伤）；样式与既有提示行同级 */}
                {lastReason === "punch_timeout" && lastLocalNetHint && (
                  <div style={{ color: "var(--color-state-danger)", marginTop: "4px" }}>
                    若反复出现：请检查 macOS 系统设置 › 隐私与安全性 › 本地网络 中允许 AeroFold
                  </div>
                )}
              </>
            )}
            {state !== "completed" && lastReason && state !== "failed" && (
              <div style={{ color: "var(--color-text-secondary)", marginTop: "4px" }}>
                {/* KI-063②/C8（T4 F）：过 codeText 映射——direct_unavailable_relay 命中
                    「直连未达，已回中继」（prefer 回退原因行），未命中码回退原串不变 */}
                原因：{codeText(lastReason)}
                {/* 批 0 T2：429 retry_after_seconds 展示面（C-12/T2-7）——null 不渲染 */}
                {lastRetryAfter !== null && `（约 ${lastRetryAfter} 秒后重试）`}
              </div>
            )}
          </div>
        )}

        {(state === "awaiting_consent" || state === "transferring") && <DegradeNarrative />}

        {resumeHint && (
          <div className="af-annot" style={{ marginTop: "var(--space-10)" }}>
            {resumeHint}
          </div>
        )}
      </div>
      {/* 危险动作二次确认（UI-02 T2/UI-4）：彩排④——onConfirm 内先关窗再分发，
          handler 在包裹层拍板后才执行，原函数体不感知弹窗 */}
      <ConfirmDialog
        open={confirmAction !== null}
        onOpenChange={(o) => !o && setConfirmAction(null)}
        title="取消传输？"
        description="将中止当前会话的在途传输。"
        confirmLabel="确认取消"
        cancelLabel="继续传输"
        busy={cancelling}
        onConfirm={() => {
          const a = confirmAction;
          setConfirmAction(null);
          if (a === "send") onCancel();
          else if (a === "recv") onCancelRecv();
        }}
      />
    </div>
  );
}

/* 接收卡正文（U-R-02 T3 最小分支 + U-R-03 T4/C-6 扩展）：数据源 = recvProgress
   （recv-event 引擎事件，App.tsx RecvBridge 写入）。分片计数为引擎权威口径，字节/
   速率面在 C-2 载荷无源，禁折算伪造（G 纪律）——呈现总进度（Σ files 分片占比）+
   每文件行（file_id/分片计数/校验态，F14 Record 面）；载荷无文件名/字节面（G4），
   行标签用序号。 */
function RecvTransferBody({
  recv,
  pathText,
  infoLine,
}: {
  recv: RecvProgress;
  pathText: string;
  infoLine: string | null;
}) {
  // 总进度聚合（C-6）：Σ files 分片计数（总进度条唯一数据源；单文件位 file_id/
  // acked_in_file 顶层字段只反映「当前传输文件」，不再作总进度面）
  const entries = Object.entries(recv.files)
    .map(([id, f]) => ({ id: Number(id), ...f }))
    .sort((a, b) => a.id - b.id);
  let ackedSum = 0;
  let totalSum = 0;
  for (const f of entries) {
    ackedSum += f.acked_in_file;
    totalSum += f.total_in_file;
  }
  const recvPct = totalSum > 0 ? (ackedSum / totalSum) * 100 : 0;
  return (
    <div>
      <div style={{ display: "flex", justifyContent: "space-between", fontSize: "var(--fs-13)" }}>
        <span>
          总进度：<b className="af-num">{ackedSum}</b> / <b className="af-num">{totalSum}</b> 分片
        </span>
        <span className="af-num">
          已校验 <b className="af-num">{recv.files_verified}</b> 个文件
        </span>
      </div>
      <div style={barWrap}>
        <div
          style={{
            height: "100%",
            width: `${Math.min(100, Math.max(0, recvPct))}%`,
            background: "var(--color-action-primary)",
            transition: "width 400ms linear",
          }}
        />
      </div>
      {entries.length > 0 && (
        <div style={{ marginTop: "10px", fontSize: "var(--fs-12)" }}>
          {entries.map((f) => (
            <div
              key={f.id}
              style={{
                display: "flex",
                justifyContent: "space-between",
                gap: "var(--space-12)",
                lineHeight: 1.8,
              }}
            >
              <span>
                文件 <b className="af-num">{f.id + 1}</b>：
                <b className="af-num">{f.acked_in_file}</b> /{" "}
                <b className="af-num">{f.total_in_file}</b> 分片
              </span>
              <span
                style={{
                  color: f.verified ? "var(--color-state-success)" : "var(--color-text-secondary)",
                }}
              >
                {f.verified ? "✓ 已校验" : "接收中"}
              </span>
            </div>
          ))}
        </div>
      )}
      <div style={{ marginTop: "var(--space-10)" }}>
        <span className="af-badge af-badge-solid">{pathText}</span>
      </div>
      {/* K9 信息行（接收线传输中）：null 不渲染（缺席无信息行） */}
      {infoLine !== null && (
        <div className="af-annot" style={{ marginTop: "var(--space-6)" }}>
          {infoLine}
        </div>
      )}
    </div>
  );
}
