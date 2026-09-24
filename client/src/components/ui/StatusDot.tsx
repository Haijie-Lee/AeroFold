interface StatusDotProps {
  state: "online" | "offline" | "pending";
}

/* 状态双通道（NFR-6.2）：颜色 + 形状，离线=空心、在线=实心、未决=半填充 */
export default function StatusDot({ state }: StatusDotProps) {
  const cls =
    state === "online"
      ? "border-[var(--color-state-success)] bg-[var(--color-state-success)]"
      : state === "offline"
        ? "border-[var(--color-state-danger)] bg-transparent"
        : "border-[var(--color-text-secondary)] bg-[var(--color-text-secondary)]/50";
  return <span className={`inline-block h-3 w-3 rounded-full border-2 ${cls}`} aria-hidden="true" />;
}
