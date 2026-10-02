import Button from "../components/ui/Button";
import SessionCard from "../components/session/SessionCard";
import { useCallback, useEffect, useState } from "react";
import {
  getHistory,
  getServerBase,
  isTauri,
  openRecvDir,
  pendingRecvList,
  toCmdError,
  type HistoryItem,
  type PendingRecvFile,
  type PendingRecvSession,
} from "../lib/api/invoke";
import { resumeOneRecv } from "../lib/autoResume";
import { useSessionStore } from "../state/store";
import { formatBytes, formatTime, maskSids, shortId } from "../lib/format";
import { codeText, phaseText } from "../lib/copy";

/* 收件箱（client-021 UC-01 真化重建；UC-04 A 档 T3/U1+C4 待续收升动作面）：
   待确认（incomingRequest，动作面在全局弹窗 D2）/接收中（recvProgress→SessionCard
   复用）/待续收（paused 行 ∪ 磁盘残留行，有磁盘数据行挂「继续」按钮）/已完成（只读）。 */

const PAGE_LIMIT = 50;

/* 待续收合并行（T3）：历史 paused 行 ∪ pendingRecvList 磁盘残留行，按 session_id
   去重合并；历史行缺位图信息时以 pendingRecvList 补 contiguous/size（plan §4-T3）。 */
interface ResumeRow {
  session_id: string;
  peer_device_id: string;
  state: string;
  transferred: number;
  total: number;
  created_at: string | null;
  /** pendingRecvList 有磁盘数据（唯一「继续」按钮渲染条件——纯服务端 paused 无磁盘
      残留的行只读，无续传物理基础）。 */
  resumable: boolean;
  files: PendingRecvFile[];
}

export function InboxScreen() {
  const incomingRequest = useSessionStore((s) => s.incomingRequest);
  const recvProgress = useSessionStore((s) => s.recvProgress);
  const sessionId = useSessionStore((s) => s.sessionId);
  const [items, setItems] = useState<HistoryItem[]>([]);
  const [pendingSessions, setPendingSessions] = useState<PendingRecvSession[]>([]);
  const [cursor, setCursor] = useState<string | null>(null);
  const [hasMore, setHasMore] = useState(false);
  const [loading, setLoading] = useState(true);
  const [loadingMore, setLoadingMore] = useState(false);
  const [error, setError] = useState<{ code: string; message: string } | null>(null);
  const [moreError, setMoreError] = useState<{ code: string; message: string } | null>(null);
  const [opening, setOpening] = useState(false);
  const [dirErr, setDirErr] = useState<string | null>(null);
  // 「继续」（UC-04 T3）：单行 loading + 行内提示/错误位（本屏无 toast 设施，沿
  // 行内短行形态；原文过 maskSids 截断 sid——G3）
  const [resumingId, setResumingId] = useState<string | null>(null);
  const [rowTip, setRowTip] = useState<{ id: string; text: string } | null>(null);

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
      // 磁盘枚举与 history 并行拉取；pending 面失败降级空表（history 仍可渲染，
      // 仅「继续」按钮退化只读——枚举面禁拖死整屏，T1 同判）
      const [page, pending] = await Promise.all([
        getHistory(base, null, PAGE_LIMIT),
        pendingRecvList().catch(() => [] as PendingRecvSession[]),
      ]);
      setItems(page.items);
      setPendingSessions(pending);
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
    <div style={{ padding: "var(--space-10) 0 var(--space-14)", textAlign: "center" }}>
      <Button size="sm" variant="ghost" disabled={loadingMore} onClick={() => void loadMore()}>
        {loadingMore ? "加载中…" : "加载更多"}
      </Button>
      {moreError && (
        <span
          style={{
            marginLeft: "var(--space-12)",
            color: "var(--color-text-secondary)",
            fontSize: "var(--fs-12)",
          }}
        >
          {codeText(moreError.code)}：{moreError.message}
          <Button
            size="sm"
            variant="ghost"
            style={{ marginLeft: "var(--space-8)" }}
            onClick={() => void loadMore()}
          >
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

  // 待续收合并行（T3）：历史 paused 行 ∪ 磁盘残留行，按 session_id 去重——历史行
  // 缺位图信息时以 pendingRecvList 补 contiguous/size；两源都不在的纯 paused 历史行
  // 只读（无磁盘残留 = 无续传物理基础）。
  const pendingBySession = new Map(pendingSessions.map((p) => [p.sessionId, p]));
  const sumOf = (files: PendingRecvFile[], pick: (f: PendingRecvFile) => number): number =>
    files.reduce((acc, f) => acc + pick(f), 0);
  const resumeRows: ResumeRow[] = pausedItems.map((h) => {
    const p = pendingBySession.get(h.session_id) ?? null;
    return {
      session_id: h.session_id,
      peer_device_id: h.peer_device_id,
      state: h.state,
      transferred: p ? sumOf(p.files, (f) => f.contiguousOffset) : h.transferred_bytes,
      total: p ? sumOf(p.files, (f) => f.size) : h.total_bytes,
      created_at: h.created_at,
      resumable: p !== null,
      files: p?.files ?? [],
    };
  });
  for (const p of pendingBySession.values()) {
    if (pausedItems.some((h) => h.session_id === p.sessionId)) continue; // 已并入历史行
    resumeRows.push({
      session_id: p.sessionId,
      peer_device_id: "—",
      state: "paused", // pendingRecvList 服务端门已滤 paused，残页外的行同态
      transferred: sumOf(p.files, (f) => f.contiguousOffset),
      total: sumOf(p.files, (f) => f.size),
      created_at: null,
      resumable: true,
      files: p.files,
    });
  }

  /* 「继续」（UC-04 T3/U1+C4）接收端主动续跑编排（RB-02 F6 起核心抽取为
     autoResume.resumeOneRecv——resumeState→fetchRelayOffer→answerStart 链单源，
     自动腿与手动档共用）：组件态保留 resumingId/setRowTip 判重与提示（F6：store
     判重不进核心）；成功后行内提示「已挂起等待发送端」；失败行内错误原文
     （resumeOneRecv reject 带原 CmdError，此处 catch 落面——原文过 maskSids 截断，G3）。 */
  const onResume = (row: ResumeRow) => {
    if (resumingId !== null || !row.resumable) return;
    // 判重（plan §3 防御 2）：本端已在传输同一会话 → 拒绝并提示（Rust 再入卫为最后防线）
    const st = useSessionStore.getState();
    if (st.state === "transferring" && st.sessionId === row.session_id) {
      setRowTip({ id: row.session_id, text: "该会话正在接收中，无需续传" });
      return;
    }
    setResumingId(row.session_id);
    setRowTip(null);
    void (async () => {
      try {
        await resumeOneRecv({ sessionId: row.session_id, files: row.files });
        setRowTip({ id: row.session_id, text: "已挂起等待发送端" });
      } catch (err) {
        const e = toCmdError(err);
        setRowTip({ id: row.session_id, text: `${codeText(e.code)}：${maskSids(e.message)}` });
      } finally {
        setResumingId(null);
      }
    })();
  };

  const onOpenDir = () => {
    if (opening) return;
    setOpening(true);
    setDirErr(null);
    void openRecvDir()
      .catch((e) => {
        setDirErr(codeText(toCmdError(e).code));
      })
      .finally(() => setOpening(false));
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
              来自 <b>{incomingRequest.sender.name || incomingRequest.sender.device_id}</b>：
              {incomingRequest.files.length} 个文件 · 共 {formatBytes(incomingRequest.total_bytes)}
              <div
                style={{
                  color: "var(--color-text-secondary)",
                  marginTop: "var(--space-6)",
                  fontSize: "var(--fs-13)",
                }}
              >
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
            <Button
              size="sm"
              variant="ghost"
              disabled={loading || !isTauri()}
              onClick={() => void load()}
            >
              刷新
            </Button>
          </div>
        </div>
        <div className="af-card-b" style={{ padding: "0 var(--space-20) var(--space-10)" }}>
          {error ? (
            <div className="af-annot" role="alert">
              <b>加载失败</b>（{codeText(error.code)}）：{error.message}
              <Button
                size="sm"
                style={{ marginLeft: "var(--space-12)" }}
                onClick={() => void load()}
              >
                重试
              </Button>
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
          ) : (
            <>
              <div className="af-annot" style={{ marginTop: "var(--space-10)" }}>
                <b>待续收</b>（对端重发时从缺失分片续传，.part 与位图保留）
              </div>
              {resumeRows.length === 0 ? (
                <div style={{ padding: "12px 0", color: "var(--color-text-secondary)" }}>
                  暂无待续收会话。
                </div>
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
                        <th>操作</th>
                      </tr>
                    </thead>
                    <tbody>
                      {resumeRows.map((row) => (
                        <tr key={row.session_id}>
                          <td className="af-mono" style={{ fontSize: "var(--fs-11)" }}>
                            {shortId(row.session_id)}
                          </td>
                          <td className="af-mono" style={{ fontSize: "var(--fs-11)" }}>
                            {shortId(row.peer_device_id)}
                          </td>
                          <td>
                            <span className="af-statechip">{phaseText(row.state)}</span>
                          </td>
                          <td className="af-num">
                            {formatBytes(row.transferred)} / {formatBytes(row.total)}
                          </td>
                          <td className="af-num">
                            {row.created_at ? formatTime(row.created_at) : "—"}
                          </td>
                          <td>
                            {/* 仅磁盘有残片的行挂「继续」（T3：纯服务端 paused 只读） */}
                            {row.resumable ? (
                              <Button
                                size="sm"
                                disabled={resumingId !== null}
                                onClick={() => onResume(row)}
                              >
                                {resumingId === row.session_id ? "续传发起中…" : "继续"}
                              </Button>
                            ) : (
                              <span
                                style={{
                                  color: "var(--color-text-secondary)",
                                  fontSize: "var(--fs-11)",
                                }}
                              >
                                —
                              </span>
                            )}
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              )}
              {rowTip && (
                <div
                  className="af-annot"
                  style={{
                    marginTop: "var(--space-8)",
                    color:
                      rowTip.text === "已挂起等待发送端"
                        ? "var(--color-state-success)"
                        : "var(--color-state-danger)",
                  }}
                  role="status"
                >
                  {shortId(rowTip.id)}：{rowTip.text}
                </div>
              )}
              <div className="af-annot" style={{ marginTop: "var(--space-14)" }}>
                <b>已完成</b>
                <Button
                  size="sm"
                  variant="ghost"
                  style={{ marginLeft: "var(--space-12)" }}
                  disabled={opening || !isTauri()}
                  onClick={onOpenDir}
                >
                  {opening ? "打开中…" : "打开接收目录"}
                </Button>
                {dirErr && (
                  <span
                    className="af-mono"
                    style={{
                      marginLeft: "var(--space-10)",
                      fontSize: "var(--fs-11)",
                      color: "var(--color-state-danger)",
                    }}
                  >
                    {dirErr}
                  </span>
                )}
              </div>
              {completedItems.length === 0 ? (
                <div style={{ padding: "12px 0", color: "var(--color-text-secondary)" }}>
                  暂无已完成会话。
                </div>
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
                          <td className="af-mono" style={{ fontSize: "var(--fs-11)" }}>
                            {shortId(s.session_id)}
                          </td>
                          <td className="af-mono" style={{ fontSize: "var(--fs-11)" }}>
                            {shortId(s.peer_device_id)}
                          </td>
                          <td>
                            <span className="af-statechip">{phaseText(s.state)}</span>
                          </td>
                          <td className="af-num">
                            {formatBytes(s.transferred_bytes)} / {formatBytes(s.total_bytes)}
                          </td>
                          <td className="af-num">{formatTime(s.created_at)}</td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              )}
              {items.length === 0 && !hasMore && (
                <div
                  style={{
                    padding: "var(--space-18) 0",
                    textAlign: "center",
                    color: "var(--color-text-secondary)",
                  }}
                >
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
