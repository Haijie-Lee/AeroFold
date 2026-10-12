import { useAppStore } from "../state/store";

/* AN-08 T2（C7 更枢纽）：hifi:248-256 sub-more 段落位——page-title「更多」+ page-desc
   「历史、收件箱与设置入口」+ card 容器内 list-row 三行（该屏已纳入 T8 对拍档，文案逐字钉死）。
   卡容器 = 既有 af-card（hifi .card 对应件，app.css 页题与卡片节）；内垫 af-card-b 沿
   全仓卡体既有用法（基线 card padding 16px 由此供给）。行样式值 = baseline-more.json
   list-row role props 实读（GC2 源①，.af-list-row 见 app.css 移动块）。 */

export function MobileMoreScreen() {
  // 「end 保持」行（传输历史/设置）经组件顶层订阅取得当前 end（C4 hook 纪律，禁回调内调 hook）
  const end = useAppStore((s) => s.end);
  const navGo = useAppStore((s) => s.navGo);
  return (
    <section>
      <div className="af-page-title">更多</div>
      <div className="af-page-desc">历史、收件箱与设置入口</div>
      <div className="af-card">
        <div className="af-card-b">
          {/* 末行 borderBottom:none = hifi:254 实文（行分隔线只落行间，末行无底线） */}
          <div className="af-list-row" onClick={() => navGo(end, "m-history")}><span>传输历史</span></div>
          <div className="af-list-row" onClick={() => navGo("receiver", "inbox")}><span>收件箱</span></div>
          <div className="af-list-row" style={{ borderBottom: "none" }} onClick={() => navGo(end, "m-settings")}><span>设置</span></div>
        </div>
      </div>
    </section>
  );
}
