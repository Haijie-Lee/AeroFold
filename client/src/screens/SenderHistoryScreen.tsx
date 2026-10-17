import Button from "../components/ui/Button";
import { useCallback, useEffect, useState } from "react";
import {
  fetchRelayOffer,
  getHistory,
  getServerBase,
  getSettings,
  isTauri,
  sendSessionList,
  sendSessionPaths,
  sendStart,
  sendStatus,
  toCmdError,
  type HistoryItem,
} from "../lib/api/invoke";
import { formatBytes, formatTime, pathTypeLabel, shortId } from "../lib/format";
import { gateMeteredSend } from "../lib/meteredGate";
import { codeText, phaseText } from "../lib/copy";

/* 传输历史屏：真数据（UR-02）——GET /api/v1/history 经 invoke，401 重签内建；
   空态/分页加载/错误态三面；静态假数据（会话常量/过滤标签/详情卡）已清场（D5/D6）。 */

const PAGE_LIMIT = 50;

export function SenderHistoryScreen() {
  const [items, setItems] = useState<HistoryItem[]>([]);
  const [cursor, setCursor] = useState<string | null>(null);
  const [hasMore, setHasMore] = useState(false);
  const [loading, setLoading] = useState(true);
  const [loadingMore, setLoadingMore] = useState(false);
  const [error, setError] = useState<{ code: string; message: string } | null>(null);
  const [moreError, setMoreError] = useState<{ code: string; message: string } | null>(null);
  // 「继续发送」（RB-02 C3 跨重启入口）：持久化档条目集 = 唯一渲染门（**无档不渲染**
  // ——brief 逐字，sendSessionList 预取驱动）；行内 loading 与错误位（本屏无 toast，行内短行形态）
  const [resumeableIds, setResumeableIds] = useState<Set<string>>(new Set());
  const [resumingId, setResumingId] = useState<string | null>(null);
  const [rowErr, setRowErr] = useState<{ id: string; code: string } | null>(null);

  const load = useCallback(async () => {
    setLoading(true);
    setError(null);
    setMoreError(null);
    try {
      const base = await getServerBase();
      // 持久化清单与 history 并行拉取；清单失败降级空集（按钮整体退化隐藏，禁拖死整屏）
      const [page, sessions] = await Promise.all([
        getHistory(base, null, PAGE_LIMIT),
        sendSessionList().catch(() => [] as [string, number][]),
      ]);
      setItems(page.items);
      setResumeableIds(new Set(sessions.map(([id]) => id)));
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

  /* 「继续发送」（RB-02 C3）：编排复用 SessionCard.onResumeSend 同构链
     （fetchRelayOffer → sendStart 八键，A17 禁写 store.relayOffer），file_paths 改自
     send_session_paths 取——渲染门已证有档，点击重取防过期。idle 闸（引擎在跑禁双跑）
     前置；失败行内只显 code（F10：CmdError.message 可内嵌绝对路径，G4 不落 UI）。 */
  const onResumeSend = (s: HistoryItem) => {
    if (resumingId !== null || !resumeableIds.has(s.session_id)) return;
    setResumingId(s.session_id);
    setRowErr(null);
    void (async () => {
      try {
        const paths = await sendSessionPaths(s.session_id);
        if (paths === null || paths.length === 0) return;
        if ((await sendStatus(s.session_id)) !== "idle") return;
        const base = await getServerBase();
        const offer = await fetchRelayOffer(base, s.session_id);
        // T4 F（C2 表）：strict/prefer_direct 双键同读透传（SessionCard 续传同链形态——
        // SendStartArgs 必填面，历史入口与手动触发档位一致）
        const { strict_direct: strict, prefer_direct } = await getSettings();
        // AN-11 审查 R1 修（FR-9.16）：历史「继续发送」与 SessionCard 续传同闸同语义
        //（四调用点收口第三处）；预估=剩余字节（HistoryItem 档案 total-transferred 差值）
        if (!(await gateMeteredSend(Math.max(0, s.total_bytes - s.transferred_bytes)))) return;
        await sendStart({
          session_id: s.session_id,
          ticket: offer.ticket,
          relay_urls: offer.relay_urls,
          sid: offer.sid,
          // offer 载荷缺 rate_hint 时宽容解析落 0：0 视为未设 → null（引擎默认）
          rate_hint: offer.rate_hint > 0 ? offer.rate_hint : null,
          file_paths: paths,
          strict,
          prefer_direct,
          stun_servers: offer.stun_servers,
        });
      } catch (err) {
        const code = toCmdError(err).code;
        // GC-A7 副本丢失臂（AN-06 T2）：SourceLost=源缺失→标该会话不可续传
        // （出 resumeableIds，续传按钮即隐）+行内提示重选（禁静默吞）；档案条目
        // 保留（源找回重启重载后按钮自愈回归）
        if (code === "SourceLost") {
          setResumeableIds((prev) => {
            const next = new Set(prev);
            next.delete(s.session_id);
            return next;
          });
        }
        setRowErr({ id: s.session_id, code });
      } finally {
        setResumingId(null);
      }
    })();
  };

  return (
    <section>
      <div className="af-page-title">传输历史</div>
      <div className="af-page-desc">
        本机发起或接收过的全部投递会话（服务端最近记录，按时间倒序）。
      </div>

      <div className="af-card">
        <div className="af-card-h">
          <span className="af-card-t">会话记录</span>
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
          ) : items.length === 0 ? (
            <div
              style={{
                padding: "var(--space-32) 0",
                textAlign: "center",
                color: "var(--color-text-secondary)",
              }}
            >
              暂无传输记录——从「发送」页发起第一次投递后，这里会显示会话历史。
              {moreButton}
            </div>
          ) : (
            <>
              <div className="af-tbl-wrap">
                <table className="af-tbl">
                  <thead>
                    <tr>
                      <th>会话</th>
                      <th>本机角色</th>
                      <th>对端</th>
                      <th>状态</th>
                      <th>路径</th>
                      <th>密钥</th>
                      <th>已传 / 总量</th>
                      <th>发起时间</th>
                      <th style={{ width: "88px" }}>操作</th>
                    </tr>
                  </thead>
                  <tbody>
                    {items.map((s) => (
                      <tr key={s.session_id}>
                        <td className="af-mono" style={{ fontSize: "var(--fs-11)" }}>
                          {shortId(s.session_id)}
                        </td>
                        <td>{s.role === "sender" ? "发送" : "接收"}</td>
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
                        {/* 无档不渲染（brief 逐字）：paused ∧ 发送方 ∧ 持久化档在册三条件齐才挂按钮。
                            FI-5 审查裁定：failed 系服务端终态（state.go 无出边），fetchRelayOffer
                            必 409 SESSION_STATE_CONFLICT——门不得纳入 failed，崩溃续传完整修复
                            需收端掉线报 paused 语义（Rust recv_answer 侧，KI-038 追踪） */}
                        <td>
                          {s.state === "paused" &&
                          s.role === "sender" &&
                          resumeableIds.has(s.session_id) ? (
                            <Button
                              size="sm"
                              disabled={resumingId !== null}
                              onClick={() => onResumeSend(s)}
                            >
                              {resumingId === s.session_id ? "发起中…" : "继续发送"}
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
              {rowErr && (
                <div
                  className="af-annot"
                  style={{ marginTop: "8px", color: "var(--color-state-danger)" }}
                  role="status"
                >
                  {shortId(rowErr.id)}：继续发送失败（{codeText(rowErr.code)}）
                  {rowErr.code === "SourceLost" && "——源文件缺失，请到发送页重新选择文件"}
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
