import { useShallow } from "zustand/react/shallow";
import ConfirmDialog from "./ConfirmDialog";
import { settleMeteredPrompt, useMeteredPrompt } from "../../lib/meteredGate";

/* AN-11 T2/T3：计量确认窗承接口（App 顶层常驻单例）——弹窗本体零新造（ConfirmDialog
   既有件复用，裁定钉死），本件只做 store→props 投递与裁决收口：确认 onConfirm →
   settle(true)；取消/Esc/遮罩 onOpenChange(false) → settle(false)。闸语义（弹窗文案/
   谓词/取消流）在 meteredGate.ts 单源，此处零逻辑。 */
export default function MeteredPromptDialog() {
  // 对象选择器必配 useShallow（SessionCard 判例同款）——无浅比较则 zustand v5 每次
  // set 生成新对象引用全字段重渲
  const { open, title, description, confirmLabel, cancelLabel } = useMeteredPrompt(
    useShallow((s) => ({
      open: s.open,
      title: s.title,
      description: s.description,
      confirmLabel: s.confirmLabel,
      cancelLabel: s.cancelLabel,
    })),
  );
  return (
    <ConfirmDialog
      open={open}
      onOpenChange={(o) => {
        if (!o) settleMeteredPrompt(false);
      }}
      title={title}
      description={description}
      confirmLabel={confirmLabel}
      cancelLabel={cancelLabel}
      onConfirm={() => settleMeteredPrompt(true)}
    />
  );
}
