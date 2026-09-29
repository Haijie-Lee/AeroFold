# UC-01 传输页图例卡移除 + 收件箱真化 plan（ML 级）

> 程序：client-021 Unit UC-01（charter = .campaign/pipeline/client-021.md）。来源 = 0.2.0 真人回归用户反馈（图例卡定性静态示例未处理；收件箱要显示接收状态）。
> 执行者须知：本 plan 自包含；本单元**零 Rust/服务端改动**（纯 TS 面），闸 = npm build + grep 机检。

## §1 目标

传输页删除「会话状态机（图例）」静态卡；收件箱屏以真源重建（待确认/接收中/待续收/已完成四块只读聚合卡）并恢复导航项。待续收「继续」按钮归 UC-04（本单元只读 tag）。

## §2 现状锚点

| 事实 | 位置 |
|---|---|
| 传输屏现态（UR-04 版） | `client/src/screens/TransferScreen.tsx`——图例卡（af-legendflow 两块）+ hasSession ? SessionCard : 空态 |
| 接收端 nav 现 3 项 | `client/src/App.tsx` ENDS.receiver.nav = standby/recv-history/recv-settings（inbox 行 UR-03 已删） |
| ViewId 现 8 值 | `client/src/state/store.ts:7-15`（inbox/browser/cloud-dashboard 三成员 UR-03 已删） |
| PairRequestPayload | `client/src/state/store.ts:98` 区域：`{sender:{device_id,name,platform}, ip, files:Array<{rel_path,size,hash}>, total_bytes}` |
| RecvProgress | `client/src/state/store.ts:103-125`：`{file_id, acked_in_file, total_in_file, files_verified, done, bytes_total, files: Record<number,{acked_in_file,total_in_file,verified}>}` |
| history 查询 | `client/src/lib/api/invoke.ts` `getHistory(server, cursor?, limit?)` → `HistoryPage{items: HistoryItem[11 字段], next_cursor}`（UR-02；HistoryItem 含 role/state/transferred_bytes/total_bytes/created_at/peer_device_id） |
| 打开接收目录 | `invoke.ts:458` `openRecvDir()`（RECV_DIR_MISSING/NOT_DIR reject 面） |
| 既有可复用件 | `isTauri/getServerBase/toCmdError`（invoke.ts）、`formatBytes/formatTime/shortId`（lib/format.ts）、`SessionCard`（components/session——收中卡直接复用）、UR-02 双屏的三态面+空态翻页形态（F9 判例：空态且 hasMore 也要渲染加载更多） |
| 确认动作唯一面 | `AwaitingConsentDialog`（App 全局常驻弹窗）——收件箱待确认卡只读引导，不内嵌按钮（D2） |
| 闸 | `cd client && npm run build`（tsc Record 穷尽性+类型链）；client-smoke CI |

## §3 设计决策

- **D1 图例卡整块删除**：TransferScreen 删两块 af-legendflow 卡（含卡片外壳），保留 hasSession/空态骨架；页描述句保留（它描述真数据行为）。CSS 类定义留档不删（机检只查 tsx 面）。
- **D2 收件箱 = 只读聚合四块卡**（动作面唯一在弹窗）：
  - 待确认：`incomingRequest !== null` → 卡显示 来源 name（缺省 device_id）/文件数/总量 + 提示「请在弹出的确认窗口中操作」；null → 卡显示「暂无待确认请求」。不内嵌接受/拒绝按钮。
  - 接收中：`recvProgress !== null` → 渲染 `<SessionCard />`（真进度/取消接收复用件）；null → 「当前无接收中的会话」。
  - 待续收：`getHistory` 首页（limit 50）过滤 `role==="receiver" && state==="paused"` → 行：会话短 id / 来源 peer 短 id / 已收（transferred_bytes）/ 总量 / 发起时间 + 每行 tag「等待对端重发」；无 → 「暂无待续收会话」。
  - 已完成：同源过滤 `role==="receiver" && state==="completed"` → 行：会话短 id / 来源 / 已收/总量 / 发起时间；卡头右「打开接收目录」按钮（openRecvDir，接收根目录语义；reject 落 code 短行，SessionCard dirErr 判例同形）。
- **D3 history 分页形态照抄 UR-02**：load/loadMore/moreError 独立/空态且 hasMore 渲染加载更多（F9 判例）；error 面 code+重试；!isTauri → 空态卡。
- **D4 导航/类型链恢复**：store.ts ViewId 加回 `"inbox"`；App.tsx receiver nav 在 standby 后插 `{ id: "inbox", label: "收件箱", cap: "确认 · 进度 · 待续收" }`、SCREENS 加映射、import InboxScreen。END_DEFAULT_VIEW 不动（receiver 默认 standby）。
- **D5 两卡数据源去重**：待续收/已完成共用一次 getHistory 首页加载（单 state：items 全量，渲染时各 filter），loadMore 追加后双卡同步。

## §4 任务分解

### T1 TransferScreen 图例卡删除

删「会话状态机（图例）」整卡（:18-46 单个 af-card 含内部两块 af-legendflow），文件头注**改写**：首句「会话状态机图例（域文档）」句删除（删卡后失真），替换为「真会话卡 + 空态（图例卡已按用户裁定移除，client-021 UC-01）」。其余零改（文件 imports 仅 SessionCard+useSessionStore，删卡后零未用）。

### T2 导航/类型链恢复

1. `src/state/store.ts` ViewId 联合加回 `| "inbox"`（standby 之后，注释标 UC-01 恢复）。
2. `src/App.tsx`：import 行逐字 `import { InboxScreen } from "./screens/InboxScreen";`（named import，与既有 8 屏同形——勿写默认导入）；receiver nav standby 行后插入 inbox 项；SCREENS 加 `inbox: InboxScreen,`。

### T3 InboxScreen.tsx 全文重写（新文件）

```tsx
import Button from "../components/ui/Button";
import SessionCard from "../components/session/SessionCard";
import { useCallback, useEffect, useState } from "react";
import {
  getHistory,
  getServerBase,
  isTauri,
  openRecvDir,
  toCmdError,
  type HistoryItem,
} from "../lib/api/invoke";
import { useSessionStore } from "../state/store";
import { formatBytes, formatTime, shortId } from "../lib/format";

/* 收件箱（client-021 UC-01 真化重建）：四块只读聚合卡——待确认（incomingRequest，
   动作面在全局弹窗 D2）/接收中（recvProgress→SessionCard 复用）/待续收+已完成
   （同一次 getHistory 首页加载客户端过滤 D5）。继续/清理动作等 UC-04 端点面。 */

const PAGE_LIMIT = 50;

export function InboxScreen() {
  const incomingRequest = useSessionStore((s) => s.incomingRequest);
  const recvProgress = useSessionStore((s) => s.recvProgress);
  const sessionId = useSessionStore((s) => s.sessionId);
  const [items, setItems] = useState<HistoryItem[]>([]);
  const [cursor, setCursor] = useState<string | null>(null);
  const [hasMore, setHasMore] = useState(false);
  const [loading, setLoading] = useState(true);
  const [loadingMore, setLoadingMore] = useState(false);
  const [error, setError] = useState<{ code: string; message: string } | null>(null);
  const [moreError, setMoreError] = useState<{ code: string; message: string } | null>(null);
  const [opening, setOpening] = useState(false);
  const [dirErr, setDirErr] = useState<string | null>(null);

  const load = useCallback(async () => {
    if (!isTauri()) {
      setLoading(false);
      return;
    }
    setLoading(true);
    setError(null);
    setMoreError(null);
    try {
      const base = await getServerBase();
      const page = await getHistory(base, null, PAGE_LIMIT);
      setItems(page.items);
      setCursor(page.next_cursor);
      setHasMore(page.next_cursor != null);
    } catch (e) {
      setError(toCmdError(e));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void load();
  }, [load]);

  const loadMore = useCallback(async () => {
    if (!cursor || loadingMore) return;
    setLoadingMore(true);
    setMoreError(null);
    try {
      const base = await getServerBase();
      const page = await getHistory(base, cursor, PAGE_LIMIT);
      setItems((prev) => [...prev, ...page.items]);
      setCursor(page.next_cursor);
      setHasMore(page.next_cursor != null);
    } catch (e) {
      setMoreError(toCmdError(e));
    } finally {
      setLoadingMore(false);
    }
  }, [cursor, loadingMore]);

  const moreButton = hasMore && (
    <div style={{ padding: "10px 0 14px", textAlign: "center" }}>
      <Button size="sm" variant="ghost" disabled={loadingMore} onClick={() => void loadMore()}>
        {loadingMore ? "加载中…" : "加载更多"}
      </Button>
      {moreError && (
        <span style={{ marginLeft: "12px", color: "var(--color-text-secondary)", fontSize: "var(--fs-12)" }}>
          {moreError.code}：{moreError.message}
          <Button size="sm" variant="ghost" style={{ marginLeft: "8px" }} onClick={() => void loadMore()}>
            重试
          </Button>
        </span>
      )}
    </div>
  );

  // D2：客户端 role 过滤（契约无 role 参数，ReceiverHistoryScreen 同判例）——
  // 缺 role 过滤会把本机发送角色的会话混进接收端两表（彩排 F1）
  const pausedItems = items.filter((s) => s.role === "receiver" && s.state === "paused");
  const completedItems = items.filter((s) => s.role === "receiver" && s.state === "completed");

  const onOpenDir = () => {
    if (opening) return;
    setOpening(true);
    setDirErr(null);
    void openRecvDir().catch((e) => {
      setDirErr(toCmdError(e).code);
    }).finally(() => setOpening(false));
  };

  return (
    <section>
      <div className="af-page-title">收件箱</div>
      <div className="af-page-desc">确认请求、进行中接收、待续收与会话记录集中于此。</div>

      {/* ① 待确认（只读引导，动作面在全局弹窗） */}
      <div className="af-card">
        <div className="af-card-h">
          <span className="af-card-t">收到文件投递请求</span>
        </div>
        <div className="af-card-b">
          {incomingRequest ? (
            <div style={{ fontSize: "var(--fs-14)" }}>
              来自 <b>{incomingRequest.sender.name || incomingRequest.sender.device_id}</b>
              ：{incomingRequest.files.length} 个文件 · 共 {formatBytes(incomingRequest.total_bytes)}
              <div style={{ color: "var(--color-text-secondary)", marginTop: "6px", fontSize: "var(--fs-13)" }}>
                请在弹出的确认窗口中操作（接受 / 拒绝）。
              </div>
            </div>
          ) : (
            <div style={{ color: "var(--color-text-secondary)" }}>暂无待确认请求。</div>
          )}
        </div>
      </div>

      {/* ② 接收中（SessionCard 复用，含真进度与取消） */}
      <div className="af-card">
        <div className="af-card-h">
          <span className="af-card-t">接收中</span>
        </div>
        <div className="af-card-b">
          {recvProgress && sessionId ? (
            <SessionCard />
          ) : (
            <div style={{ color: "var(--color-text-secondary)" }}>当前无接收中的会话。</div>
          )}
        </div>
      </div>

      {/* ③④ 待续收 + 已完成（同源 history，客户端过滤 D5） */}
      <div className="af-card">
        <div className="af-card-h">
          <span className="af-card-t">会话记录</span>
          <span className="af-card-d">
            待续收 {pausedItems.length} · 已完成 {completedItems.length}
            {hasMore ? "（还有更多）" : ""}
          </span>
          <div className="af-card-h-right">
            <Button size="sm" variant="ghost" disabled={loading || !isTauri()} onClick={() => void load()}>
              刷新
            </Button>
          </div>
        </div>
        <div className="af-card-b" style={{ padding: "0 20px 10px" }}>
          {error ? (
            <div className="af-annot" role="alert">
              <b>加载失败</b>（{error.code}）：{error.message}
              <Button size="sm" style={{ marginLeft: "12px" }} onClick={() => void load()}>
                重试
              </Button>
            </div>
          ) : loading ? (
            <div style={{ padding: "24px 0", textAlign: "center", color: "var(--color-text-secondary)" }}>
              加载中…
            </div>
          ) : (
            <>
              <div className="af-annot" style={{ marginTop: "10px" }}>
                <b>待续收</b>（对端重发时从缺失分片续传，.part 与位图保留）
              </div>
              {pausedItems.length === 0 ? (
                <div style={{ padding: "12px 0", color: "var(--color-text-secondary)" }}>暂无待续收会话。</div>
              ) : (
                <div className="af-tbl-wrap">
                  <table className="af-tbl">
                    <thead>
                      <tr>
                        <th>会话</th>
                        <th>来源（发送端）</th>
                        <th>状态</th>
                        <th>已收 / 总量</th>
                        <th>发起时间</th>
                      </tr>
                    </thead>
                    <tbody>
                      {pausedItems.map((s) => (
                        <tr key={s.session_id}>
                          <td className="af-mono" style={{ fontSize: "var(--fs-11)" }}>{shortId(s.session_id)}</td>
                          <td className="af-mono" style={{ fontSize: "var(--fs-11)" }}>{shortId(s.peer_device_id)}</td>
                          <td><span className="af-statechip">{s.state}</span></td>
                          <td className="af-num">{formatBytes(s.transferred_bytes)} / {formatBytes(s.total_bytes)}</td>
                          <td className="af-num">{formatTime(s.created_at)}</td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              )}
              <div className="af-annot" style={{ marginTop: "14px" }}>
                <b>已完成</b>
                <Button size="sm" variant="ghost" style={{ marginLeft: "12px" }} disabled={opening || !isTauri()} onClick={onOpenDir}>
                  {opening ? "打开中…" : "打开接收目录"}
                </Button>
                {dirErr && (
                  <span className="af-mono" style={{ marginLeft: "10px", fontSize: "var(--fs-11)", color: "var(--color-state-danger)" }}>
                    {dirErr}
                  </span>
                )}
              </div>
              {completedItems.length === 0 ? (
                <div style={{ padding: "12px 0", color: "var(--color-text-secondary)" }}>暂无已完成会话。</div>
              ) : (
                <div className="af-tbl-wrap">
                  <table className="af-tbl">
                    <thead>
                      <tr>
                        <th>会话</th>
                        <th>来源（发送端）</th>
                        <th>状态</th>
                        <th>已收 / 总量</th>
                        <th>发起时间</th>
                      </tr>
                    </thead>
                    <tbody>
                      {completedItems.map((s) => (
                        <tr key={s.session_id}>
                          <td className="af-mono" style={{ fontSize: "var(--fs-11)" }}>{shortId(s.session_id)}</td>
                          <td className="af-mono" style={{ fontSize: "var(--fs-11)" }}>{shortId(s.peer_device_id)}</td>
                          <td><span className="af-statechip">{s.state}</span></td>
                          <td className="af-num">{formatBytes(s.transferred_bytes)} / {formatBytes(s.total_bytes)}</td>
                          <td className="af-num">{formatTime(s.created_at)}</td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              )}
              {items.length === 0 && !hasMore && (
                <div style={{ padding: "18px 0", textAlign: "center", color: "var(--color-text-secondary)" }}>
                  暂无会话记录——收到投递后这里会出现待续收与已完成会话。
                </div>
              )}
              {moreButton}
            </>
          )}
        </div>
      </div>
    </section>
  );
}
```

## §5 验收矩阵

| # | 断言 | 方法 |
|---|---|---|
| A1 | TS 闸 | `cd client && npm run build`（ViewId/SCREENS/ENDS Record 链 + 类型面） |
| A2 | 图例卡清场机检 | `grep -n "af-legendflow\|状态机（图例）" client/src/screens/TransferScreen.tsx` 零命中 |
| A3 | 收件箱挂载机检 | `grep -c inbox client/src/App.tsx` ≥2（nav+SCREENS）且 `grep -c inbox client/src/state/store.ts` ≥1（ViewId）；注释内不得再写小写 inbox 以免计数歧义 |
| A4 | 真源机检 | InboxScreen 无静态数据常量（grep 无 `const SESSIONS\|WIN-OFFICE-BJ\|MacBook` 命中） |
| A5 | Rust 闸不受扰 | 零 Rust 改动——`git diff main --stat` 无 src-tauri 路径 |

## §6 风险与对策

- **R1 ViewId 恢复连锁**（SCREENS/nav/imports）→ A1 tsc 穷尽性兜底。
- **R2 history 过滤后空态翻页死端**（paused+completed 全零但 hasMore）→ moreButton 常在（D3 F9 判例），items 全零另有引导行。
- **R3 待确认卡与弹窗双呈现** → 预期行为：卡只读引导不抢动作（D2）。
- **R4 SessionCard 在收件箱与发送页双挂载** → SessionCard 无单例态（纯 store 消费），双挂载安全（UR-02 双屏同判例）。

## §7 不做什么（边界）

- 不做待续收「继续」按钮（UC-04）；不做清理/批量动作（无端点）。
- 不做会话详情卡/失败归因（无端点）。
- 不做文件级明细（history 投影无文件名，G4）。
- 不动弹窗/待命页/发送页。
- 不删 af-legendflow CSS 定义（仅删 JSX 消费）。

## §8 执行纪律

- worktree 串行；coder 不 push、不 merge；G4/G6 显式路径 git add：`client/src/screens/TransferScreen.tsx`、`client/src/screens/InboxScreen.tsx`、`client/src/App.tsx`、`client/src/state/store.ts`、本 plan 文件。.campaign/.caliber 不进 git。
- 提交信息 `feat(UC-01): …`；CI 面 = client-smoke。

## §9 回滚

`git revert <sha>`（无 schema/服务端联动）。
