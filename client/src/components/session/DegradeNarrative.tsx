import { useSessionStore } from "../../state/store";

/* 降级因果链（FR-10.10）— 渲染 degrade.narrative 的 steps（stage/outcome/detail）+ eta_seconds。
   mock 当前场景不推此帧，本组件为帧到达即渲染的消费面（契约 §4 事件全集）。 */

export default function DegradeNarrative() {
  const narrative = useSessionStore((s) => s.narrative);
  if (!narrative || narrative.steps.length === 0) return null;
  return (
    <div
      style={{
        marginTop: "var(--space-12)",
        border: "1px dashed var(--color-border)",
        borderRadius: "4px",
        padding: "var(--space-12) var(--space-16)",
        fontSize: "var(--fs-12)",
      }}
    >
      <div style={{ fontWeight: 700, marginBottom: "8px", color: "var(--color-text-secondary)" }}>
        降级因果链（预计总耗时 {narrative.eta_seconds} s）
      </div>
      {narrative.steps.map((st, i) => (
        <div
          key={`${st.stage}-${i}`}
          style={{ display: "flex", gap: "var(--space-8)", lineHeight: 1.8 }}
        >
          <span className="af-tag">{st.stage}</span>
          <span style={{ fontWeight: 700 }}>{st.outcome}</span>
          <span style={{ color: "var(--color-text-secondary)" }}>{st.detail}</span>
        </div>
      ))}
    </div>
  );
}
