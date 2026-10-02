import Button from "../components/ui/Button";
import { useCallback, useEffect, useState } from "react";
import {
  getHistory,
  getServerBase,
  isTauri,
  toCmdError,
  type HistoryItem,
} from "../lib/api/invoke";
import { formatBytes, formatTime, shortId } from "../lib/format";
import { codeText, phaseText } from "../lib/copy";

/* 接收历史屏：真数据（UR-02）——同源 /history，客户端过滤 role==="receiver"（D4，
   契约无 role 参数）；分片残件卡无真数据源已清场（D5），其能力归 UR-04 之后的规划。 */

function pathTypeLabel(p: string | null): string {
  switch (p) {
    case null:
      return "—";
    case "relay":
      return "中继";
    case "lan":
      return "局域网";
    case "ipv4_punch":
      return "IPv4 打洞";
    case "tcp_punch":
      return "TCP 打洞";
    case "ipv6":
      return "IPv6";
    default:
      return p;
  }
}

const PAGE_LIMIT = 50;

export function ReceiverHistoryScreen() {
  const [items, setItems] = useState<HistoryItem[]>([]);
  const [cursor, setCursor] = useState<string | null>(null);
  const [hasMore, setHasMore] = useState(false);
  const [loading, setLoading] = useState(true);
  const [loadingMore, setLoadingMore] = useState(false);
  const [error, setError] = useState<{ code: string; message: string } | null>(null);
  const [moreError, setMoreError] = useState<{ code: string; message: string } | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    setError(null);
    setMoreError(null);
    try {
      const base = await getServerBase();
      const page = await getHistory(base, null, PAGE_LIMIT);
      setItems(page.items.filter((s) => s.role === "receiver"));
      setCursor(page.next_cursor);
      setHasMore(page.next_cursor != null);
    } catch (e) {
      setError(toCmdError(e));
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    if (isTauri()) void load();
    else setLoading(false);
  }, [load]);

  const loadMore = useCallback(async () => {
    if (!cursor || loadingMore) return;
    setLoadingMore(true);
    setMoreError(null);
    try {
      const base = await getServerBase();
      const page = await getHistory(base, cursor, PAGE_LIMIT);
      setItems((prev) => [...prev, ...page.items.filter((s) => s.role === "receiver")]);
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
        <span
          style={{
            marginLeft: "12px",
            color: "var(--color-text-secondary)",
            fontSize: "var(--fs-12)",
          }}
        >
          {codeText(moreError.code)}：{moreError.message}
          <Button
            size="sm"
            variant="ghost"
            style={{ marginLeft: "8px" }}
            onClick={() => void loadMore()}
          >
            重试
          </Button>
        </span>
      )}
    </div>
  );

  return (
    <section>
      <div className="af-page-title">接收历史</div>
      <div className="af-page-desc">本机作为接收端参与过的会话（服务端最近记录，按时间倒序）。</div>

      <div className="af-card">
        <div className="af-card-h">
          <span className="af-card-t">已接收会话</span>
          <span className="af-card-d">
            共 {items.length} 个会话{hasMore ? "（还有更多）" : ""}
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
        <div className="af-card-b" style={{ padding: "0 20px 10px" }}>
          {error ? (
            <div className="af-annot" role="alert">
              <b>加载失败</b>（{codeText(error.code)}）：{error.message}
              <Button size="sm" style={{ marginLeft: "12px" }} onClick={() => void load()}>
                重试
              </Button>
            </div>
          ) : loading ? (
            <div
              style={{
                padding: "24px 0",
                textAlign: "center",
                color: "var(--color-text-secondary)",
              }}
            >
              加载中…
            </div>
          ) : items.length === 0 ? (
            <div
              style={{
                padding: "32px 0",
                textAlign: "center",
                color: "var(--color-text-secondary)",
              }}
            >
              暂无接收记录——把接收密钥分享给发送端，收到投递后这里会显示会话历史。
              {moreButton}
            </div>
          ) : (
            <>
              <div className="af-tbl-wrap">
                <table className="af-tbl">
                  <thead>
                    <tr>
                      <th>会话</th>
                      <th>来源（发送端）</th>
                      <th>状态</th>
                      <th>路径</th>
                      <th>密钥</th>
                      <th>已收 / 总量</th>
                      <th>发起时间</th>
                    </tr>
                  </thead>
                  <tbody>
                    {items.map((s) => (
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
                        <td>{pathTypeLabel(s.path_type)}</td>
                        <td>{s.key_type === "fixed" ? "固定" : "临时"}</td>
                        <td className="af-num">
                          {formatBytes(s.transferred_bytes)} / {formatBytes(s.total_bytes)}
                        </td>
                        <td className="af-num">{formatTime(s.created_at)}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
              <div className="af-annot">
                文件级明细（文件名/校验/落盘位置）不在当前历史投影内——接收文件的操作入口在「接收」页收件箱。
              </div>
              {moreButton}
            </>
          )}
        </div>
      </div>
    </section>
  );
}
