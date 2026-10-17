import { useEffect, useRef, useState } from "react";
import StatusDot from "../components/ui/StatusDot";
import Button from "../components/ui/Button";
import ConfirmDialog from "../components/ui/ConfirmDialog";
import SessionCard from "../components/session/SessionCard";
import AwaitingConsentDialog from "../components/session/AwaitingConsentDialog";
import { useAppStore, useSenderStore, useSessionStore } from "../state/store";
import { pair, pairPrepare } from "../lib/api/rest";
import {
  isTauri,
  getServerBase,
  pairPrepare as invokePairPrepare,
  startPair,
  fetchRelayOffer,
  diagTrace,
  fileStats,
  resolveSendFiles,
  type FileStat,
  type PairReceiverIdent,
} from "../lib/api/invoke";
import { formatBytes } from "../lib/format";
import { getCurrentWebview } from "@tauri-apps/api/webview";
// 静态导入同 ReceiverSettingsScreen 判例（open 仅调用时过 invoke 桥，浏览器形态安全）
import { open } from "@tauri-apps/plugin-dialog";

/* 发送屏：hifi.html #sub-send 骨架保真 + U-UI-03 真数据接线
   （拖拽负路径/在线门控/发起配对；链路体检入口已解封=PC-02 C7：在线才亮+transferring 置灰） */

const MAX_FILES = 9;
const MSG_TOO_MANY = "单次最多 9 个文件";
const MSG_DIR = "暂不支持文件夹，请按文件选择";
// KI-060②：选件回执自检共用文案（少入臂与复核剔除臂同文，单点定义保验证锚计数=1）
const MSG_PICK_INEFFECTIVE = "选件未生效，请重新选一次";

/* webkitGetAsEntry 非标准 API：plan Global 3 双转型，不引裸 any */
type FsEntry = { isDirectory: boolean; file: (cb: (f: File) => void) => void };
function entryOf(item: DataTransferItem): FsEntry | null {
  return (item as unknown as { webkitGetAsEntry: () => FsEntry | null }).webkitGetAsEntry();
}

function typeTag(name: string): string {
  const ext = name.split(".").pop()?.toLowerCase() ?? "";
  if (["mov", "mp4", "mkv", "avi"].includes(ext)) return "视频";
  if (["zip", "rar", "7z", "tar", "gz"].includes(ext)) return "压缩包";
  if (["pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx"].includes(ext)) return "文档";
  if (["png", "jpg", "jpeg", "gif", "svg", "webp"].includes(ext)) return "图片";
  return "文件";
}

/* invoke 面错误是 Rust CmdError{code,message} 对象（非 Error 实例）——取 message 供
   「发起失败」行呈现（App.tsx SendBridge 消费 code 判例的 message 侧）；其余原样字符串化。
   429 面：对象携带有限数 retry_after_seconds 时追加「（约 N 秒后重试）」——生产壳内 pair 线
   （invokePairPrepare/startPair）的 CmdError 经本函数到达 keyErr title 与「发起失败」行；
   httpFail 的 Error 实例无该属性（后缀已在 message 内），不会双重追加 */
function errText(err: unknown): string {
  const retry =
    typeof err === "object" && err !== null && "retry_after_seconds" in err
      ? (err as { retry_after_seconds: unknown }).retry_after_seconds
      : undefined;
  const suffix =
    typeof retry === "number" && Number.isFinite(retry) ? `（约 ${retry} 秒后重试）` : "";
  if (err instanceof Error) return err.message + suffix;
  if (typeof err === "object" && err !== null && "message" in err) {
    return String((err as { message: unknown }).message) + suffix;
  }
  return String(err) + suffix;
}

/* 同族取 code 面：CmdError.code 供 prepare 失败分类（2026-09-28 hotfix 三段） */
function errCode(err: unknown): string | null {
  if (typeof err === "object" && err !== null && "code" in err) {
    const code = (err as { code: unknown }).code;
    if (typeof code === "string") return code;
  }
  return null;
}

/* prepare 失败分类：契约码 KEY_INVALID/KEY_EXPIRED 才归「密钥无效或已过期」；
   DEVICE_AUTH_FAILED（401 族已在 Rust 侧刷新重试，仍失败=设备真失效）单独指引；
   其余透传原文 message——死 token 不得再假报「密钥无效」（用户实测实证） */
function keyErrorFace(err: unknown): { title: string; hint: string | null } {
  const code = errCode(err);
  if (code === "KEY_INVALID" || code === "KEY_EXPIRED") {
    return {
      title: "密钥无效或已过期",
      hint: "请检查密钥是否正确，或让接收端重新生成",
    };
  }
  if (code === "KEY_ALREADY_USED") {
    // FI-4（GUI 验收）：临时密钥单次有效，消耗后预检原走 errText 落服务端 message
    // 裸英文（key already used）——码面入映射
    return { title: "密钥已被使用", hint: "临时密钥单次有效，请让接收端重新生成" };
  }
  if (code === "DEVICE_AUTH_FAILED") {
    return { title: "设备鉴权失败，请重启应用重试", hint: null };
  }
  return { title: errText(err), hint: null };
}

/* 兜底轮询（2026-09-28 hotfix 五段）：WS connect.session_offer 双推间歇丢失（推送
   时刻连接断线重连中/宽容解析缺键落零值）→ relayOffer 未就位 → SendBridge 闸不触发，
   host 引擎不起跑（双机实测两轮一挂）。pair 成功后每 3s GET relay-offer 主动拉取：
   拿到含非空 ticket 的 offer 即写入 store（SendBridge 既有闸原样触发，链路零改动）
   并停止；40 次 × 3s = 120s 对齐 m2relay WaitPeer 窗口。409（pending 态正常面）与
   网络错静默续试，KEY_INVALID/SESSION_NOT_FOUND 终局面即停；WS 推送先到（store 现值
   relayOffer 已是本会话且 ticket 非空）即自停不改写；store.sessionId 已切走（取消/
   重新发起）则本轮询过期自停——禁用过期 offer 覆写新会话现值。仅壳内线消费（浏览器
   demo 线无 invoke 桥，轮询不可达）。 */
async function pollRelayOfferBackstop(base: string, sessionId: string): Promise<void> {
  // 十一段诊断埋点：start/offer/stop reason——host 引擎不起跑时先看本链走到哪步
  //（sid 前 8 短标识；base/key 禁入日志）
  diagTrace(`[backstop] start sid=${sessionId.slice(0, 8)}`);
  for (let i = 0; i < 40; i++) {
    await new Promise((r) => setTimeout(r, 3000));
    const st = useSessionStore.getState();
    if (st.sessionId !== sessionId) {
      diagTrace("[backstop] stop reason=session_switched"); // 会话已切换/取消复位：本轮询过期
      return;
    }
    if (st.relayOffer && st.relayOffer.session_id === sessionId && st.relayOffer.ticket) {
      diagTrace("[backstop] stop reason=ws_offer_present"); // WS 推送先到：闸由既有 effect 消费，此处零改写
      return;
    }
    try {
      const offer = await fetchRelayOffer(base, sessionId);
      // 含非空 ticket 才入 store：空票（理论不可达，防御面）不触闸，续试
      if (offer.ticket) {
        diagTrace("[backstop] offer fetched");
        useSessionStore.getState().set({ relayOffer: offer });
        return;
      }
    } catch (err) {
      const code = errCode(err);
      if (code === "KEY_INVALID" || code === "SESSION_NOT_FOUND") {
        diagTrace(`[backstop] stop reason=${code}`); // 终局面
        return;
      }
      // 409 SESSION_STATE_CONFLICT（accept 未落）与其余（网络错/5xx）静默续试
    }
  }
  diagTrace("[backstop] stop reason=exhausted"); // 40 次 × 3s 窗尽未得 offer（观测原静默出口）
}

export function SendScreen() {
  const files = useSenderStore((s) => s.files);
  const keyInput = useSenderStore((s) => s.keyInput);
  const needConfirm = useSenderStore((s) => s.needConfirm);
  const addFiles = useSenderStore((s) => s.addFiles);
  const applyFileSizes = useSenderStore((s) => s.applyFileSizes);
  const removeFile = useSenderStore((s) => s.removeFile);
  // KI-060② 复核臂：size=null 条目按 abs_path 程序性回收（T4 KI-059① removeFiles 同面）
  const removeFiles = useSenderStore((s) => s.removeFiles);
  const clearFiles = useSenderStore((s) => s.clearFiles);
  const setKeyInput = useSenderStore((s) => s.setKeyInput);
  const setNeedConfirm = useSenderStore((s) => s.setNeedConfirm);
  // AN-08 T6（C13）：分享落地标记位——shareBridge 进件成功置 true；一次性消费语义
  // 经 navGo 清除臂实现（切走再回来即不显示）
  const viaShare = useSenderStore((s) => s.viaShare);
  // AN-08 T6 审查 M1/M2：分享进件反馈（闸拒/解析失败）——store 挂接面，与本组件
  // rejectMsg 同块渲染（rejectMsg 优先）；store 侧清单变更即清（例外=removeFiles
  // 程序性回收非用户亲自变更，不清——store.ts KI-059① 注记同源）
  const shareNotice = useSenderStore((s) => s.shareNotice);

  const receiverOnline = useSessionStore((s) => s.receiverOnline);
  const sessionState = useSessionStore((s) => s.state);
  const setView = useAppStore((s) => s.setView);

  const [dragOver, setDragOver] = useState(false);
  const [rejectMsg, setRejectMsg] = useState<string | null>(null);
  const [sending, setSending] = useState(false);
  const [peer, setPeer] = useState<PairReceiverIdent | null>(null); // prepare 解析出的对端真值
  const [keyErr, setKeyErr] = useState<{ title: string; hint: string | null } | null>(null); // prepare 失败分类面（区别于离线）
  // 全部清空二次确认（UI-02 T2/UI-4）：弹窗开关闭环在包裹层，clearFiles 函数体零改动
  const [clearOpen, setClearOpen] = useState(false);
  const fileInputRef = useRef<HTMLInputElement>(null);

  /* WS 连接职责已上移 App 层 WsBridge 常驻桥（2026-09-28 热修）：本屏不再 connectWS/
     ensureDevice 预置——此处曾是 connectWS 唯一调用点，接收端冷启动/长驻永不建连
     （App.tsx WsBridge 注记载根因）；ws.ts 单例 socket 语义下双 connectWS 幂等，删除
     只为职责归一。浏览器身份预置由 connectWS 入口 ensureDevice 吸收，语义不变。 */

  /* 在线门控数据源（2026-09-28 hotfix）：pair/prepare 密钥预检——原 getPresence 硬编码
     dev-receiver-01 假设备恒离线致 canSend 恒锁，密钥→对端解析唯一真值面是 prepare。
     双驱动：keyInput 变更 300ms 防抖即查 + 30s 轮询续查（effect 以 keyInput 为 dep 逐键
     重装、清旧定时器=天然防抖）。壳内走 invoke pair_prepare（webview 跨源 + 服务端零
    CORS → apiFetch 确定性必挂，U-C-01 T9 判例）；浏览器线保留 rest.ts 同源面。
    prepare 失败按 code 分类呈失败面且在线闸复位，不清输入（防抖轮询继续试）。 */
  useEffect(() => {
    const key = keyInput.trim();
    // 逐键重置：旧钥对端信息不得跨键残留，防抖窗内统一呈「等待密钥校验…」
    setPeer(null);
    setKeyErr(null);
    if (!key) {
      // 密钥清空即回落未校验态：在线闸复位（canSend 公式不动，过期真值不得残留）
      useSessionStore.getState().set({ receiverOnline: false });
      return;
    }
    let alive = true;
    const check = () => {
      void (async () => {
        try {
          const prep = isTauri()
            ? await invokePairPrepare(await getServerBase(), key)
            : await pairPrepare(key);
          if (!alive) return;
          setPeer(prep.receiver);
          setKeyErr(null);
          setNeedConfirm(prep.need_confirm);
          useSessionStore.getState().set({ receiverOnline: prep.online });
        } catch (err) {
          if (!alive) return;
          // prepare 失败按 code 分类（KEY_INVALID/KEY_EXPIRED 才是密钥问题）呈失败面，
          // 在线闸保守复位（服务端是唯一权威，按钮锁定 ≤30s 至下轮轮询自愈）
          setPeer(null);
          setKeyErr(keyErrorFace(err));
          useSessionStore.getState().set({ receiverOnline: false });
        }
      })();
    };
    const debounce = window.setTimeout(check, 300);
    // 定时轮询 30s 只兜对端在线态变化（2026-09-28：5s 轮询会打满服务端 IP 限速
    // 20/60s 致 429，降频治根，服务端 IPLimit 已同步放宽 10 倍）；密钥输入仍走 300ms 防抖即查
    const poll = window.setInterval(check, 30000);
    return () => {
      alive = false;
      window.clearTimeout(debounce);
      window.clearInterval(poll);
    };
  }, [keyInput, setNeedConfirm]);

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
          // 批 0 T1 stat 回填：file_stats 实测字节按 abs_path 对位覆写 0 占位；
          // null（stat 失败）过滤掉，已删项 store 内匹配不上即原样跳过
          void fileStats(paths)
            .then((stats) =>
              applyFileSizes(
                stats
                  .filter((s): s is FileStat & { size: number } => s.size !== null)
                  .map((s) => ({ abs_path: s.path, size: s.size })),
              ),
            )
            .catch(() => {}); // stat 失败静默：size 留 0 与现行为一致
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
  }, [addFiles, applyFileSizes]);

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

  /* 壳内「点击选择」改走 dialog 原生对话框（2026-09-28 hotfix 四段）：HTML input 拾取
     的 File 载荷无 abs_path，App.tsx SendBridge 触发闸要求清单全量含 abs_path——壳内
     走旧线引擎永不起跑（对端 attach 等窗 120s 超时根因）；浏览器形态保留 HTML input 线
     （demo 线零回归）。AN-06 T2（CTR-A2）：选中 URI 经 resolve_send_files 双臂——桌面
     identity 直通（cached_path=原路径）/ Android picked 副本拷贝；展示名/size 由解析面
     直接回填（免 file_stats 二次回填），cached_path 入 abs_path → file_stats/start_send/
     send_sessions 全消费副本路径（FR-11.3）。 */
  const openPicker = () => {
    if (!isTauri()) {
      fileInputRef.current?.click();
      return;
    }
    void open({ multiple: true })
      .then((picked) => {
        if (picked === null) return; // 用户取消：静默返回，清单与提示面零变更
        if (picked.length > MAX_FILES) {
          setRejectMsg(MSG_TOO_MANY); // 整批拒绝：一项都不入清单（与拖拽/HTML5 闸同语义）
          return;
        }
        // KI-060② 回执自检：MIUI 侧 NPE 可能吞选件结果（用户以为选了、清单没变的
        // 静默失败面）——resolveSendFiles 调用前后 store 快照对比，新增条数少于
        // 所选 URI 数即提示重选；== 所选数走成功臂清旧提示（R2-F17 裁定禁删此行）
        return resolveSendFiles(picked).then((resolved) => {
          // 快照紧贴消费点（终审 E7）：快照与 addFiles 间零 await = 竞态窗归零
          //（原快照悬在 then 外，resolveSendFiles 的 await 窗内其他臂改动清单即污染计数差）
          const beforeCount = useSenderStore.getState().files.length;
          addFiles(
            resolved.map((r) => ({
              rel_path: r.display_name,
              size: r.size ?? 0, // null（stat 失败）→ 0 占位与现行为一致，禁伪造数值
              abs_path: r.cached_path,
            })),
          );
          if (useSenderStore.getState().files.length - beforeCount < picked.length) {
            setRejectMsg(MSG_PICK_INEFFECTIVE);
          } else {
            setRejectMsg(null); // 清旧提示；其余静默成功（不新增提示面）
          }
          // 复核臂（T4 同 fileStats API）：副本 stat 失败（size=null）= 条目不可用，
          // 程序性回收并提示同文案；契约恒成功面，防御 catch 同 drop 站点静默口径
          void fileStats(resolved.map((r) => r.cached_path))
            .then((stats) => {
              const dead = stats.filter((s) => s.size === null).map((s) => s.path);
              if (dead.length > 0) {
                removeFiles(dead);
                setRejectMsg(MSG_PICK_INEFFECTIVE);
              }
            })
            .catch(() => {});
        });
      })
      .catch((err) => {
        // 对话框/解析 invoke 失败不静默吞（ReceiverSettingsScreen code 短行同口径）。
        // F10（G4 不落 UI）：CmdError.message 可内嵌路径 → 有 code 显 code，无 code
        // 才回退 message
        setRejectMsg(`选择失败：${errCode(err) ?? errText(err)}`);
      });
  };

  const onSend = () => {
    if (!receiverOnline || sending || files.length === 0 || !keyInput.trim()) return;
    setSending(true);
    void (async () => {
      try {
        const key = keyInput.trim();
        // 同次点击内 prepare 后立即 pair（mock 语义允许）；needConfirm 仅改显示，不阻塞 pair。
        // 2026-09-28 hotfix：壳内双调走 invoke 面（webview 跨源 + 服务端零 CORS →
        // apiFetch 确定性必挂，U-C-01 T9 判例）；浏览器形态保留 rest.ts 同源面（demo 线
        // 不动）。pending 态行为保持原 rest 版：两态同回填 sessionId + state="pending"。
        if (isTauri()) {
          const base = await getServerBase();
          const prep = await invokePairPrepare(base, key);
          setNeedConfirm(prep.need_confirm);
          const out = await startPair(
            base,
            key,
            files.map(({ rel_path, size, abs_path }) => ({ rel_path, size, abs_path })),
          );
          useSessionStore.getState().set({ sessionId: out.session_id, state: "pending" });
          // 兜底轮询（五段）：WS 推送间歇丢失时主动拉 relay-offer 补位既有闸；
          // fire-and-forget 不阻塞 onSend（sending 复位不牵连 120s 轮询窗）
          void pollRelayOfferBackstop(base, out.session_id);
        } else {
          const prep = await pairPrepare(key);
          setNeedConfirm(prep.need_confirm);
          const resp = await pair(
            key,
            files.map(({ rel_path, size }) => ({ rel_path, size })),
          );
          useSessionStore.getState().set({ sessionId: resp.session_id, state: "pending" });
        }
        setRejectMsg(null);
      } catch (err) {
        // FI-4 残余（审查 LOW-2）：key 类码走 keyErrorFace 中文面，其余保留 errText 原文
        const kc = errCode(err);
        setRejectMsg(
          kc === "KEY_ALREADY_USED" || kc === "KEY_INVALID" || kc === "KEY_EXPIRED"
            ? `发起失败：${keyErrorFace(err).title}`
            : `发起失败：${errText(err)}`,
        );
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

      {/* AN-08 T6（C9+C13）：share_landing 确认行——「N 个文件 · 合计 X → 已入发送
          清单」；件 = af-list-row-sub（card-desc role 的 impl 映射，T3 批 GC2 同值
          token 引用先例）；files 空（用户已清空）不渲染空数字面 */}
      {viaShare && files.length > 0 && (
        <div className="af-list-row-sub" role="status">
          {files.length} 个文件 · 合计 {formatBytes(totalSize)} → 已入发送清单
        </div>
      )}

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
                  onClick={() => setClearOpen(true)}
                  disabled={files.length === 0}
                >
                  全部清空
                </Button>
              </div>
            </div>
            <div className="af-card-b">
              <div
                data-demo="dropzone"
                className={dragOver ? "af-dropzone is-dragover" : "af-dropzone"}
                role="button"
                tabIndex={0}
                aria-label="拖拽或点击选择文件"
                onDragOver={(e) => {
                  e.preventDefault();
                  setDragOver(true);
                }}
                onDragLeave={() => setDragOver(false)}
                onDrop={onDrop}
                onClick={openPicker}
                onKeyDown={(e) => {
                  if (e.key === "Enter" || e.key === " ") openPicker();
                }}
              >
                <div className="af-dz-icon"></div>
                {/* C12 文案双态：桌面原文案不动、移动断点显「点击选择文件」（去拖拽语义）——
                    双文案断点控显（显隐规则落 app.css 移动块）；aria-label 断点无关保留 */}
                <div className="af-dropzone-big af-dz-text-d">将文件拖拽到此处，或点击选择</div>
                <div className="af-dropzone-big af-dz-text-m">点击选择文件</div>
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
              {(rejectMsg ?? shareNotice) && (
                <div
                  data-demo="reject-reason"
                  role="alert"
                  style={{
                    marginTop: "var(--space-12)",
                    padding: "var(--space-10) var(--space-16)",
                    borderRadius: "4px",
                    border: "1px solid var(--color-state-danger)",
                    color: "var(--color-state-danger)",
                    fontSize: "var(--fs-13)",
                  }}
                >
                  {rejectMsg ?? shareNotice}
                </div>
              )}
              {files.length > 0 && (
                <div className="af-tbl-wrap">
                  <table className="af-tbl" style={{ marginTop: "var(--space-18)" }}>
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
                          <td className="af-num">{formatBytes(f.size)}</td>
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
                  marginTop: "var(--space-14)",
                  fontSize: "var(--fs-13)",
                  color: "var(--color-text-secondary)",
                }}
              >
                <span>
                  共{" "}
                  <b style={{ color: "var(--color-text-primary)" }}>
                    {files.length} 个文件 · {formatBytes(totalSize)}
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
              <div
                style={{ display: "flex", gap: "var(--space-10)", marginBottom: "var(--space-18)" }}
              >
                <input
                  data-demo="key"
                  className="af-input"
                  style={{ flex: 1 }}
                  placeholder="粘贴密钥 / 分享链接 aerofold://pair?c=…"
                  value={keyInput}
                  onChange={(e) => setKeyInput(e.target.value)}
                  aria-label="接收密钥或分享链接"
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
                  padding: "var(--space-16) var(--space-20)",
                  display: "flex",
                  alignItems: "center",
                  gap: "var(--space-16)",
                  background: "var(--color-bg-surface)",
                }}
              >
                <div
                  className="af-hatch"
                  style={{ width: "38px", height: "38px", borderRadius: "50%" }}
                ></div>
                <div style={{ flex: 1 }}>
                  {keyErr ? (
                    <>
                      <div style={{ color: "var(--color-state-danger)", fontWeight: 700 }}>
                        {keyErr.title}
                      </div>
                      {keyErr.hint && (
                        <div
                          style={{
                            fontSize: "var(--fs-11)",
                            color: "var(--color-text-secondary)",
                            marginTop: "var(--space-4)",
                          }}
                        >
                          {keyErr.hint}
                        </div>
                      )}
                    </>
                  ) : peer ? (
                    <>
                      <div style={{ color: "var(--color-text-primary)", fontWeight: 700 }}>
                        {peer.name || peer.device_id}{" "}
                        <span className="af-tag">{peer.platform}</span>
                        {needConfirm && <span className="af-tag">临时密钥 · 等待对方确认</span>}
                      </div>
                      <div
                        className="af-mono"
                        style={{
                          fontSize: "var(--fs-11)",
                          color: "var(--color-text-secondary)",
                          marginTop: "var(--space-4)",
                        }}
                      >
                        {peer.device_id} · 发送前置检查决定可发性
                      </div>
                    </>
                  ) : (
                    <>
                      <div style={{ color: "var(--color-text-primary)", fontWeight: 700 }}>
                        等待密钥校验…
                      </div>
                      <div
                        style={{
                          fontSize: "var(--fs-11)",
                          color: "var(--color-text-secondary)",
                          marginTop: "var(--space-4)",
                        }}
                      >
                        输入密钥后自动校验对端身份与在线状态
                      </div>
                    </>
                  )}
                </div>
                <span className={`af-badge ${receiverOnline ? "af-badge-solid" : ""}`}>
                  <StatusDot state={receiverOnline ? "online" : "offline"} />
                  {receiverOnline ? "在线" : "离线"}
                </span>
              </div>
              {/* 备选状态仅在密钥已解析出对端（peer 非空）且离线时呈现——密钥无效/
                  未校验态由上方对端卡主面表达，不再叠发「离线」误导信息 */}
              {!receiverOnline && peer && (
                <div
                  style={{
                    border: "1px dashed var(--color-text-secondary)",
                    borderRadius: "4px",
                    padding: "var(--space-14) var(--space-20)",
                    marginTop: "var(--space-14)",
                  }}
                >
                  <div
                    style={{
                      fontSize: "var(--fs-12)",
                      fontWeight: 700,
                      color: "var(--color-text-secondary)",
                      marginBottom: "var(--space-10)",
                    }}
                  >
                    备选状态 · 接收端离线时
                  </div>
                  <div
                    style={{
                      display: "flex",
                      alignItems: "center",
                      gap: "var(--space-16)",
                      flexWrap: "wrap",
                    }}
                  >
                    <span className="af-badge" id="send-offline-reason">
                      <StatusDot state="offline" />
                      离线：接收端不在线，发送已锁定；对端上线后自动解锁
                    </span>
                  </div>
                </div>
              )}
            </div>
          </div>

          <div
            style={{
              display: "flex",
              gap: "var(--space-14)",
              alignItems: "center",
              flexWrap: "wrap",
            }}
          >
            {/* 体检入口解封（PC-02 C7/UI-17，FR-9.2）：对端在线才亮；transferring 硬置灰
                （F-1：30s 全速探针与在途传输争带宽——主防线=UI 置灰，同 CheckupScreen 运行钮） */}
            <Button
              variant="default"
              data-demo="checkup-entry"
              disabled={!receiverOnline || sessionState === "transferring"}
              onClick={() => setView("checkup")}
            >
              测试传输通道
            </Button>
            <span style={{ fontSize: "var(--fs-12)", color: "var(--color-text-secondary)" }}>
              {sessionState === "transferring"
                ? "传输进行中：体检已锁定（全速探针会与在途传输争带宽）"
                : "对端在线可用；体检结果 30 分钟内作为选路先验。未体检时发送后自动探测路径"}
            </span>
          </div>
          <div
            style={{
              display: "flex",
              gap: "var(--space-14)",
              alignItems: "center",
              marginTop: "var(--space-12)",
            }}
          >
            <Button data-demo="send" variant="primary" disabled={!canSend} onClick={onSend}>
              {sending
                ? "发起中…"
                : files.length > 0
                  ? `发送（${formatBytes(totalSize)} → ${peer?.name || "接收端"}）`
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
                <span>接收端状态</span>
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
      {/* 全部清空二次确认（UI-02 T2/UI-4）：同步 store 操作，busy 不接（契约明示） */}
      <ConfirmDialog
        open={clearOpen}
        onOpenChange={(o) => !o && setClearOpen(false)}
        title="全部清空文件清单？"
        description="将清空文件清单中的全部条目。"
        confirmLabel="全部清空"
        cancelLabel="取消"
        onConfirm={() => {
          setClearOpen(false);
          clearFiles();
        }}
      />
    </section>
  );
}
