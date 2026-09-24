import { useEffect } from "react";
import { useAppStore, type ViewId } from "./state/store";
import { SendScreen } from "./screens/SendScreen";
import { ReceiveScreen } from "./screens/ReceiveScreen";
import { SettingsScreen } from "./screens/SettingsScreen";
import StatusDot from "./components/ui/StatusDot";

const NAV: Array<{ id: ViewId; label: string; cap: string; key: string }> = [
  { id: "send", label: "发送", cap: "拖拽 · 密钥 · 门控", key: "1" },
  { id: "receive", label: "接收", cap: "密钥 · 白名单 · 常驻", key: "2" },
  { id: "settings", label: "设置", cap: "服务器 · 缓存 · 传输", key: "3" },
];

export default function App() {
  const view = useAppStore((s) => s.view);
  const setView = useAppStore((s) => s.setView);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const hit = NAV.find((n) => n.key === e.key);
      if (hit) setView(hit.id);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [setView]);

  return (
    <div>
      <header className="af-header">
        <div className="af-wordmark">AeroFold</div>
        <nav className="af-endtabs" aria-label="端切换">
          <button className="af-endtab af-endtab-on">发送端</button>
          <button className="af-endtab">接收端</button>
          <button className="af-endtab">云端管理端</button>
        </nav>
        <div className="af-wfnote">
          <button
            className="af-btn af-btn-sm af-btn-ghost"
            style={{ color: "var(--color-text-inverse)" }}
          >
            回看首次引导
          </button>
          <span>可信蓝 · 状态清晰 · 无障碍</span>
        </div>
      </header>

      <div style={{ padding: "36px 32px 72px", maxWidth: "1480px", margin: "0 auto" }}>
        <div className="af-shell">
          <aside className="af-side">
            <div className="af-side-title">AEROFOLD · 发送端</div>
            {NAV.map((n) => (
              <button
                key={n.id}
                data-view={n.id}
                onClick={() => setView(n.id)}
                aria-current={view === n.id ? "page" : undefined}
                className={`af-side-item ${view === n.id ? "af-side-item-on" : ""}`}
              >
                {n.label}
                <span className="af-side-cap">{n.cap}</span>
              </button>
            ))}
            <div className="af-side-info">
              <span className="inline-flex items-center gap-2">
                <StatusDot state="online" />
                已连接服务端
              </span>
              <br />
              relay.example.cn · 28ms
              <br />
              设备：WIN-OFFICE-BJ
              <br />
              角色：仅发送
            </div>
          </aside>

          <main className="af-main">
            {view === "send" && <SendScreen />}
            {view === "receive" && <ReceiveScreen />}
            {view === "settings" && <SettingsScreen />}
          </main>
        </div>
      </div>
    </div>
  );
}
