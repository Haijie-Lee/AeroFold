import { useAppStore, type ViewId } from "../../state/store";

/* AN-08 T2（C6）：移动底导航五项——发送/接收/传输/体检/更多。设计零图标
   （hifi:259-263 实文 = button>span 纯文本，禁自行加图标）；激活类挂内层 span
   （af-nav-item-on）。跳转统一走 navGo（C4）——当前 end 只在组件顶层订阅取得，
   禁在点击回调内调 hook（rules of hooks，炸点在运行时）。 */

// 激活派生（C6 表逐字）：前四项各 view 单员；更多 = 其余八 view 全员
//（枢纽本体 + 合段子屏 + 端内既有屏，任一在场即更多激活）
const MORE_VIEWS: ReadonlySet<ViewId> = new Set<ViewId>([
  "more",
  "m-history",
  "m-settings",
  "inbox",
  "send-history",
  "recv-history",
  "send-settings",
  "recv-settings",
]);

export function MobileBottomNav() {
  const end = useAppStore((s) => s.end);
  const view = useAppStore((s) => s.view);
  const navGo = useAppStore((s) => s.navGo);
  return (
    <nav className="af-bottom-nav" aria-label="主导航">
      {/* label 与闭合标签同行内联书写——plan 验证锚按 `>标签</span>` grep 计数（恰 5） */}
      <button className="af-nav-item" onClick={() => navGo("sender", "send")}><span className={view === "send" ? "af-nav-item-on" : undefined}>发送</span></button>
      <button className="af-nav-item" onClick={() => navGo("receiver", "standby")}><span className={view === "standby" ? "af-nav-item-on" : undefined}>接收</span></button>
      <button className="af-nav-item" onClick={() => navGo("sender", "transfer")}><span className={view === "transfer" ? "af-nav-item-on" : undefined}>传输</span></button>
      <button className="af-nav-item" onClick={() => navGo("sender", "checkup")}><span className={view === "checkup" ? "af-nav-item-on" : undefined}>体检</span></button>
      <button className="af-nav-item" onClick={() => navGo(end, "more")}><span className={MORE_VIEWS.has(view) ? "af-nav-item-on" : undefined}>更多</span></button>
    </nav>
  );
}
