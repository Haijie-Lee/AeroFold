import * as Dialog from "@radix-ui/react-dialog";
import { useState } from "react";
import { useSessionStore } from "../../state/store";
import {
  acceptSession,
  postConsent,
  rejectSession,
  type ConsentDecision,
} from "../../lib/api/rest";

/* 降级确认（C8 知情三选）— Radix 受控，双开窗路径：
   mock 路径 = state==awaiting_consent（fallback.verdict below_floor 推入；真服务端不发
   该事件）+ MOCK_MODE 闸，内容三要素：relay_region + measured_mbps + 预计耗时
   （total_bytes×8/(measured_mbps×1e6)，示例锚：100 MiB @ 3.2 mbps → 262.1s）+ 服务端
   带宽占用声明；三 data-demo 按钮为 demo 录证专用（demoRun.ts 定位消费），保留。
   真路径（T8b）= store.relayOffer 到位且 role=guest（真服务端 connect.session_offer
   推入）即弹窗，accept/reject 走真 REST 封装（C-J）；mock 线恒不发该事件，零回归。
   Radix onOpenChange(false)（Esc/遮罩）：mock 路径 = cancel；真路径 = 关即弃票清
   relayOffer 位（P1：真链弹窗必须可关）。
   台账（T8b）：mock 判定形态 = 显式 dev 开关 import.meta.env.DEV（vite dev 才有
   /__mock 控制面可打，checklist §2-2；生产构建下 postConsent 分支整体不可达）。 */

// reject body 的 reason 契约 §3.6 必填 ≤256；T8b 无 reason 采集面，取简固定文案
const REJECT_REASON = "declined by receiver";

const overlayStyle: React.CSSProperties = {
  position: "fixed",
  inset: 0,
  background: "rgba(0, 0, 0, 0.45)",
};

const contentStyle: React.CSSProperties = {
  position: "fixed",
  top: "50%",
  left: "50%",
  transform: "translate(-50%, -50%)",
  width: "min(520px, calc(100vw - 48px))",
  background: "var(--color-bg-surface)",
  border: "1px solid var(--color-border)",
  borderRadius: "8px",
  padding: "24px 28px",
  color: "var(--color-text-primary)",
};

const btnRow: React.CSSProperties = {
  display: "flex",
  gap: "12px",
  marginTop: "22px",
  justifyContent: "flex-end",
};

export default function AwaitingConsentDialog() {
  const state = useSessionStore((s) => s.state);
  const awaiting = useSessionStore((s) => s.awaiting);
  const sessionId = useSessionStore((s) => s.sessionId);
  const totalBytes = useSessionStore((s) => s.progress.total_bytes);
  const relayOffer = useSessionStore((s) => s.relayOffer);

  // mock 路径加 relayOffer===null 守卫：真/mock 开窗源互斥，防两套按钮同屏
  const mockOpen =
    import.meta.env.DEV && state === "awaiting_consent" && awaiting !== null && relayOffer === null;
  // 角色表（P1 终审，钉点 1/2，另一处在 App.tsx SendBridge 触发闸）：
  // host = 发送端自动跑（SendBridge 起跑发送）/ guest = 弹窗（本组件，接收端 UI）——
  // host 票不进本弹窗，发送端壳不再出现不可关闭的接收端确认框
  const realOpen = relayOffer !== null && relayOffer.role === "guest";
  const open = mockOpen || realOpen;
  const etaSec =
    awaiting && awaiting.measured_mbps > 0
      ? (totalBytes * 8) / (awaiting.measured_mbps * 1_000_000)
      : 0;

  const decide = (decision: ConsentDecision) => {
    if (sessionId) void postConsent(sessionId, decision);
  };

  // 真路径 accept/reject：成败皆清 relayOffer 关弹窗（P1：失败路径 404 等重试无意义，
  // 位残留 = 不可关弹窗回归）；请求期间按钮禁用（双击防抖），失败 console 留痕
  const [pending, setPending] = useState(false);
  const decideReal = (accept: boolean) => {
    if (!relayOffer || pending) return;
    setPending(true);
    void (
      accept
        ? acceptSession(relayOffer.session_id)
        : rejectSession(relayOffer.session_id, REJECT_REASON)
    )
      .catch((err) => {
        console.error("[aerofold-consent] session accept/reject 失败：", err);
      })
      .finally(() => {
        useSessionStore.getState().set({ relayOffer: null });
        setPending(false);
      });
  };

  return (
    <Dialog.Root
      open={open}
      onOpenChange={(o) => {
        if (o) return;
        if (mockOpen) decide("cancel");
        // 真路径 Esc/遮罩可关（P1）：关即弃票清位，防 offer 位残留成幽灵弹窗
        else if (realOpen) useSessionStore.getState().set({ relayOffer: null });
      }}
    >
      <Dialog.Portal>
        <Dialog.Overlay style={overlayStyle} />
        <Dialog.Content style={contentStyle} aria-describedby={undefined}>
          <Dialog.Title style={{ fontSize: "var(--fs-16)", fontWeight: 700 }}>
            {mockOpen ? "直连未达标 · 是否改走中继？" : "收到中继会话 · 是否接受？"}
          </Dialog.Title>
          {awaiting && (
            <div style={{ marginTop: "14px", fontSize: "var(--fs-13)", lineHeight: 1.9 }}>
              <div>
                中继区域：<b>{awaiting.relay_region}</b> · 实测中继速率：
                <b className="af-num">{awaiting.measured_mbps.toFixed(1)} Mbps</b>（低于直连下限）
              </div>
              <div>
                预计耗时：约 <b className="af-num">{etaSec.toFixed(1)} 秒</b>（
                {fmtBytes(totalBytes)} @ {awaiting.measured_mbps.toFixed(1)} Mbps）
              </div>
              <div style={{ color: "var(--color-state-danger)" }}>
                注意：中继兜底将占用服务端带宽，速率受中继节点限制。
              </div>
            </div>
          )}
          {realOpen && relayOffer && (
            <div style={{ marginTop: "14px", fontSize: "var(--fs-13)", lineHeight: 1.9 }}>
              <div>
                中继节点 <b className="af-num">{relayOffer.relay_urls.length}</b> 个 · 速率提示
                <b className="af-num">{relayOffer.rate_hint}</b> Mbps
              </div>
              <div>票面有效期至 {relayOffer.expires_at}</div>
              <div style={{ color: "var(--color-state-danger)" }}>
                注意：中继兜底将占用服务端带宽，速率受中继节点限制。
              </div>
            </div>
          )}
          {mockOpen ? (
            <div style={btnRow}>
              <button
                data-demo="consent-strict"
                className="af-btn"
                onClick={() => decide("strict")}
              >
                严格直连
              </button>
              <button
                data-demo="consent-cancel"
                className="af-btn"
                onClick={() => decide("cancel")}
              >
                取消
              </button>
              <button
                data-demo="consent-continue"
                className="af-btn af-btn-primary"
                onClick={() => decide("continue")}
              >
                继续（接受中继速率）
              </button>
            </div>
          ) : (
            <div style={btnRow}>
              <button className="af-btn" disabled={pending} onClick={() => decideReal(false)}>
                {pending ? "处理中…" : "拒绝"}
              </button>
              <button
                className="af-btn af-btn-primary"
                disabled={pending}
                onClick={() => decideReal(true)}
              >
                {pending ? "处理中…" : "接受"}
              </button>
            </div>
          )}
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

function fmtBytes(bytes: number): string {
  if (bytes >= 1024 ** 3) return `${(bytes / 1024 ** 3).toFixed(1)} GB`;
  if (bytes >= 1024 ** 2) return `${(bytes / 1024 ** 2).toFixed(0)} MB`;
  if (bytes >= 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${bytes} B`;
}
