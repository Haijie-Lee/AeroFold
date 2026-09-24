import { useEffect } from "react";
import { useAppStore, type ViewId } from "./state/store";
import { SendScreen } from "./screens/SendScreen";
import { ReceiveScreen } from "./screens/ReceiveScreen";
import { SettingsScreen } from "./screens/SettingsScreen";

const NAV: Array<{ id: ViewId; label: string; key: string }> = [
  { id: "send", label: "发送", key: "1" },
  { id: "receive", label: "接收", key: "2" },
  { id: "settings", label: "设置", key: "3" },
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
    <div className="flex h-screen">
      <nav className="w-48 shrink-0 border-r border-[var(--color-border)] p-4" aria-label="主导航">
        <div className="mb-4 text-lg font-bold" style={{ fontFamily: "var(--font-display)" }}>
          AEROFOLD
        </div>
        {NAV.map((n) => (
          <button
            key={n.id}
            data-view={n.id}
            onClick={() => setView(n.id)}
            aria-current={view === n.id ? "page" : undefined}
            className={`mb-1 block w-full rounded px-3 py-2 text-left ${
              view === n.id ? "af-panel font-semibold" : "hover:bg-[var(--color-bg-muted)]"
            }`}
          >
            {n.label}
          </button>
        ))}
      </nav>
      <main className="flex-1 overflow-auto p-8">
        {view === "send" && <SendScreen />}
        {view === "receive" && <ReceiveScreen />}
        {view === "settings" && <SettingsScreen />}
      </main>
    </div>
  );
}
