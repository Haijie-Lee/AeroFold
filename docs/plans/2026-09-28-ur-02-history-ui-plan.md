# UR-02 历史双屏接真 plan（ML 级）

> 程序：ui-real-core（.campaign/program/ui-real-core.yaml）Unit UR-02；依赖 UR-01（GET /api/v1/history 已上线 main，契约 §3.8 v1.3）。
> 执行者须知：本 plan 自包含——所有代码块可逐字落盘，不留「显然」步骤。
> 彩排记录：2026-09-28 plan-reviewer FIX-LOOP（2P0+5P1）已全量回写（F1-F12：真实助手名核实替换、断言/mock 对齐、壳核拆分、Cargo.lock 显式化、loadMore 错误面与空态翻页死端修复）。

## §1 目标

SenderHistoryScreen / ReceiverHistoryScreen 从纯静态假数据屏改为真数据屏：经 Tauri invoke → Rust `authed_get_json` 消费 `GET /api/v1/history`（device token 自动 401 重签），呈现空态 / 分页加载 / 错误态三面。同时清掉两屏内全部假数据残留（假过滤标签、假会话详情卡、假 .part 残留卡）——假数据清场是本程序章程，残留即返工。

## §2 现状锚点

| 事实 | 位置 |
|---|---|
| 服务端端点（已上线） | `server/internal/history/` Service.List + `server/internal/httpapi/` 路由 `/api/v1/history` |
| 契约响应 schema | `docs/api/contract-v1.md` §3.8：`{items:[11 字段], next_cursor}`，items 按 created_at 倒序，limit 缺省 50 上限 200 |
| invoke 薄层模式 | `client/src/lib/api/invoke.ts`（类型镜像 Rust serde、`invoke<T>()` 包装、`isTauri()` 短路；多词参数手工 camelCase 映射——本单元三参数全单词无此问题） |
| Rust 统一鉴权层 | `client/src-tauri/src/rest.rs:158` `authed_get_json<T>(path)`（401→重签→重试一次已内建） |
| 命令壳/核切分约定 | `client/src-tauri/src/commands.rs` 文件头 CONVENTIONS：`*_core` 纯逻辑内核可单测，`#[tauri::command]` 壳不入测（判例：keys_list/allowlist_list/pair_prepare_core） |
| 壳内取件三行判例 | `commands.rs:1088` 起 keys_list：`let dir = resolve_identity_dir(&app)?;` / `let client = rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;` / `RestClient::with_identity(client, &server, &dir)` |
| 命令注册 | `client/src-tauri/src/lib.rs` `generate_handler![...]` 列表（漏注册=静默 404 零编译警告） |
| 双屏现状 | `client/src/screens/SenderHistoryScreen.tsx`（229 行全静态 SESSIONS 常量）/ `ReceiverHistoryScreen.tsx`（247 行静态 JSX） |
| 路由挂载 | `client/src/App.tsx:113,118`（无 props 直挂，本单元不改 App.tsx） |
| TS 闸 | `npm run build`（tsc && vite build，client-smoke CI 步骤） |
| Rust 闸 | `cargo fmt --check -p aerofold-ui` + `cargo clippy --all-targets -- -D warnings` + `cargo test`（client-smoke CI 步骤） |
| 测试判例（commands.rs tests mod） | allowlist 测试（commands.rs:2575 起）：`temp_dir(tag)` 建临时身份目录 + `identity::generate()` + `id.token=...; id.save(&dir)` + 打 `*_core` + 从 spawn_server 返回的 log 断言 `rec[0].path`；`test_http::spawn_server(responses: Vec<(u16, String)>) -> (String, Log)`（log 是返回值第二元） |
| 依赖面 | reqwest 0.12（rustls-tls+json）；**无 url 直依赖**（T1 加，Cargo.lock 已含 url 2.5.8 传递依赖，零新增编译物） |

## §3 设计决策（已裁定，不再辩）

- **D1 鉴权走统一层**：新命令 `history_list` 内部用 `RestClient::authed_get_json`，白得 401 重签重试。禁止 TS fetch 直连（cross-origin 必死，U-C-01 T9 判例第四次重申）。
- **D2 类型化反序列化**：Rust 侧 `HistoryItem` 11 字段结构体 + `HistoryPage{items, next_cursor}`；TS 侧 invoke.ts 镜像类型。字段名 snake_case 逐字对应契约（serde 不改名）。
- **D3 cursor 编码在 Rust 单点**：Cargo.toml 加 `url = "2"`，core 内 `url::form_urlencoded` 构造 query，TS 传原始 cursor 不做编码（杜绝双层编码 bug）。编码路径由 core 测试断言（F8）。
- **D4 接收屏 role 过滤在客户端**：契约无 role 查询参数（UR-01 未实现），ReceiverHistoryScreen 拉页后过滤 `role==="receiver"`；load-more 按原始页推进。当前数据量（个位数会话）下无性能问题；服务端 role 参数留 TODO 不做。
- **D5 假数据清场清单（机检面）**：删除 SESSIONS 常量、假过滤标签行（"时间：近 7 天"等）、假会话详情卡、假失败归因 annot、假 .part 残留卡、假批量导出/保留/清理按钮（无后端动作支撑）。文件级列（文件名/校验/位置）在 history 投影中不存在——表格列按真有字段重排，不虚构。
- **D6 非浏览器形态**：`!isTauri()` 时双屏渲染空态卡（浏览器 dev 无身份必 401，静态 demo 数据一并清除）。
- **D7 状态/路径标签**：state 原样英文进 chip（与既有视觉一致）；path_type 映射中文（null→"—"、relay→"中继"、lan→"局域网"、ipv4_punch→"IPv4 打洞"、tcp_punch→"TCP 打洞"、ipv6→"IPv6"、未知值→原样显示）。role 显示 "发送"/"接收"。
- **D8 格式化助手**：新增 `client/src/lib/format.ts` 三函数（formatBytes/formatTime/shortId），双屏共用；不引第三方库。
- **D9 错误形状归一**：invoke reject 不保证 CmdError 形状（漏注册时是字符串）——invoke.ts 增 `toCmdError(e: unknown): {code,message}` 防御性归一，双屏 catch 统一经它（彩排 F12）。

## §4 任务分解

### T1 Rust 命令 history_list（client/src-tauri）

1. `client/src-tauri/Cargo.toml` `[dependencies]` 加一行：
```toml
url = "2"
```
2. `client/src-tauri/src/commands.rs`：在 `#[cfg(test)] pub(crate) mod test_http` 那一行**之前**追加（普通代码区，勿插进任何 mod 内部）：
```rust
/// 契约 §3.8 11 字段逐字镜像（serde 不改名；path_type/accepted_at/ended_at 可空）。
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct HistoryItem {
    pub session_id: String,
    pub role: String,
    pub peer_device_id: String,
    pub key_type: String,
    pub state: String,
    pub path_type: Option<String>,
    pub total_bytes: i64,
    pub transferred_bytes: i64,
    pub created_at: String,
    pub accepted_at: Option<String>,
    pub ended_at: Option<String>,
}

/// 契约 §3.8 信封：next_cursor 无更多页为 null。
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct HistoryPage {
    pub items: Vec<HistoryItem>,
    pub next_cursor: Option<String>,
}

/// 核：GET /api/v1/history（统一层 401 重签内建）；cursor 编码单点在此（D3）。
pub(crate) async fn history_list_core(
    client: reqwest::Client,
    dir: &std::path::Path,
    server: &str,
    cursor: Option<&str>,
    limit: Option<u32>,
) -> Result<HistoryPage, CmdError> {
    let rest = RestClient::with_identity(client, server, dir);
    let mut q = url::form_urlencoded::Serializer::new(String::new());
    if let Some(c) = cursor {
        q.append_pair("cursor", c);
    }
    q.append_pair("limit", &limit.unwrap_or(50).to_string());
    let path = format!("/api/v1/history?{}", q.finish());
    rest.authed_get_json::<HistoryPage>(&path).await
}

/// 壳：Tauri 命令注册面（取件三行与 keys_list 判例逐字同形）。
#[tauri::command]
pub async fn history_list(
    app: tauri::AppHandle,
    server: String,
    cursor: Option<String>,
    limit: Option<u32>,
) -> Result<HistoryPage, CmdError> {
    let dir = resolve_identity_dir(&app)?;
    let client = rest::http_client().map_err(|e| CmdError::internal(e.to_string()))?;
    history_list_core(client, &dir, &server, cursor.as_deref(), limit).await
}
```
   注：`resolve_identity_dir`/`rest::http_client`/`CmdError`/`RestClient` 名以 commands.rs keys_list（:1088 起）实际写法为准——若该处 with_identity 第三参形态与 `&dir` 不同（如需 `dir.clone()`），照抄 keys_list 的传参形态微调这一处即可，其余逐字不动。
3. `client/src-tauri/src/lib.rs` `generate_handler![...]` 列表追加 `commands::history_list,`（漏注册=静默 404）。
4. commands.rs tests 模块（`mod tests` 内，allowlist 测试旁）追加：
```rust
#[tokio::test]
async fn history_list_core_encodes_cursor_and_parses_envelope() {
    let (base, log) = test_http::spawn_server(vec![(
        200,
        r#"{"items":[{"session_id":"sess_it_hist_s1_x","role":"sender","peer_device_id":"dev-b","key_type":"temp","state":"pending","path_type":null,"total_bytes":1000,"transferred_bytes":500,"created_at":"2026-09-28T10:00:00Z","accepted_at":null,"ended_at":null}],"next_cursor":"2026-09-28T10:00:00Z,sess_it_hist_s1_x"}"#.to_string(),
    )])
    .await;
    let dir = temp_dir("hist");
    let mut id = identity::generate();
    id.token = "tok-h".to_string();
    id.save(&dir).unwrap();
    let out = history_list_core(
        http_client_test(),
        &dir,
        &base,
        Some("2026-09-28T10:00:00Z,sess_it_hist_s1_x"),
        Some(50),
    )
    .await
    .unwrap();
    assert_eq!(out.items.len(), 1);
    assert_eq!(out.items[0].session_id, "sess_it_hist_s1_x");
    assert_eq!(out.items[0].path_type, None);
    assert_eq!(
        out.next_cursor.as_deref(),
        Some("2026-09-28T10:00:00Z,sess_it_hist_s1_x")
    );
    let rec = log.lock().unwrap().clone();
    assert!(
        rec[0].path.contains("cursor=2026-09-28T10%3A00%3A00Z%2Csess_it_hist_s1_x"),
        "{}",
        rec[0].path
    );
    assert!(rec[0].path.contains("limit=50"), "{}", rec[0].path);
    std::fs::remove_dir_all(&dir).ok();
}
```
   注：`temp_dir`/`identity`/`http_client_test`/log 断言写法以同文件 allowlist 测试（commands.rs:2575 起）逐字为准——log 取用行（`log.lock().unwrap().clone()` 或等价）照抄该测试现状。

### T2 TS invoke 包装（client/src/lib/api/invoke.ts）

追加（文件尾部之前，与既有风格一致）：
```typescript
/** 契约 §3.8 逐字：HistoryItem 11 字段（Rust HistoryItem 镜像） */
export interface HistoryItem {
  session_id: string;
  role: "sender" | "receiver";
  peer_device_id: string;
  key_type: string;
  state: string;
  path_type: string | null;
  total_bytes: number;
  transferred_bytes: number;
  created_at: string;
  accepted_at: string | null;
  ended_at: string | null;
}

/** 契约 §3.8 信封（next_cursor 无更多页为 null） */
export interface HistoryPage {
  items: HistoryItem[];
  next_cursor: string | null;
}

/** 历史分页查询（cursor 原始值透传，编码单点在 Rust core 内）。 */
export function getHistory(
  server: string,
  cursor?: string | null,
  limit?: number,
): Promise<HistoryPage> {
  return invoke<HistoryPage>("history_list", {
    server,
    cursor: cursor ?? null,
    limit: limit ?? null,
  });
}

/** invoke reject 形状归一（非 CmdError 形状——如漏注册的字符串——兜底 UNKNOWN）。 */
export function toCmdError(e: unknown): { code: string; message: string } {
  if (e && typeof e === "object" && "code" in e && "message" in e) {
    return e as { code: string; message: string };
  }
  return { code: "UNKNOWN", message: String(e) };
}
```

### T3 共享格式化助手（client/src/lib/format.ts，新文件）

```typescript
/** 双历史屏共用展示格式化（UR-02 D8；不引第三方库）。 */

/** 字节数：1024 进制，B/KB/MB/GB/TB，≥1 单位保留 1 位小数并去尾 0。 */
export function formatBytes(n: number): string {
  if (!Number.isFinite(n) || n < 0) return "—";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let v = n;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  const s = i === 0 ? String(v) : v.toFixed(1).replace(/\.0$/, "");
  return `${s} ${units[i]}`;
}

/** RFC3339 → 本地 "MM-DD HH:mm"；解析失败返回原串。 */
export function formatTime(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  const p = (x: number) => String(x).padStart(2, "0");
  return `${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}`;
}

/** 设备/会话 ID 短形：前 8 字符 + "…"；≤8 字符原样。 */
export function shortId(id: string): string {
  return id.length <= 8 ? id : `${id.slice(0, 8)}…`;
}
```

### T4 双屏真化（两文件全文重写）

共通结构（两屏同构，仅角色差异）：`load()` 拉首页 → `loadMore()` 追加页；**loadMore 失败不覆盖表格**——写独立 `moreError` state，渲染在加载更多按钮旁，重试调 `loadMore`（彩排 F10）；空态分支若 `hasMore` 为真同样渲染加载更多按钮（过滤后首页可能为零行但有下一页，彩排 F9）；catch 一律经 `toCmdError`（D9）。

**SenderHistoryScreen.tsx 全文**：

```tsx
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

/* 传输历史屏：真数据（UR-02）——GET /api/v1/history 经 invoke，401 重签内建；
   空态/分页加载/错误态三面；静态假数据（会话常量/过滤标签/详情卡）已清场（D5/D6）。 */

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

export function SenderHistoryScreen() {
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

  return (
    <section>
      <div className="af-page-title">传输历史</div>
      <div className="af-page-desc">本机发起或接收过的全部投递会话（服务端最近记录，按时间倒序）。</div>

      <div className="af-card">
        <div className="af-card-h">
          <span className="af-card-t">会话记录</span>
          <span className="af-card-d">
            共 {items.length} 个会话{hasMore ? "（还有更多）" : ""}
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
          ) : items.length === 0 ? (
            <div style={{ padding: "32px 0", textAlign: "center", color: "var(--color-text-secondary)" }}>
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
                          <span className="af-statechip">{s.state}</span>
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
              {moreButton}
            </>
          )}
        </div>
      </div>
    </section>
  );
}
```

**ReceiverHistoryScreen.tsx 全文**：

```tsx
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
        <span style={{ marginLeft: "12px", color: "var(--color-text-secondary)", fontSize: "var(--fs-12)" }}>
          {moreError.code}：{moreError.message}
          <Button size="sm" variant="ghost" style={{ marginLeft: "8px" }} onClick={() => void loadMore()}>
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
          ) : items.length === 0 ? (
            <div style={{ padding: "32px 0", textAlign: "center", color: "var(--color-text-secondary)" }}>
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
                          <span className="af-statechip">{s.state}</span>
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
```

## §5 验收矩阵（coder 自验 + 编排者复验）

| # | 断言 | 方法 |
|---|---|---|
| A1 | Rust 三闸绿 | `cd client/src-tauri && cargo fmt --check -p aerofold-ui && cargo clippy --all-targets -- -D warnings && cargo test`（本机 CARGO_TARGET_DIR=.gotmp/rust-target、五代理剥离环境） |
| A2 | TS 闸绿 | `cd client && npm run build`（tsc 零错） |
| A3 | 假数据清场机检 | `grep -rnE "SESSIONS|发布会成片|MacBook-Pro-M4|WIN-OFFICE-BJ|Lab-WS-01|WIN-ARCHIVE-SZ|\.part 残留" client/src/screens/SenderHistoryScreen.tsx client/src/screens/ReceiverHistoryScreen.tsx` 零命中 |
| A4 | 命令已注册 | `grep -n "history_list" client/src-tauri/src/lib.rs` 命中 generate_handler 列表 |
| A5 | 新测试绿 | `cargo test --lib history_list_core` 1 passed |

## §6 风险与对策

- **R1 generate_handler 漏注册**（静默 404 零警告）→ A4 机检 + D9 兜底（reject 归一 UNKNOWN 不白屏）。
- **R2 serde 字段名漂移**（TS 类型与 Rust/契约不一致）→ D2 逐字镜像 + tsc 闸；三可空字段 TS 侧必须 `| null`。
- **R3 cursor 双层编码**（TS + Rust 双编）→ D3 单点编码：TS 传原始值，Rust core 唯一编码点，A5 断言编码形状。
- **R4 壳/核签名臆测**（resolve_identity_dir/with_identity 形态）→ 锚点表已核（keys_list :1088 判例），T1 注明只允许照抄该处传参形态微调一处。
- **R5 接收屏过滤后首页零行但 hasMore**（receiver 行全在后部页）→ 空态分支渲染加载更多按钮（F9），UI 无死端；服务端 role 参数留 TODO。

## §7 不做什么（边界）

- 不做服务端 role/type/state 过滤参数（契约未定）→ `docs/TODO.md` 追加一行：`| - | /history role 服务端过滤参数（UR-02 D4 客户端过滤的后续）| P3 |`。
- 不做会话详情卡/失败归因/重发按钮（后端无对应能力端点；详情面归后续程序）。
- 不做分片残件清理动作（无端点；UR-04 只做收件箱呈现）。
- 不动 rest.ts / ws.ts / 其余屏（UR-03 域）；不改 App.tsx（无 props 变化）。
- 不做行选中态（假数据版的 selected 高亮无动作承接，删）。

## §8 执行纪律

- worktree 串行（.caliber 派工）；coder 不 push、不 merge；G4/G6 显式路径 git add，完整清单：
  `client/src-tauri/Cargo.toml`、`client/src-tauri/Cargo.lock`、`client/src-tauri/src/commands.rs`、`client/src-tauri/src/lib.rs`、`client/src/lib/api/invoke.ts`、`client/src/lib/format.ts`、`client/src/screens/SenderHistoryScreen.tsx`、`client/src/screens/ReceiverHistoryScreen.tsx`、`docs/TODO.md`、本 plan 文件。.campaign/.caliber 不进 git。
- G3：日志/输出禁 token/sid 全量（sid 用短形，前端 shortId 已然；测试 token 用假值 tok-h）。
- Cargo.toml 有改动 → Cargo.lock 必须同 commit 提交（已列入上方显式清单）。
- 提交信息格式 `feat(UR-02): …`；CI 面 = client-smoke（路径过滤 client/**）。

## §9 回滚

单 commit 落 main 后如需回滚：`git revert <sha>`（无 schema/迁移变更，纯客户端消费面，无服务端联动）。
