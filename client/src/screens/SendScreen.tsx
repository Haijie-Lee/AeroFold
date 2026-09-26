import { useEffect, useRef, useState } from "react";
import StatusDot from "../components/ui/StatusDot";
import Button from "../components/ui/Button";
import SessionCard from "../components/session/SessionCard";
import AwaitingConsentDialog from "../components/session/AwaitingConsentDialog";
import { useSenderStore, useSessionStore } from "../state/store";
import { ensureDevice, getPresence, pair, pairPrepare } from "../lib/api/rest";
import { connectWS } from "../lib/api/ws";
import { isTauri } from "../lib/api/invoke";
import { getCurrentWebview } from "@tauri-apps/api/webview";

/* 发送屏：hifi.html #sub-send 骨架保真 + U-UI-03 真数据接线
   （拖拽负路径/在线门控/发起配对；链路体检按钮保持置灰 = 挂起②） */

const MAX_FILES = 9;
const MSG_TOO_MANY = "单次最多 9 个文件";
const MSG_DIR = "暂不支持文件夹，请按文件选择";

/* webkitGetAsEntry 非标准 API：plan Global 3 双转型，不引裸 any */
type FsEntry = { isDirectory: boolean; file: (cb: (f: File) => void) => void };
function entryOf(item: DataTransferItem): FsEntry | null {
  return (item as unknown as { webkitGetAsEntry: () => FsEntry | null }).webkitGetAsEntry();
}

function fmtSize(bytes: number): string {
  if (bytes >= 1024 ** 3) return `${(bytes / 1024 ** 3).toFixed(1)} GB`;
  if (bytes >= 1024 ** 2) return `${(bytes / 1024 ** 2).toFixed(1)} MB`;
  if (bytes >= 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${bytes} B`;
}

function typeTag(name: string): string {
  const ext = name.split(".").pop()?.toLowerCase() ?? "";
  if (["mov", "mp4", "mkv", "avi"].includes(ext)) return "视频";
  if (["zip", "rar", "7z", "tar", "gz"].includes(ext)) return "压缩包";
  if (["pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx"].includes(ext)) return "文档";
  if (["png", "jpg", "jpeg", "gif", "svg", "webp"].includes(ext)) return "图片";
  return "文件";
}

export function SendScreen() {
  const files = useSenderStore((s) => s.files);
  const keyInput = useSenderStore((s) => s.keyInput);
  const needConfirm = useSenderStore((s) => s.needConfirm);
  const addFiles = useSenderStore((s) => s.addFiles);
  const removeFile = useSenderStore((s) => s.removeFile);
  const clearFiles = useSenderStore((s) => s.clearFiles);
  const setKeyInput = useSenderStore((s) => s.setKeyInput);
  const setNeedConfirm = useSenderStore((s) => s.setNeedConfirm);

  const receiverOnline = useSessionStore((s) => s.receiverOnline);

  const [dragOver, setDragOver] = useState(false);
  const [rejectMsg, setRejectMsg] = useState<string | null>(null);
  const [sending, setSending] = useState(false);
  const [remind, setRemind] = useState(false); // 上线提醒 checkbox 纯组件态（挂起①，无通知实现）
  const fileInputRef = useRef<HTMLInputElement>(null);

  /* 在线态双通道（FR-4.6b）：WS device.presence 推送 + 5s REST presence 轮询兜底。
     连接预置双态（T3 §9-2 裁定①伴生）：Tauri 形态身份在 Rust 侧（connectWS 内
     tauriAuthFrame 自理），跳过 TS ensureDevice——其相对 fetch 在壳内 origin 必失败，
     会把 connectWS 短路掉（WS 腿死锁面）；浏览器形态保留原序。 */
  useEffect(() => {
    let alive = true;
    void (async () => {
      if (!isTauri()) await ensureDevice();
      void connectWS();
    })();
    const tick = () => {
      void getPresence()
        .then((p) => {
          if (alive) useSessionStore.getState().set({ receiverOnline: p.online });
        })
        .catch(() => {
          /* mock 不可达时保持现态，避免轮询噪声覆盖 WS 真值 */
        });
    };
    void tick();
    const h = window.setInterval(tick, 5000);
    return () => {
      alive = false;
      window.clearInterval(h);
    };
  }, []);

  const commitFiles = (list: File[]) => {
    if (list.length === 0) return;
    addFiles(list.map((f) => ({ rel_path: f.name, size: f.size })));
    setRejectMsg(null);
  };

  /* 文件路径采集（C-4/F6，T3）：Tauri 形态拖拽被 webview 拦截（HTML5 drop 不触发），
     走 getCurrentWebview().onDragDropEvent 收集绝对路径；浏览器形态保留下方 HTML5
     onDrop（demo 线）。条数闸同款整批拒绝；目录不可辨（载荷无 isDirectory 面），
     目录混入延后由 Rust build_manifest 显错（send-event error 终态呈现）。 */
  useEffect(() => {
    if (!isTauri()) return;
    let alive = true;
    let unlisten: (() => void) | null = null;
    void getCurrentWebview()
      .onDragDropEvent((ev) => {
        // 2.11.1 载荷联合：enter/over=悬停、drop=落放（含 paths）、leave=拖离（无 cancelled 变体）
        if (ev.payload.type === "enter" || ev.payload.type === "over") {
          setDragOver(true);
        } else if (ev.payload.type === "leave") {
          setDragOver(false);
        } else if (ev.payload.type === "drop") {
          setDragOver(false);
          const paths = ev.payload.paths;
          if (paths.length === 0) return;
          if (paths.length > MAX_FILES) {
            setRejectMsg(MSG_TOO_MANY); // 整批拒绝：一项都不入清单（与 HTML5 闸同语义）
            return;
          }
          addFiles(
            paths.map((p) => ({
              // 文件名派生自路径尾段（载荷无独立 name 面；分隔符双兼容 Win/Unix 形）
              rel_path: p.split(/[\\/]/).pop() ?? p,
              size: 0, // 占位：真实字节由 Rust build_manifest 实测（store.ts 注记）
              abs_path: p,
            })),
          );
          setRejectMsg(null);
        }
      })
      .then((u) => {
        if (alive) unlisten = u;
        else u(); // 卸载竞态：resolve 晚于 cleanup 时即刻自弃，防监听泄漏
      });
    return () => {
      alive = false;
      unlisten?.();
    };
  }, [addFiles]);

  const onDrop = (e: React.DragEvent) => {
    e.preventDefault();
    setDragOver(false);
    const items = Array.from(e.dataTransfer.items);
    if (items.length === 0) return;
    const entries = items.map(entryOf);
    // 目录拒绝优先于条数拒绝（plan：两者同现时目录优先）
    if (entries.some((en) => en?.isDirectory)) {
      setRejectMsg(MSG_DIR);
      return;
    }
    if (items.length > MAX_FILES) {
      setRejectMsg(MSG_TOO_MANY); // 整批拒绝：一项都不入清单
      return;
    }
    const collected: Array<File | null> = new Array(items.length).fill(null);
    let pending = items.length;
    const settle = () => {
      if (pending > 0) return;
      commitFiles(collected.filter((f): f is File => f !== null));
    };
    items.forEach((it, i) => {
      const en = entries[i];
      if (en && !en.isDirectory) {
        en.file((f) => {
          collected[i] = f;
          pending -= 1;
          settle();
        });
      } else {
        collected[i] = it.getAsFile();
        pending -= 1;
        settle();
      }
    });
  };

  const onPick = (e: React.ChangeEvent<HTMLInputElement>) => {
    const list = Array.from(e.target.files ?? []);
    if (list.length > MAX_FILES) setRejectMsg(MSG_TOO_MANY);
    else commitFiles(list);
    e.target.value = "";
  };

  const onSend = () => {
    if (!receiverOnline || sending || files.length === 0 || !keyInput.trim()) return;
    setSending(true);
    void (async () => {
      try {
        // 同次点击内 prepare 后立即 pair（mock 语义允许）；needConfirm 仅改显示，不阻塞 pair
        const prep = await pairPrepare(keyInput.trim());
        setNeedConfirm(prep.need_confirm);
        const resp = await pair(
          keyInput.trim(),
          files.map(({ rel_path, size }) => ({ rel_path, size })),
        );
        useSessionStore.getState().set({ sessionId: resp.session_id, state: "pending" });
        setRejectMsg(null);
      } catch (err) {
        setRejectMsg(`发起失败：${err instanceof Error ? err.message : String(err)}`);
      } finally {
        setSending(false);
      }
    })();
  };

  const totalSize = files.reduce((sum, f) => sum + f.size, 0);
  const canSend = receiverOnline && files.length > 0 && keyInput.trim().length > 0 && !sending;

  return (
    <section>
      <div className="af-page-title">发送文件</div>
      <div className="af-page-desc">
        拖入文件 → 输入接收端密钥 → 对端在线才能发送。单次最多 9 个文件。
      </div>

      <div className="af-g13">
        <div>
          <div className="af-card">
            <div className="af-card-h">
              <span className="af-card-t">文件清单</span>
              <span className="af-tag">{files.length} / 9 个</span>
              <div className="af-card-h-right">
                <Button
                  variant="ghost"
                  size="sm"
                  onClick={clearFiles}
                  disabled={files.length === 0}
                >
                  全部清空
                </Button>
              </div>
            </div>
            <div className="af-card-b">
              <div
                data-demo="dropzone"
                className="af-dropzone"
                role="button"
                tabIndex={0}
                aria-label="拖拽或点击选择文件"
                style={dragOver ? { borderColor: "var(--color-action-primary)" } : undefined}
                onDragOver={(e) => {
                  e.preventDefault();
                  setDragOver(true);
                }}
                onDragLeave={() => setDragOver(false)}
                onDrop={onDrop}
                onClick={() => fileInputRef.current?.click()}
                onKeyDown={(e) => {
                  if (e.key === "Enter" || e.key === " ") fileInputRef.current?.click();
                }}
              >
                <div className="af-dz-icon"></div>
                <div className="af-dropzone-big">将文件拖拽到此处，或点击选择</div>
                <div className="af-dropzone-small">
                  支持多选 · 单次最多 9 个文件 · 单文件最大 100 GB
                </div>
              </div>
              <input
                ref={fileInputRef}
                type="file"
                multiple
                style={{ display: "none" }}
                onChange={onPick}
              />
              {rejectMsg && (
                <div
                  data-demo="reject-reason"
                  role="alert"
                  style={{
                    marginTop: "12px",
                    padding: "10px 16px",
                    borderRadius: "4px",
                    border: "1px solid var(--color-state-danger)",
                    color: "var(--color-state-danger)",
                    fontSize: "var(--fs-13)",
                  }}
                >
                  {rejectMsg}
                </div>
              )}
              {files.length > 0 && (
                <div className="af-tbl-wrap">
                  <table className="af-tbl" style={{ marginTop: "18px" }}>
                    <thead>
                      <tr>
                        <th style={{ width: "36px" }}></th>
                        <th>文件名</th>
                        <th>大小</th>
                        <th>类型</th>
                        <th style={{ width: "40px" }}></th>
                      </tr>
                    </thead>
                    <tbody>
                      {files.map((f) => (
                        <tr key={f.id}>
                          <td>
                            <div
                              className="af-hatch"
                              style={{ width: "20px", height: "24px", borderRadius: "2px" }}
                            ></div>
                          </td>
                          <td>
                            <b>{f.rel_path}</b>
                          </td>
                          <td className="af-num">{fmtSize(f.size)}</td>
                          <td>
                            <span className="af-tag">{typeTag(f.rel_path)}</span>
                          </td>
                          <td>
                            <Button
                              variant="ghost"
                              size="sm"
                              aria-label={`移除 ${f.rel_path}`}
                              onClick={() => removeFile(f.id)}
                            >
                              ×
                            </Button>
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              )}
              <div
                style={{
                  display: "flex",
                  justifyContent: "space-between",
                  marginTop: "14px",
                  fontSize: "var(--fs-13)",
                  color: "var(--color-text-secondary)",
                }}
              >
                <span>
                  共{" "}
                  <b style={{ color: "var(--color-text-primary)" }}>
                    {files.length} 个文件 · {fmtSize(totalSize)}
                  </b>
                </span>
                <span>重名策略：自动重命名</span>
              </div>
            </div>
          </div>

          <SessionCard />
          <AwaitingConsentDialog />

          <div className="af-card">
            <div className="af-card-h">
              <span className="af-card-t">目标接收端</span>
              <span className="af-card-d">密钥校验通过后展示对端信息与在线状态</span>
            </div>
            <div className="af-card-b">
              <div style={{ display: "flex", gap: "10px", marginBottom: "18px" }}>
                <input
                  data-demo="key"
                  className="af-input"
                  style={{ flex: 1 }}
                  placeholder="粘贴密钥 / 分享链接 aerofold://pair?c=…"
                  value={keyInput}
                  onChange={(e) => setKeyInput(e.target.value)}
                />
                <Button
                  variant="default"
                  onClick={() => {
                    void navigator.clipboard
                      .readText()
                      .then((t) => setKeyInput(t.trim()))
                      .catch(() => {
                        /* 剪贴板权限拒绝时静默，不打断演示 */
                      });
                  }}
                >
                  粘贴
                </Button>
              </div>
              <div
                style={{
                  border: "1px solid var(--color-border)",
                  borderRadius: "4px",
                  padding: "16px 20px",
                  display: "flex",
                  alignItems: "center",
                  gap: "16px",
                  background: "var(--color-bg-surface)",
                }}
              >
                <div
                  className="af-hatch"
                  style={{ width: "38px", height: "38px", borderRadius: "50%" }}
                ></div>
                <div style={{ flex: 1 }}>
                  <div style={{ color: "var(--color-text-primary)", fontWeight: 700 }}>
                    MockReceiver <span className="af-tag">windows</span>
                    {needConfirm && <span className="af-tag">临时密钥 · 等待对方确认</span>}
                  </div>
                  <div
                    className="af-mono"
                    style={{
                      fontSize: "var(--fs-11)",
                      color: "var(--color-text-secondary)",
                      marginTop: "4px",
                    }}
                  >
                    dev-receiver-01 · 发送前置检查决定可发性
                  </div>
                </div>
                <span className={`af-badge ${receiverOnline ? "af-badge-solid" : ""}`}>
                  <StatusDot state={receiverOnline ? "online" : "offline"} />
                  {receiverOnline ? "在线" : "离线"}
                </span>
              </div>
              {!receiverOnline && (
                <div
                  style={{
                    border: "1px dashed var(--color-text-secondary)",
                    borderRadius: "4px",
                    padding: "14px 20px",
                    marginTop: "14px",
                  }}
                >
                  <div
                    style={{
                      fontSize: "var(--fs-12)",
                      fontWeight: 700,
                      color: "var(--color-text-secondary)",
                      marginBottom: "10px",
                    }}
                  >
                    备选状态 · 接收端离线时
                  </div>
                  <div
                    style={{ display: "flex", alignItems: "center", gap: "16px", flexWrap: "wrap" }}
                  >
                    <span className="af-badge" id="send-offline-reason">
                      <StatusDot state="offline" />
                      离线：接收端不在线，发送已锁定；对端上线后自动解锁
                    </span>
                    <label
                      style={{
                        fontSize: "var(--fs-13)",
                        color: "var(--color-text-primary)",
                        display: "flex",
                        gap: "8px",
                        alignItems: "center",
                      }}
                    >
                      <input
                        type="checkbox"
                        checked={remind}
                        onChange={(e) => setRemind(e.target.checked)}
                      />
                      上线后自动提醒我
                    </label>
                  </div>
                </div>
              )}
            </div>
          </div>

          <div style={{ display: "flex", gap: "14px", alignItems: "center", flexWrap: "wrap" }}>
            <Button variant="default" disabled>
              网络体检
            </Button>
            <span style={{ fontSize: "var(--fs-12)", color: "var(--color-text-secondary)" }}>
              链路体检暂不可用（诊断接口未接入）；未体检时发送后自动探测路径
            </span>
          </div>
          <div style={{ display: "flex", gap: "14px", alignItems: "center", marginTop: "12px" }}>
            <Button data-demo="send" variant="primary" disabled={!canSend} onClick={onSend}>
              {sending
                ? "发起中…"
                : files.length > 0
                  ? `发送（${fmtSize(totalSize)} → MockReceiver）`
                  : "发送"}
            </Button>
            <span style={{ fontSize: "var(--fs-12)", color: "var(--color-text-secondary)" }}>
              点击时服务端二次校验在线状态，防竞态
            </span>
          </div>
        </div>

        <aside>
          <div className="af-card">
            <div className="af-card-h">
              <span className="af-card-t">发送前置检查</span>
            </div>
            <div className="af-card-b">
              <div className="af-statlist-row">
                <span>密钥校验</span>
                <b className="inline-flex items-center gap-2">
                  <StatusDot state={keyInput.trim() ? "online" : "pending"} />
                  {keyInput.trim() ? "已输入" : "待输入"}
                </b>
              </div>
              <div className="af-statlist-row">
                <span>接收端在线</span>
                <b className="inline-flex items-center gap-2">
                  <StatusDot state={receiverOnline ? "online" : "offline"} />
                  {receiverOnline ? "在线" : "离线"}
                </b>
              </div>
              <div className="af-statlist-row">
                <span>链路体检</span>
                <b className="inline-flex items-center gap-2">
                  <StatusDot state="pending" />
                  未体检（可选）
                </b>
              </div>
              <div className="af-annot">
                未体检时发送后自动探测路径（约 3 s）；30 分钟内的体检结果直接作为选路先验。
              </div>
            </div>
          </div>
          <div className="af-card">
            <div className="af-card-h">
              <span className="af-card-t">断点续传提示</span>
            </div>
            <div
              className="af-card-b"
              style={{ fontSize: "var(--fs-13)", color: "var(--color-text-primary)" }}
            >
              对端掉线时会话自动转为<b>等待上线</b>，进度不丢失；重新上线后自动续传或手动继续。
            </div>
          </div>
        </aside>
      </div>
    </section>
  );
}
