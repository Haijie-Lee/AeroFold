import { useCallback, useEffect, useState } from "react";
import {
  getHistory,
  getServerBase,
  isTauri,
  toCmdError,
  type HistoryItem,
} from "../lib/api/invoke";
import { formatBytes, formatTime, pathTypeLabel, shortId } from "../lib/format";
import { codeText, phaseText } from "../lib/copy";

/* AN-08 T3（C8 传输历史双端合段）：hifi:156-166 sub-history 段落位——getHistory 单源
   合段（无 role 过滤，与 Sender/ReceiverHistoryScreen 同 invoke，双端记录同列）。
   D-B 只读合段：行内零动作按钮——「继续发送」「残留清理」两动作留桌面双屏；
   错误态亦无重试钮（恢复 = 底导航切走再回，重挂载即重拉）。
   分页 UI 不做（设计稿 history 屏无分页件）：首页单页拉取，滚动分页登记
   FIDELITY-LOG（T8 聚合件，本屏时点该件尚不存在）。
   行渲染 = .af-list-row（T2 出账件）内主行（会话 shortId + 方向箭头 + 对端 shortId，
   箭头 → 发出 / ← 收到沿 hifi:160-161 实文）+ 次行（时间 · 大小 · 路径）+ 状态
   badge 三色；badge/tag/次行样式值 = baseline-history.json badge/tag/card-desc role
   props 实读（GC2 源①，值与 client tokens 既有档同值故全部走 token 引用）+ 上游
   hifi:29-31 形（inline-block 胶囊实底）——桌面 .af-tag/.af-badge 为边框 chip 异形件
   （app.css :254/:263），GC1 禁改故另起 af-list-row-* 族名。 */

const PAGE_LIMIT = 50;

// badge 三色（hifi:160-162 实文三变体）：completed=绿实底、failed=红实底、
// 其余历史态（paused/rejected/expired/abandoned/…）=中性浅底——历史终态集内
// 非成即败，余态无第三种语义色，归中性（与 hifi paused 用 .tag 同判）
function stateBadge(state: string) {
  const label = phaseText(state);
  if (state === "completed") {
    return <span className="af-list-row-badge">{label}</span>;
  }
  if (state === "failed") {
    return (
      <span className="af-list-row-badge af-list-row-badge-danger">{label}</span>
    );
  }
  return <span className="af-list-row-tag">{label}</span>;
}

export function MobileHistoryScreen() {
  const [items, setItems] = useState<HistoryItem[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<{ code: string; message: string } | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      // server 实取 + 首页单页（cursor=null）：C8 钉死调用形，与两旧屏 :46/:33 同形
      const base = await getServerBase();
      const page = await getHistory(base, null, PAGE_LIMIT);
      setItems(page.items);
    } catch (e) {
      setError(toCmdError(e));
    } finally {
      setLoading(false);
    }
  }, []);

  // 沿两旧屏同形 isTauri 闸：浏览器 demo 线不触 invoke，恒空态（T3 空态屏截前提——
  // store 无 history demo 字段，历史唯一来源即此 invoke，浏览器不可达）
  useEffect(() => {
    if (isTauri()) void load();
    else setLoading(false);
  }, [load]);

  return (
    <section>
      <div className="af-page-title">传输历史</div>
      <div className="af-page-desc">发送/接收双端合段；卡片列表替代表格。</div>

      <div className="af-card">
        <div className="af-card-b">
          {error ? (
            <div className="af-annot" role="alert">
              <b>加载失败</b>（{codeText(error.code)}）：{error.message}
            </div>
          ) : loading ? (
            <div
              style={{
                padding: "var(--space-24) 0",
                textAlign: "center",
                color: "var(--color-text-secondary)",
              }}
            >
              加载中…
            </div>
          ) : items.length === 0 ? (
            <div
              style={
                // 字号 13px = baseline-history.json empty-note role props（GC2 源①）
                {
                  padding: "var(--space-24) 0",
                  textAlign: "center",
                  color: "var(--color-text-secondary)",
                  fontSize: "var(--fs-13)",
                }
              }
            >
              暂无传输记录——发起或接收投递后，这里会显示会话历史。
            </div>
          ) : (
            items.map((s, i) => (
              <div
                className="af-list-row"
                key={s.session_id}
                // 末行无底线 = hifi:162 实文（行分隔线只落行间，T2 枢纽行同判）
                style={
                  i === items.length - 1 ? { borderBottom: "none" } : undefined
                }
              >
                <span>
                  {shortId(s.session_id)}
                  {s.role === "sender" ? " → " : " ← "}
                  {shortId(s.peer_device_id)}
                  <span className="af-list-row-sub">
                    {formatTime(s.created_at)} · {formatBytes(s.total_bytes)} ·{" "}
                    {pathTypeLabel(s.path_type)}
                  </span>
                </span>
                {stateBadge(s.state)}
              </div>
            ))
          )}
        </div>
      </div>
    </section>
  );
}
