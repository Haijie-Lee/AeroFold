import * as Dialog from "@radix-ui/react-dialog";
import Button from "./Button";

/* 通用确认弹窗（UI-02 T1，UI-4 破坏性操作前置）：Radix 受控四件套与内联样式沿
   AwaitingConsentDialog 同形态复用（该处样式对象未导出，此处按同源定义）；确认钮 =
   danger variant（busy 期间 disabled 防双击重复确认），取消钮 = ghost。
   description 为普通 <p> 而非 Dialog.Description，Content 上 aria-describedby=
   {undefined} 沿 AwaitingConsentDialog 先例——无辅助描述面时压掉 Radix 告警。 */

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
  padding: "var(--space-24) var(--space-28)",
  color: "var(--color-text-primary)",
};

const btnRow: React.CSSProperties = {
  display: "flex",
  gap: "var(--space-12)",
  marginTop: "var(--space-22)",
  justifyContent: "flex-end",
};

interface ConfirmDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  title: string;
  description: string;
  confirmLabel: string;
  cancelLabel: string;
  onConfirm: () => void;
  busy?: boolean;
}

export default function ConfirmDialog({
  open,
  onOpenChange,
  title,
  description,
  confirmLabel,
  cancelLabel,
  onConfirm,
  busy,
}: ConfirmDialogProps) {
  return (
    <Dialog.Root open={open} onOpenChange={onOpenChange}>
      <Dialog.Portal>
        <Dialog.Overlay style={overlayStyle} />
        <Dialog.Content style={contentStyle} aria-describedby={undefined}>
          <Dialog.Title style={{ fontSize: "var(--fs-16)", fontWeight: 700 }}>{title}</Dialog.Title>
          <p style={{ marginTop: "14px", fontSize: "var(--fs-13)", lineHeight: 1.9 }}>
            {description}
          </p>
          <div style={btnRow}>
            <Button variant="ghost" onClick={() => onOpenChange(false)}>
              {cancelLabel}
            </Button>
            <Button variant="danger" disabled={busy} onClick={onConfirm}>
              {confirmLabel}
            </Button>
          </div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
