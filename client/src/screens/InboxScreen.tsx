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
