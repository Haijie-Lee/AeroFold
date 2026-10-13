import { useSessionStore } from "../../state/store";
import { useDebouncedOffline } from "../../lib/useDebouncedOffline";

/* 全局断线横幅（UI-01 UI-5）：直读 sessionStore 的 wsHealth（传输层健康位），仅
   "down" 渲染——初值 "connecting" 防首连前闪现，onopen 翻 "up" 即撤。与
   receiverOnline 业务位分离（presence 真值语义零改）。AN-08 T7 起离线呈显经 3s
   去抖闸（FR-11.11/KI-047，语义见 hook）：down 到达 3s 内维持横幅缺席（窗前稳定
   态），>3s 仍 down 才现身；up 即撤零延迟。样式：app.css 无既有
   af-* banner 形态（UI-5 实读申报），最简内联样式沿 design-tokens 令牌
   （--color-state-danger/--fs-14/--color-text-inverse）；静态横幅无状态变体（G7）。 */
export default function ConnectionBanner() {
  const wsHealth = useSessionStore((s) => s.wsHealth);
  // wsHealth 三态映射进同一去抖闸：up→true / down→false / connecting→null（未就绪中性）
  const phase = useDebouncedOffline(wsHealth === "up" ? true : wsHealth === "down" ? false : null);
  if (phase !== "offline") return null;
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
