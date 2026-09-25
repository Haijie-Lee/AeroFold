import * as Dialog from "@radix-ui/react-dialog";
import { useSessionStore } from "../../state/store";
import { postConsent, type ConsentDecision } from "../../lib/api/rest";

/* 降级确认（C8 知情三选）— Radix 受控：open = state==awaiting_consent。
   内容三要素：relay_region + measured_mbps + 预计耗时（total_bytes×8/(measured_mbps×1e6)，
   示例锚：100 MiB @ 3.2 mbps → 262.1s）+ 服务端带宽占用声明。
   Radix onOpenChange(false)（Esc/遮罩）= cancel。 */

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

  const open = state === "awaiting_consent" && awaiting !== null;
  const etaSec =
    awaiting && awaiting.measured_mbps > 0
      ? (totalBytes * 8) / (awaiting.measured_mbps * 1_000_000)
      : 0;

  const decide = (decision: ConsentDecision) => {
    if (sessionId) void postConsent(sessionId, decision);
  };

  return (
    <Dialog.Root
      open={open}
      onOpenChange={(o) => {
        if (!o) decide("cancel");
      }}
    >
      <Dialog.Portal>
        <Dialog.Overlay style={overlayStyle} />
        <Dialog.Content style={contentStyle} aria-describedby={undefined}>
          <Dialog.Title style={{ fontSize: "var(--fs-16)", fontWeight: 700 }}>
            直连未达标 · 是否改走中继？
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
          <div style={btnRow}>
            <button data-demo="consent-strict" className="af-btn" onClick={() => decide("strict")}>
              严格直连
            </button>
            <button data-demo="consent-cancel" className="af-btn" onClick={() => decide("cancel")}>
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
