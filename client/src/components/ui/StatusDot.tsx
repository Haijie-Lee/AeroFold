interface StatusDotProps {
  state: "online" | "offline" | "pending";
}

/* 状态双通道（NFR-6.2）：颜色 + 形状，离线=空心、在线=实心、未决=半填充（hifi .dot 形态） */
export default function StatusDot({ state }: StatusDotProps) {
  const cls =
    state === "online"
      ? "border-[var(--color-state-success)] bg-[var(--color-state-success)]"
      : state === "offline"
        ? "border-[var(--color-text-secondary)] bg-transparent"
        : "border-[var(--color-state-success)]";
  const halfFill =
    state === "pending"
      ? { background: "linear-gradient(90deg, var(--color-state-success) 50%, transparent 50%)" }
      : undefined;
  return (
    <span
      className={`inline-block h-[9px] w-[9px] rounded-full border-[1.5px] border-solid ${cls}`}
      style={halfFill}
      aria-hidden="true"
    />
  );
}
