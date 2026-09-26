import { useEffect, useState, type ReactNode, type JSX } from "react";
import { useAppStore, type EndId, type ViewId } from "./state/store";
import { SendScreen } from "./screens/SendScreen";
import { ReceiveScreen } from "./screens/ReceiveScreen";
import { SettingsScreen } from "./screens/SettingsScreen";
import { TransferScreen } from "./screens/TransferScreen";
import { CheckupScreen } from "./screens/CheckupScreen";
import { SenderHistoryScreen } from "./screens/SenderHistoryScreen";
import { InboxScreen } from "./screens/InboxScreen";
import { BrowserVariantScreen } from "./screens/BrowserVariantScreen";
import { ReceiverHistoryScreen } from "./screens/ReceiverHistoryScreen";
import { ReceiverSettingsScreen } from "./screens/ReceiverSettingsScreen";
import { CloudScreen } from "./screens/CloudScreen";
import StatusDot from "./components/ui/StatusDot";
import Onboarding from "./components/ui/Onboarding";
import PresenceIndicator from "./components/ui/PresenceIndicator";

/* 三端壳（frontend-handoff §1 / hifi #end-* 结构）：
   header 端切换 tab 裁剪侧栏导航与信息盒；cloud 端无侧栏壳（整页看板）。 */

interface NavItem {
  id: ViewId;
  label: string;
  cap: string;
}

interface EndConfig {
  sideTitle: string;
  nav: NavItem[];
  info: ReactNode;
}

const ENDS: Record<Exclude<EndId, "cloud">, EndConfig> = {
  sender: {
    sideTitle: "AEROFOLD · 发送端",
    nav: [
      { id: "send", label: "发送", cap: "拖拽 · 密钥 · 门控" },
      { id: "transfer", label: "传输", cap: "状态机 · 降级叙事" },
      { id: "checkup", label: "链路体检", cap: "体检报告 · 先验" },
      { id: "send-history", label: "传输历史", cap: "FR-7.2 · 失败重试" },
      { id: "send-settings", label: "设置", cap: "服务器 · 缓存 · 传输" },
    ],
    info: (
      <>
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
      </>
    ),
  },
  receiver: {
    sideTitle: "AEROFOLD · 接收端",
    nav: [
      { id: "standby", label: "待命", cap: "密钥 · 白名单 · 常驻" },
      { id: "inbox", label: "收件箱", cap: "确认 · 进度 · 待续收" },
      { id: "browser", label: "浏览器收件变体", cap: "未装客户端时" },
      { id: "recv-history", label: "接收历史", cap: "FR-5.7 · 残留清理" },
      { id: "recv-settings", label: "设置", cap: "存放路径 · 密钥 · 续传" },
    ],
    info: (
      <>
        <span className="inline-flex items-center gap-2">
          <StatusDot state="online" />
          常驻待命中
        </span>
        <br />
        后台 Agent + 托盘运行
        <br />
        设备：MacBook-Pro-M4
        <br />
        角色：仅接收
      </>
    ),
  },
};

const SCREENS: Record<ViewId, () => JSX.Element> = {
  send: SendScreen,
  transfer: TransferScreen,
  checkup: CheckupScreen,
  "send-history": SenderHistoryScreen,
  "send-settings": SettingsScreen,
  standby: ReceiveScreen,
  inbox: InboxScreen,
  browser: BrowserVariantScreen,
  "recv-history": ReceiverHistoryScreen,
  "recv-settings": ReceiverSettingsScreen,
  "cloud-dashboard": CloudScreen,
};

export default function App() {
  const end = useAppStore((s) => s.end);
  const view = useAppStore((s) => s.view);
  const setEnd = useAppStore((s) => s.setEnd);
  const setView = useAppStore((s) => s.setView);

  const nav = end === "cloud" ? [] : ENDS[end].nav;

  /* hifi 每次加载即显示引导层（无持久化），跟随基线 = 初值 true */
  const [obOpen, setObOpen] = useState(true);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      /* 数字键 1-5 切视图为 React 侧新增（hifi 无键盘导航）；输入焦点与修饰键组合
         必须放行，否则在密钥/路径输入框里敲数字会整页切走（2026-09-25 实证 bug） */
      if (e.ctrlKey || e.metaKey || e.altKey) return;
      const t = e.target as HTMLElement | null;
      if (
        t &&
        (t.tagName === "INPUT" ||
          t.tagName === "TEXTAREA" ||
          t.tagName === "SELECT" ||
          t.isContentEditable)
      )
        return;
      const hit = nav[Number(e.key) - 1];
      if (hit) setView(hit.id);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [nav, setView]);

  return (
    <div>
      <header className="af-header">
        <div className="af-wordmark">AeroFold</div>
        <nav className="af-endtabs" aria-label="端切换">
          <button
            data-end="sender"
            onClick={() => setEnd("sender")}
            aria-current={end === "sender" ? "page" : undefined}
            className={`af-endtab ${end === "sender" ? "af-endtab-on" : ""}`}
          >
            发送端
          </button>
          <button
            data-end="receiver"
            onClick={() => setEnd("receiver")}
            aria-current={end === "receiver" ? "page" : undefined}
            className={`af-endtab ${end === "receiver" ? "af-endtab-on" : ""}`}
          >
            接收端
          </button>
          <button
            data-end="cloud"
            onClick={() => setEnd("cloud")}
            aria-current={end === "cloud" ? "page" : undefined}
            className={`af-endtab ${end === "cloud" ? "af-endtab-on" : ""}`}
          >
            云端管理端
          </button>
        </nav>
        {/* presence 指示（U-C-01 T9/C-11 最小视觉）：消费 presence://status；
            非 Tauri 环境（浏览器 dev/demo）恒离线渲染，demo 路径零改动 */}
        <PresenceIndicator />
        <div className="af-wfnote">
          <button
            className="af-btn af-btn-sm af-btn-ghost"
            style={{ color: "var(--color-text-inverse)" }}
            onClick={() => setObOpen(true)}
          >
            回看首次引导
          </button>
          <span>可信蓝 · 状态清晰 · 无障碍</span>
        </div>
      </header>

      <div className="af-page">
        {end === "cloud" ? (
          /* cloud 端无侧栏壳（hifi #end-cloud 直接铺内容） */
          <CloudScreen />
        ) : (
          <div className="af-shell">
            <aside className="af-side">
              <div className="af-side-title">{ENDS[end].sideTitle}</div>
              {nav.map((n) => (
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
              <div className="af-side-info">{ENDS[end].info}</div>
            </aside>

            <main className="af-main">
              {(() => {
                const Screen = SCREENS[view];
                return <Screen />;
              })()}
            </main>
          </div>
        )}
      </div>

      <Onboarding
        open={obOpen}
        onClose={() => setObOpen(false)}
        onPick={(role) => {
          setEnd(role);
          setObOpen(false);
        }}
      />
    </div>
  );
}
