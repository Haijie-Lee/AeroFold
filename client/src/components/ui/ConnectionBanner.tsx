import { useSessionStore } from "../../state/store";

/* 全局断线横幅（UI-01 UI-5）：直读 sessionStore 的 wsHealth（传输层健康位），仅
   "down" 渲染——初值 "connecting" 防首连前闪现，onopen 翻 "up" 即撤。与
   receiverOnline 业务位分离（presence 真值语义零改）。样式：app.css 无既有
   af-* banner 形态（UI-5 实读申报），最简内联样式沿 design-tokens 令牌
   （--color-state-danger/--fs-14/--color-text-inverse）；静态横幅无状态变体（G7）。 */
export default function ConnectionBanner() {
  const wsHealth = useSessionStore((s) => s.wsHealth);
  if (wsHealth !== "down") return null;
  return (
    <div
      role="alert"
      style={{
        background: "var(--color-state-danger)",
        color: "var(--color-text-inverse)",
        padding: "var(--space-8) var(--space-32)",
        textAlign: "center",
        fontSize: "var(--fs-14)",
      }}
    >
      与服务器的连接已断开，正在重连…
    </div>
  );
}
