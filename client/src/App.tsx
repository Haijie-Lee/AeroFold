import { useEffect, useState, type JSX } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  isPermissionGranted,
  requestPermission,
  sendNotification,
} from "@tauri-apps/plugin-notification";
import {
  useAppStore,
  useSenderStore,
  useSessionStore,
  type EndId,
  type RelayOffer,
  type SenderFile,
  type ViewId,
} from "./state/store";
import {
  isTauri,
  getServerBase,
  getSettings,
  sendStart,
  sendStatus,
  onSendEvent,
  onRecvEvent,
  onPresenceStatus,
  presenceStatus,
  presenceStart,
  deviceIdGet,
  diagTrace,
  fileStats,
  pendingFlashSet,
  sessionComplete,
  type SendEventPayload,
  type RecvEventPayload,
} from "./lib/api/invoke";
import * as autoResume from "./lib/autoResume";
import { initFgsBridge } from "./lib/fgsBridge";
import { initShareBridge } from "./lib/shareBridge";
import { gateMeteredSend, initMeteredWatch } from "./lib/meteredGate";
import { connectWS } from "./lib/api/ws";
import { SendScreen } from "./screens/SendScreen";
import { ReceiveScreen } from "./screens/ReceiveScreen";
import { SettingsScreen } from "./screens/SettingsScreen";
import { TransferScreen } from "./screens/TransferScreen";
import { CheckupScreen } from "./screens/CheckupScreen";
import { SenderHistoryScreen } from "./screens/SenderHistoryScreen";
import { ReceiverHistoryScreen } from "./screens/ReceiverHistoryScreen";
import { ReceiverSettingsScreen } from "./screens/ReceiverSettingsScreen";
import { InboxScreen } from "./screens/InboxScreen";
import { MobileMoreScreen } from "./screens/MobileMoreScreen";
import { MobileHistoryScreen } from "./screens/MobileHistoryScreen";
import { MobileSettingsScreen } from "./screens/MobileSettingsScreen";
import { MobileBottomNav } from "./components/ui/MobileBottomNav";
import ConnectionBanner from "./components/ui/ConnectionBanner";
import Onboarding from "./components/ui/Onboarding";
import AwaitingConsentDialog from "./components/session/AwaitingConsentDialog";
import MeteredPromptDialog from "./components/ui/MeteredPromptDialog";
import PresenceIndicator from "./components/ui/PresenceIndicator";
import SideInfo from "./components/ui/SideInfo";

/* 双端壳（frontend-handoff §1 / hifi #end-* 结构；UR-03 D4/D5 清场）：
   header 端切换 tab 裁剪侧栏导航与信息盒。 */

interface NavItem {
  id: ViewId;
  label: string;
  cap: string;
}

interface EndConfig {
  sideTitle: string;
  nav: NavItem[];
}

const ENDS: Record<EndId, EndConfig> = {
  sender: {
    sideTitle: "AEROFOLD · 发送端",
    nav: [
      { id: "send", label: "发送", cap: "拖拽 · 密钥 · 门控" },
      { id: "transfer", label: "传输", cap: "状态机 · 降级叙事" },
      { id: "checkup", label: "链路体检", cap: "体检报告 · 先验" },
      { id: "send-history", label: "传输历史", cap: "失败可重试" },
      { id: "send-settings", label: "设置", cap: "服务器 · 缓存 · 传输" },
    ],
  },
  receiver: {
    sideTitle: "AEROFOLD · 接收端",
    nav: [
      { id: "standby", label: "待命", cap: "密钥 · 白名单 · 常驻" },
      { id: "inbox", label: "收件箱", cap: "确认 · 进度 · 待续收" },
      { id: "recv-history", label: "接收历史", cap: "残留可清理" },
      { id: "recv-settings", label: "设置", cap: "存放路径 · 密钥 · 续传" },
    ],
  },
};

// AN-08 T4（C5/C7）：末席占位件随 m-settings 换真件退役删除——移动合段三屏全真件
// （noUnusedLocals 开启，换件后占位件零引用必须同批删）
const SCREENS: Record<ViewId, () => JSX.Element> = {
  send: SendScreen,
  transfer: TransferScreen,
  checkup: CheckupScreen,
  "send-history": SenderHistoryScreen,
  "send-settings": SettingsScreen,
  standby: ReceiveScreen,
  inbox: InboxScreen,
  "recv-history": ReceiverHistoryScreen,
  "recv-settings": ReceiverSettingsScreen,
  // AN-08 T2/T3/T4（C5/C7）：more/m-history/m-settings 三移动合段屏真件全挂
  more: MobileMoreScreen,
  "m-history": MobileHistoryScreen,
  "m-settings": MobileSettingsScreen,
};

/* ---- U-C-03 T3（C-4 触发闸 + C-3 send-event→store 映射）----
   SendBridge 挂 App 顶层常驻：触发闸跨视图切换存活；demo/浏览器形态零进（isTauri 闸
   + 清单含 abs_path 闸，GC11 demo 依赖面不回归）。 */

// chunk-confirmed 近似累计表（file_id → {acked, total}）：C-3 载荷无 bytes 字段（壳层
// 字节累计表只供 relay-usage 上报，8924e1c 实形），UI 以 Σacked/Σtotal × total_bytes
// 折算进度，send-report ok 以 bytes_confirmed 终值校正；session 起止即清防跨会话串扰。
const ackedChunks = new Map<number, { acked: number; total: number }>();

function onSendEventPayload(p: SendEventPayload): void {
  const st = useSessionStore.getState();
  switch (p.type) {
    case "session-started":
      // K10 会话锚行（T5 端到端耗时差分起点；RFC3339 时间戳由 diag 通道自带）
      diagTrace("[session] started");
      ackedChunks.clear();
      st.set({
        state: "transferring",
        progress: { bytes_sent: 0, total_bytes: p.total_bytes },
        prev: null,
        lastReason: null,
        lastRetryAfter: null, // 批 0 T2（C-12）：清除点与 lastReason 同步
        lastLocalNetHint: false, // LAN-02 P1：清除点与 lastReason 同点
        resumeHint: null,
      });
      break;
    case "chunk-confirmed": {
      ackedChunks.set(p.file_id, { acked: p.acked_in_file, total: p.total_in_file });
      let ackedSum = 0;
      let totalSum = 0;
      for (const v of ackedChunks.values()) {
        ackedSum += v.acked;
        totalSum += v.total;
      }
      const cur = st.progress;
      // 近似字节（载荷无 bytes 面，按分片占比折算；终值由 send-report 校正——store.ts 注记）
      const approx =
        cur.total_bytes > 0 && totalSum > 0
          ? Math.round((ackedSum / totalSum) * cur.total_bytes)
          : cur.bytes_sent;
      // prev 差分基点沿用 ws.ts transfer.progress 机制（SessionCard Δbytes/Δt 出 mbps）
      st.set({
        progress: { ...cur, bytes_sent: approx },
        prev: { bytes_sent: cur.bytes_sent, ts: Date.now() },
      });
      break;
    }
    case "retrying":
      st.set({ lastReason: `重试中(#${p.attempt})`, lastLocalNetHint: false }); // C-3 表：lastReason="重试中(#attempt)"；hint 同点清除（LAN-02 P1）
      break;
    case "resumed":
      st.set({ resumeHint: `已从镜像恢复：跳过 ${p.skipped_chunks} 个已确认分片` });
      break;
    case "protocol-note":
      st.set({ lastEvent: { note: p.note } }); // C-3 表：lastEvent 调试位
      break;
    case "send-report":
      ackedChunks.clear();
      // 终态清 UC-04 快照（T4：completed/failed——cancelled 走引擎 error 臂同达此处）
      useSessionStore.getState().set({ lastSendPaths: null });
      if (p.result === "ok") {
        const cur = st.progress;
        // 终值校正（C-3）：bytes_confirmed 为引擎权威口径
        st.set({
          state: "completed",
          lastReason: null,
          lastRetryAfter: null, // 批 0 T2（C-12）：清除点与 lastReason 同步
          lastLocalNetHint: false, // LAN-02 P1：清除点与 lastReason 同点
          progress: {
            bytes_sent: p.bytes_confirmed,
            total_bytes: Math.max(cur.total_bytes, p.bytes_confirmed),
          },
        });
      } else {
        st.set({ state: "failed", lastReason: p.error_code, lastLocalNetHint: false }); // G4：变体名级错误码；hint 仅 sendStart catch 点置位（LAN-02 P1）
      }
      // K10 会话锚行（T5 端到端耗时差分终点；result 取 report 载荷字段）
      diagTrace(`[session] done result=${p.result}`);
      break;
    case "usage-report-failed":
      st.set({ lastEvent: { note: `relay-usage 上报失败（${p.session_short}）` } });
      break;
    case "direct-fallback":
      // C8 降级叙事（T4 F）：prefer 回退发生（GC1 闭集内失败句柄回交）——lastReason=
      // 变体名级 reason（copy.ts CODE_TEXT 命中「直连未达，已回中继」）+ pathType=relay
      //（PATH_LABEL「中继兜底」徽标）；清除点与 lastReason 既有清除点同步
      //（session-started/终态/取消已覆盖，零新清除位）
      st.set({ lastReason: p.reason, pathType: "relay" });
      break;
    case "path-established": {
      // K7→K8 映射逐字：punch_ms→punchMs / fpx_ms→fpxMs / punch_timeouts→punchTimeouts，
      // path/outcome/reason 原名直传，null 原样传 null；此臂不清任何既有位（S1：本帧
      // 先于 session-started 到达，非清除点）
      st.set({
        pathMetrics: {
          path: p.path,
          outcome: p.outcome,
          punchMs: p.punch_ms,
          fpxMs: p.fpx_ms,
          punchTimeouts: p.punch_timeouts,
          reason: p.reason,
        },
      });
      // K10 行（T5 判据 grep "[path]"）：数值或 "-"，reason 非 null 尾随
      diagTrace(
        `[path] path=${p.path} outcome=${p.outcome} punch_ms=${p.punch_ms ?? "-"} fpx_ms=${p.fpx_ms ?? "-"} timeouts=${p.punch_timeouts}` +
          (p.reason !== null ? ` reason=${p.reason}` : ""),
      );
      break;
    }
    default:
      break; // file-done / served-from-cache / terminal-cleaned：C-3 表「—」，无 store 动作
  }
}

// 触发闸进行中集合（R-3 竞态面）：effect 重入（files/relayOffer 变更）在 await
// sendStatus 窗口内的并发 start 去重；Rust start_send 再入防护为最后防线。
const startingSends = new Set<string>();

// KI-059① 灭弧标记（审查 Important#1 / Ruling 2026-10-17 方案 a）：预检回收条目时
// removeFiles 改写 store files 必致触发闸 effect 因 deps [relayOffer, files] 重入——
// 不拦则存活项在用户零再动作下被自动续发（计量态还会在提示后弹计量窗），与
// 「请重新选件」文案直接矛盾。记下回收时的 offer+回收后 files 快照，下轮 effect 按
// abs_path 列表内容相等（F-I2，sameAbsPaths）判等一击早退；语义=只灭 removeFiles
// 自己引起的那一次重入。
let arcSuppressed: { offer: RelayOffer; files: SenderFile[] } | null = null;

// F-I2（终审收口）：灭弧匹配从引用相等改内容相等——removeFiles filter 恒产新引用，
// SendScreen 复核臂两次 fileStats 乱序 resolve 时引用判等击穿标记 → 存活项自动续发
//（E4 竞态族核销条件）。逐项比 abs_path：内容相等=清单未变仍不发，用户改清单/新
// pair 即失配放行（灭弧语义，2026-10-17 手推口径）。
function sameAbsPaths(a: SenderFile[], b: SenderFile[]): boolean {
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) {
    if (a[i].abs_path !== b[i].abs_path) return false;
  }
  return true;
}

function SendBridge(): null {
  const relayOffer = useSessionStore((s) => s.relayOffer);
  const files = useSenderStore((s) => s.files);

  // send-event 订阅（C-3 状态机映射）：挂载一次，卸载即 unlisten（含 resolve 竞态自弃）
  useEffect(() => {
    if (!isTauri()) return;
    let unlisten: (() => void) | null = null;
    let alive = true;
    void onSendEvent(onSendEventPayload).then((u) => {
      if (alive) unlisten = u;
      else u();
    });
    return () => {
      alive = false;
      unlisten?.();
    };
  }, []);

  // 触发闸（C-4/F1 版 + P1 角色卫）：connect.session_offer 到位（store.relayOffer）且
  // role=host + 清单全量含 abs_path（Tauri 形态判据——浏览器/demo 清单恒无 abs_path，
  // 闸恒关）+ send_status 幂等闸（done/running 不再触发，C-4「幂等闸」逐字）。
  // 角色表（P1 终审，钉点 2/2，另一处在 AwaitingConsentDialog realOpen）：
  // host = 发送端自动跑（此处起跑发送）/ guest = 弹窗（接收端 UI）——guest 票到达时
  // 发送端不动，接收端确认链属接收端程序
  useEffect(() => {
    if (!isTauri() || relayOffer === null || relayOffer.role !== "host") return;
    // 灭弧臂（审查 Important#1；F-I2 改内容匹配）：removeFiles 引起的那一次重入
    //（同 offer + 回收后 files 的 abs_path 列表内容相等）一击不发；标记失配（用户
    // 变更清单 / 新 pair 换新 offer）即自清放行——手动再发路径零锁死。
    if (arcSuppressed !== null) {
      if (arcSuppressed.offer === relayOffer && sameAbsPaths(arcSuppressed.files, files)) return;
      arcSuppressed = null;
    }
    const paths: string[] = [];
    for (const f of files) {
      if (f.abs_path === undefined) return; // 混入无路径项（如壳内 file input 拾取）→ 整批不触发
      paths.push(f.abs_path);
    }
    if (paths.length === 0) return;
    const sessionId = relayOffer.session_id;
    if (startingSends.has(sessionId)) return;
    startingSends.add(sessionId);
    void (async () => {
      try {
        // U-C-04 T4（C-5/F9）+ T4 F（C2 表）：触发时读壳内持久化 strict_direct/prefer_direct
        // 双键并透传 start_send（本闸内必为 Tauri 形态；读恒成功——settings 容错回退
        // Default）。strict=true 且建连失败时 send_start 即 reject（FR-10.9 三分类码），
        // 走下方 catch 落 lastReason——SessionCard 按 STRICT_CODE_TEXT 映射呈现（U-C-04
        // T5）；(false,true) 档直连未达时引擎机会回退中继（direct-fallback 帧落
        // lastReason，见 onSendEventPayload direct-fallback 臂）。
        const { strict_direct: strict, prefer_direct } = await getSettings();
        const status = await sendStatus(sessionId);
        if (status !== "idle") return;
        // KI-059①（T4）：发送前源预检——逐路径 stat 清单源，size=null（stat 失败=
        // 源已失效/被删）者按 s.path 并入缺失集；缺失集非空（含=全部条目）即回收
        // 清单条目 + setShareNotice 送达 SendScreen（rejectMsg 系组件内 state，App 侧
        // 禁直接写），并 return 不发 pair——防 build_manifest 后端 INTERNAL_ERROR。
        // 置位序硬约束：预检先于计量闸——预检失败不弹计量窗（gateMeteredSend 不达）。
        const stats = await fileStats(paths);
        const missing: string[] = [];
        for (const s of stats) {
          if (s.size === null) missing.push(s.path);
        }
        if (missing.length > 0) {
          useSenderStore.getState().removeFiles(missing);
          useSenderStore.getState().setShareNotice("源已失效，请重新选件（清单已移除失效文件）");
          // 灭弧（Ruling 2026-10-17 方案 a，审查 Important#1；F-I2 内容匹配）：
          // removeFiles 必致本 effect deps 重入，取回收后的 files 快照记一次性标记——
          // 下轮同 offer + abs_path 列表内容相等即一击早退（乱序 resolve 恒新引用不再
          // 击穿标记），存活项不自动续发；用户再动清单 / 新 pair 到来即失配自清。
          arcSuppressed = { offer: relayOffer, files: useSenderStore.getState().files };
          return;
        }
        // AN-11 T2：发送前计量闸（FR-11.12 前半，全断点）——同一闸函数 SessionCard
        // 续传路径同款；(metered=true 含未知态)→弹（取消=中止不发 return 零副作用），
        // (false,true)→直通。预估=Σ file.size（Tauri drop 载荷 size 0 占位面以
        // session-started total_bytes 权威值为准，此处清单现值为最佳先验）
        const estBytes = files.reduce((n, f) => n + f.size, 0);
        if (!(await gateMeteredSend(estBytes))) return;
        // K8（S1 裁定）：会话发起触发位清 pathMetrics（上会话完成卡信息行保留至此，
        // 此处发起即清防串屏；计量闸后 invoke 前——取消窗内零副作用）
        useSessionStore.getState().set({ pathMetrics: null });
        await sendStart({
          session_id: sessionId,
          ticket: relayOffer.ticket,
          relay_urls: relayOffer.relay_urls,
          sid: relayOffer.sid,
          // offer 载荷缺 rate_hint 时 ws.ts 宽容解析落 0：0 视为未设 → null（引擎默认）
          rate_hint: relayOffer.rate_hint > 0 ? relayOffer.rate_hint : null,
          file_paths: paths,
          strict,
          prefer_direct,
          stun_servers: relayOffer.stun_servers,
        });
        // UC-04 T4（plan §3 裁定 3）：起跑成功即落档会话级 file_paths 快照——
        // paused 卡「继续发送」按钮唯一消费源（senderStore 暂存区可被随时增删，A15）
        useSessionStore.getState().set({ lastSendPaths: paths });
      } catch (err) {
        // 只取 CmdError.code 入 store（message 可能含路径——G4 面不入 UI 态）
        const code =
          typeof err === "object" && err !== null && "code" in err
            ? String((err as { code: unknown }).code)
            : "INTERNAL_ERROR";
        // KI-063③：建连失败落 diag 短串（G4——只码；路径/message 不入 diagTrace）
        diagTrace(`[send] start err code=${code}`);
        // 批 0 T2（T2-5/C-13）：429 时 Rust CmdError 携带 retry_after_seconds → 透传
        // 入 store 供 SessionCard 展示；不存在（非 number）显式置 null——与终态清除
        // 同义，防上一次会话残留
        const retryAfter =
          typeof err === "object" &&
          err !== null &&
          "retry_after_seconds" in err &&
          typeof (err as { retry_after_seconds: unknown }).retry_after_seconds === "number"
            ? (err as { retry_after_seconds: number }).retry_after_seconds
            : null;
        // LAN-02 P1：message 只正则判读不落 store（G4）——os error 65/EHOSTUNREACH =
        // macOS 本地网络授权缺失实证签名（docs/learnings/2026-10-01）
        const localNetHint =
          typeof err === "object" &&
          err !== null &&
          "message" in err &&
          /os error 65\b|EHOSTUNREACH/i.test(String((err as { message: unknown }).message));
        useSessionStore.getState().set({
          state: "failed",
          lastReason: code,
          lastRetryAfter: retryAfter,
          lastLocalNetHint: localNetHint,
        });
      } finally {
        startingSends.delete(sessionId);
      }
    })();
  }, [relayOffer, files]);

  return null;
}

/* ---- U-R-02 T3（F10 落点）：recv-event → recvProgress/状态映射 ----
   RecvBridge 挂 App 顶层常驻（SendBridge 同形态）：接收端引擎事件驱动接收卡数据源
   recvProgress + 会话状态（session-started→transferring、session-done/recv-report→
   终态）；浏览器/demo 零进（isTauri 闸），发送线 recvProgress 恒 null 零回归。 */

function onRecvEventPayload(p: RecvEventPayload): void {
  const st = useSessionStore.getState();
  switch (p.type) {
    case "session-started":
      // K10 会话锚行（T5 端到端耗时差分起点；RFC3339 时间戳由 diag 通道自带）
      diagTrace("[session] started");
      st.set({
        state: "transferring",
        recvProgress: {
          file_id: 0,
          acked_in_file: 0,
          total_in_file: 0,
          files_verified: 0,
          done: false,
          bytes_total: 0, // 引擎无源期占 0：UI 侧 0=隐藏字节面（store.ts Fix-4 注记）
          total_bytes_hint: p.total_bytes, // AN-11 T3：清单总字节先验（计量弹窗剩余面）
          files: {}, // 单文件粒度面（T4/C-6）随会话起清——防跨会话串扰（SendBridge ackedChunks 同纪律）
        },
        lastReason: null,
        lastRetryAfter: null, // 批 0 T2（C-12）：清除点与 lastReason 同点
        lastLocalNetHint: false, // LAN-02 P1：清除点与 lastReason 同点
      });
      break;
    case "file-progress": {
      // files 面写入（C-6/F14 三改动点①）：file_id 键覆写该文件计数；已 verified 文件
      // 态保留（乱序防御——verified 后不应再有 progress 推进，防御引擎重复帧覆写翻 false）
      const files = { ...(st.recvProgress?.files ?? {}) };
      files[p.file_id] = {
        acked_in_file: p.acked_in_file,
        total_in_file: p.total_in_file,
        verified: files[p.file_id]?.verified ?? false,
      };
      st.set({
        recvProgress: {
          file_id: p.file_id,
          acked_in_file: p.acked_in_file,
          total_in_file: p.total_in_file,
          files_verified: st.recvProgress?.files_verified ?? 0,
          done: false,
          bytes_total: st.recvProgress?.bytes_total ?? 0, // 载荷无字节面：沿用已落档值
          total_bytes_hint: st.recvProgress?.total_bytes_hint ?? 0, // AN-11 T3 先验：沿用已落档值
          files,
        },
      });
      break;
    }
    case "file-verified": {
      // files 面置 verified（三改动点②）：缺位兜底（乱序/首帧即 verified）零分片占位
      const files = { ...(st.recvProgress?.files ?? {}) };
      files[p.file_id] = {
        acked_in_file: files[p.file_id]?.acked_in_file ?? 0,
        total_in_file: files[p.file_id]?.total_in_file ?? 0,
        verified: true,
      };
      st.set({
        recvProgress: {
          file_id: p.file_id,
          acked_in_file: files[p.file_id].acked_in_file,
          total_in_file: files[p.file_id].total_in_file,
          files_verified: (st.recvProgress?.files_verified ?? 0) + 1,
          done: false,
          bytes_total: st.recvProgress?.bytes_total ?? 0, // 载荷无字节面：沿用已落档值
          total_bytes_hint: st.recvProgress?.total_bytes_hint ?? 0, // AN-11 T3 先验：沿用已落档值
          files,
        },
      });
      break;
    }
    case "session-done":
      // 终态（三改动点③）：done 置位 + 终值校正；files 面保留（完成卡每文件行仍可读）
      st.set({
        state: "completed",
        recvProgress: {
          file_id: st.recvProgress?.file_id ?? 0,
          acked_in_file: st.recvProgress?.acked_in_file ?? 0,
          total_in_file: st.recvProgress?.total_in_file ?? 0,
          files_verified: p.files_verified,
          done: true,
          // 接收总字节落档（终审 Fix-4）：SessionCard completed 字节面唯一 recv 源
          bytes_total: p.bytes_total,
          total_bytes_hint: st.recvProgress?.total_bytes_hint ?? 0, // AN-11 T3 先验：沿用已落档值
          files: st.recvProgress?.files ?? {},
        },
      });
      if (isTauri()) {
        void (async () => {
          const sid = useSessionStore.getState().sessionId;
          if (!sid) return;
          try {
            const base = await getServerBase();
            await sessionComplete(base, sid, p.bytes_total);
          } catch (e) {
            diagTrace(
              `[completion] err=${e && typeof e === "object" && "code" in e ? String((e as { code: unknown }).code) : "UNKNOWN"}`,
            );
          }
        })();
      }
      break;
    case "recv-report":
      // 终态载荷（run_recv 返回面）：ok 终值校正对齐 session-done，error 落 failed
      //（G4：error_code 只给变体名，SessionCard 原样直显——send 线同判例）
      if (p.result === "ok") {
        st.set({
          state: "completed",
          lastReason: null,
          lastRetryAfter: null,
          lastLocalNetHint: false,
        }); // 批 0 T2（C-12）+ LAN-02 P1 清除点同点
      } else {
        st.set({ state: "failed", lastReason: p.error_code, lastLocalNetHint: false });
      }
      // K10 会话锚行（终态差分终点；result 取 report 载荷字段）
      diagTrace(`[session] done result=${p.result}`);
      break;
    case "direct-fallback":
      // C8 降级叙事（T4 F，接收线 send 线同构）：prefer 回退发生——lastReason=变体名级
      // reason（CODE_TEXT「直连未达，已回中继」）+ pathType=relay（接收卡 pathText
      // 「中继兜底」徽标）；清除点与 lastReason 既有清除点同步
      st.set({ lastReason: p.reason, pathType: "relay" });
      break;
    case "path-established": {
      // K7→K8 映射逐字（send 线同构臂）：punch_ms→punchMs / fpx_ms→fpxMs /
      // punch_timeouts→punchTimeouts，path/outcome/reason 原名直传，null 原样传 null；
      // 此臂不清任何既有位（S1：本帧先于 session-started 到达，非清除点）
      st.set({
        pathMetrics: {
          path: p.path,
          outcome: p.outcome,
          punchMs: p.punch_ms,
          fpxMs: p.fpx_ms,
          punchTimeouts: p.punch_timeouts,
          reason: p.reason,
        },
      });
      // K10 行（T5 判据 grep "[path]"）：数值或 "-"，reason 非 null 尾随
      diagTrace(
        `[path] path=${p.path} outcome=${p.outcome} punch_ms=${p.punch_ms ?? "-"} fpx_ms=${p.fpx_ms ?? "-"} timeouts=${p.punch_timeouts}` +
          (p.reason !== null ? ` reason=${p.reason}` : ""),
      );
      break;
    }
    default:
      break; // protocol-note：无 store 动作（C-2 F8 表「—」臂）
  }
}

function RecvBridge(): null {
  // recv-event 订阅（F10）：挂载一次，卸载即 unlisten（含 resolve 竞态自弃，SendBridge 同形）
  useEffect(() => {
    if (!isTauri()) return;
    let unlisten: (() => void) | null = null;
    let alive = true;
    void onRecvEvent(onRecvEventPayload).then((u) => {
      if (alive) unlisten = u;
      else u();
    });
    return () => {
      alive = false;
      unlisten?.();
    };
  }, []);
  return null;
}

/* ---- FR-6.15 自动续传桥（RB-02 C5）：presence://status online → 收端自动腿 ----
   复用 invoke.ts onPresenceStatus 包装（SettingsScreen:37 判例——禁裸 listen）；
   mount 时 presenceStatus() 主动补扫一发——封 webview reload 盲区（Rust presence
   已在线时 presenceStart 幂等短路不再 emit，commands.rs:917-919；Onboarding 首跑
   路径 presence.rs:149 online emit 免费覆盖，两通道并集=全启动形态）。
   浏览器/demo 零进（isTauri 闸，RecvBridge 同形态）。 */
function PresenceResumeBridge(): null {
  useEffect(() => {
    if (!isTauri()) return;
    // mount 补扫：reload 场景事件不再来，读内存态一发（恒成功，失败静默）
    void presenceStatus()
      .then((p) => {
        if (p.online) void autoResume.onPresenceOnline();
      })
      .catch(() => {});
    let unlisten: (() => void) | null = null;
    let alive = true;
    void onPresenceStatus((p) => {
      if (p.online) void autoResume.onPresenceOnline();
    }).then((u) => {
      if (alive) unlisten = u;
      else u();
    });
    return () => {
      alive = false;
      unlisten?.();
    };
  }, []);
  return null;
}

/* AN-06 T3（CTR-A3/A4）：通知取消回流桥（Kotlin trigger→JS Channel→壳命令）。
   挂载一次幂等（initFgsBridge 自带 started 闸）；仅移动面注册（isMobile 内判）；
   浏览器/demo 零进（isTauri 闸，同桥形态）。 */
function FgsBridge(): null {
  useEffect(() => {
    if (!isTauri()) return;
    initFgsBridge();
  }, []);
  return null;
}

/* AN-08 T6（C9）：分享落地桥（SEND/SEND_MULTIPLE 双臂→发送清单，shareBridge.ts
   链注释为准）。挂载一次幂等（initShareBridge 自带 started 闸）；闸形同 FgsBridge。 */
function ShareBridge(): null {
  useEffect(() => {
    if (!isTauri()) return;
    initShareBridge();
  }, []);
  return null;
}

/* AN-11 T3：计量切换侦测桥（回调桥优先 mobile/轮询兜底 desktop——meteredGate.ts
   选型注释为准）。全断点常驻（T2 同裁定），挂载一次幂等（initMeteredWatch 自带
   started 闸）；浏览器/demo 零进（isTauri 闸，FgsBridge 同形）。 */
function MeteredSwitchBridge(): null {
  useEffect(() => {
    if (!isTauri()) return;
    initMeteredWatch();
  }, []);
  return null;
}

/* ---- U-R-03 T1（C-2/F2）：密钥轮换暂停桥 ----
   KeyringPauseBridge：Rust 后台循环读不到 TS store（跨语言态），此桥把「会话忙」
   投影到壳内 AtomicBool——incomingRequest≠null（待确认弹窗在案）或 state=="transferring"
   （会话进行中）时暂停自动轮换（FR-3.6b：轮换打断确认/传输 = 密钥换血拒收）；
   浏览器/demo 零进（isTauri 闸）。 */
function KeyringPauseBridge(): null {
  const incomingRequest = useSessionStore((s) => s.incomingRequest);
  const state = useSessionStore((s) => s.state);
  useEffect(() => {
    if (!isTauri()) return;
    const busy = incomingRequest !== null || state === "transferring";
    void invoke("keyring_set_paused", { paused: busy }).catch(() => {
      /* 壳内命令恒成功（纯置位）；catch 仅防未注册态 reject 冒泡 */
    });
  }, [incomingRequest, state]);
  return null;
}

/* PendingFlashBridge（UR-04 T1 用户点名）：pair.request 在案投影到壳内 AtomicBool；
   失焦判定在 Rust（WindowEvent::Focused），桥只供 pending 源——KeyringPauseBridge
   同判例。弹窗本体=AwaitingConsentDialog，系统通知=NotificationBridge，此桥专职闪烁。 */
function PendingFlashBridge(): null {
  const incomingRequest = useSessionStore((s) => s.incomingRequest);
  useEffect(() => {
    if (!isTauri()) return;
    void pendingFlashSet(incomingRequest !== null).catch(() => {
      /* 壳内命令恒成功（纯置位）；catch 仅防未注册态 reject 冒泡 */
    });
  }, [incomingRequest]);
  return null;
}

/* ---- U-R-03 T3（C-4/FR-5.1/FR-5.5）：系统通知桥 ----
   NotificationBridge：pair.request（store.incomingRequest 位）→「{设备名} 请求发送 {n} 个
   文件」；recv-event session-done →「接收完成：{files_verified} 个文件」。权限首启申请
   （isPermissionGranted → requestPermission）。浏览器/demo 零进（isTauri 闸）。
   通知点击聚焦（plan F8 目标）偏差报备：plugin-notification 2.5.0 实文（JS 导出面与
   Rust crate 双核，2026-09-27 核对）无 onNotificationClicked，onAction 仅 mobile——桌面
   点击事件无 API 面，本项不实现、挂 T5 登记批；capabilities 窗口三权限保留（T0 单源面）。 */

// 权限授予态（模块级单窗面：mount 申请一次，incomingRequest 臂共用；store 不可入——
// 通知权限非 UI 态）
let notifyGranted = false;

function NotificationBridge(): null {
  const incomingRequest = useSessionStore((s) => s.incomingRequest);

  // 权限首启申请 + session-done 完成通知订阅（mount 一次；onRecvEvent 多播——RecvBridge
  // 同名订阅并存互不影响）
  useEffect(() => {
    if (!isTauri()) return;
    let alive = true;
    let unlisten: (() => void) | null = null;
    void (async () => {
      let granted = await isPermissionGranted();
      if (!granted) granted = (await requestPermission()) === "granted";
      if (alive) notifyGranted = granted;
    })();
    void onRecvEvent((p) => {
      if (p.type !== "session-done" || !notifyGranted) return;
      sendNotification({ title: "接收完成", body: `已校验 ${p.files_verified} 个文件` });
    }).then((u) => {
      if (alive) unlisten = u;
      else u();
    });
    return () => {
      alive = false;
      unlisten?.();
    };
  }, []);

  // pair.request 到达通知（FR-5.1）：弹窗本体由 AwaitingConsentDialog 承接，此桥只发
  // 通知；name 缺失兜底 device_id（ws.ts 宽容解析可落空串）
  useEffect(() => {
    if (!isTauri() || incomingRequest === null || !notifyGranted) return;
    const name = incomingRequest.sender.name || incomingRequest.sender.device_id;
    sendNotification({
      title: "AeroFold 接收请求",
      body: `${name} 请求发送 ${incomingRequest.files.length} 个文件`,
    });
  }, [incomingRequest]);

  return null;
}

/* ---- WS 常驻桥（2026-09-28 热修）：connectWS 职责上移 App 层 ----
   原唯一调用点 = SendScreen 挂载（发送页）——冷启动进接收端/长驻接收端的用户 TS 侧
   WS 从不连接或随视图切换失养，pair.request 弹窗链零到达；而 presence 在线由 Rust 侧
   独立连接（presence.rs）维持，呈「显示在线却收不到请求」假健康态（双机实证
   2026-09-28）。mount 即连，isTauri 与浏览器都连（弹窗链两侧都需要）；应用生命周期
   常驻、无卸载断开（App 卸载即进程退出，disconnectWS 无调用面）。connectWS 单例
   socket 语义幂等（ws.ts 重入闸），重复挂载/重连竞态零副作用。 */
function WsBridge(): null {
  useEffect(() => {
    // 十一段诊断埋点：桥挂载时刻留痕（弹窗链第一环——mount 缺席 = 后续全链不可达）
    diagTrace("[bridge] ws bridge mount");
    void connectWS();
  }, []);
  return null;
}

function PresenceAutoStart(): null {
  useEffect(() => {
    // FI-1（GUI 验收）：presence_start 唯一调用点原在 Onboarding 连接流；UI-03 首启
    // 持久化后重启路径无人调用 → presence 恒离线、header/侧栏「未连接服务器」与实际
    // 连接状态不符。启动自愈：身份在档即补启（基址=生效链单源 override>env>常量，
    // 持久化面=server_override，commands.rs get_server_base 恒非空）——presence_start
    // 同 server 幂等短路（任务活才短路，死任务重入自愈），Onboarding 重连异 server
    // 仍由其换连接，语义零改。
    if (!isTauri()) return;
    void (async () => {
      try {
        const [base, deviceId] = await Promise.all([getServerBase(), deviceIdGet()]);
        if (!base || !deviceId) return;
        await presenceStart(base);
      } catch {
        /* 未注册（IDENTITY_MISSING）/未配置：引导层首跑路径承接，此处零噪声 */
      }
    })();
  }, []);
  return null;
}

export default function App() {
  const end = useAppStore((s) => s.end);
  const view = useAppStore((s) => s.view);
  const setEnd = useAppStore((s) => s.setEnd);
  const setView = useAppStore((s) => s.setView);

  const nav = ENDS[end].nav;

  /* 首启仅弹一次：持久化键缺失（从未关闭过引导层）才初值 true。关闭路径统一落键
     （下方 closeOnboarding）：均汇 onClose（稍后再说/Esc/遮罩点击——后两者经
     Radix onOpenChange 漏斗）与 onPick（连接成功）两类；header 重开按钮再关时
     重复写同值，幂等无害。裸用 localStorage 同 rest.ts 键先例，无 try/catch 包裹。 */
  const [obOpen, setObOpen] = useState(() => !localStorage.getItem("aerofold.onboarding.v1"));
  const closeOnboarding = () => {
    localStorage.setItem("aerofold.onboarding.v1", "1");
    setObOpen(false);
  };

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      /* UI-14 守卫：引导层开启期数字键静默（遮罩下底层视图不可操作）；obOpen 必须随行
         入 deps——closeOnboarding 只 setObOpen(false)，漏补则闭包滞留旧值、关窗后
         1-5 永久静默（eslint 无 react-hooks 插件不报，人工锚核对兜底） */
      if (obOpen) return;
      /* 数字键 1-5 切视图为 React 侧新增（hifi 无键盘导航）；输入焦点与修饰键组合
         必须放行，否则在密钥/路径输入框里敲数字会整页切走（2026-09-25 实证 bug） */
      if (e.ctrlKey || e.metaKey || e.altKey) return;
      const t = e.target as HTMLElement | null;
      if (
        t &&
        (t.tagName === "INPUT" ||
          t.tagName === "TEXTAREA" ||
          t.tagName === "SELECT" ||
          t.isContentEditable)
      )
        return;
      const hit = nav[Number(e.key) - 1];
      if (hit) setView(hit.id);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [nav, setView, obOpen]);

  return (
    <div>
      {/* T3 触发闸 + send-event 桥 + recv-event 桥 + 自动续传桥 + 密钥轮换暂停桥 +
          系统通知桥 + 托盘闪烁桥 + WS 常驻桥 + 计量切换侦测桥（顶层常驻，无渲染输出；
          AN-11 T2/T3 计量确认窗本体 = MeteredPromptDialog，AwaitingConsentDialog 同位承接口） */}
      <SendBridge />
      <RecvBridge />
      <PresenceResumeBridge />
      <FgsBridge />
      <ShareBridge />
      <MeteredSwitchBridge />
      <KeyringPauseBridge />
      <PendingFlashBridge />
      <NotificationBridge />
      {/* U-R-03 漏挂（2026-09-29 真人验收实证）：弹窗本体承接口头注在（:446「此桥只发通知」）但组件从未入树——incomingRequest 就位而窗不现。diag 日志 [dialog] 无反应行即此因 */}
      <AwaitingConsentDialog />
      {/* AN-11 T2/T3：计量确认窗（FR-11.12 前后半弹窗承接口——ConfirmDialog 既有件） */}
      <MeteredPromptDialog />
      <WsBridge />
      <PresenceAutoStart />
      <header className="af-header">
        <div className="af-wordmark">AeroFold</div>
        <nav className="af-endtabs" aria-label="端切换">
          <button
            data-end="sender"
            onClick={() => setEnd("sender")}
            aria-current={end === "sender" ? "page" : undefined}
            className={`af-endtab ${end === "sender" ? "af-endtab-on" : ""}`}
          >
            发送端
          </button>
          <button
            data-end="receiver"
            onClick={() => setEnd("receiver")}
            aria-current={end === "receiver" ? "page" : undefined}
            className={`af-endtab ${end === "receiver" ? "af-endtab-on" : ""}`}
          >
            接收端
          </button>
        </nav>
        {/* presence 指示（U-C-01 T9/C-11 最小视觉）：消费 presence://status；
            非 Tauri 环境（浏览器 dev/demo）恒离线渲染，demo 路径零改动 */}
        <PresenceIndicator />
        <div className="af-wfnote">
          <button
            className="af-btn af-btn-sm af-btn-ghost"
            style={{ color: "var(--color-text-inverse)" }}
            onClick={() => setObOpen(true)}
          >
            回看首次引导
          </button>
        </div>
      </header>
      {/* UI-01 UI-5 断线横幅：header 下沿通栏插点（af-header 为 64px 定高 flex 条，横幅
          作 flex 项会挤压 wordmark/nav/presence 行；贴 header 下沿 = PresenceIndicator
          同区页头可见化，断线即整幅现身） */}
      <ConnectionBanner />

      <div className="af-page">
        <div className="af-shell">
          <aside className="af-side">
            <div className="af-side-title">{ENDS[end].sideTitle}</div>
            {nav.map((n) => (
              <button
                key={n.id}
                data-view={n.id}
                onClick={() => setView(n.id)}
                aria-current={view === n.id ? "page" : undefined}
                className={`af-side-item ${view === n.id ? "af-side-item-on" : ""}`}
              >
                {n.label}
                <span className="af-side-cap">{n.cap}</span>
              </button>
            ))}
            <div className="af-side-info">
              <SideInfo end={end} />
            </div>
          </aside>

          <main className="af-main">
            {(() => {
              const Screen = SCREENS[view];
              return <Screen />;
            })()}
          </main>
        </div>
      </div>

      {/* AN-08 T2（C6）：移动底导航——af-main 外侧底层，isTauri 与浏览器同渲染（断点控显：
          >720px 由 app.css 721 块 display:none 隐藏，无平台门控） */}
      <MobileBottomNav />

      <Onboarding
        open={obOpen}
        onClose={closeOnboarding}
        onPick={(role) => {
          setEnd(role);
          closeOnboarding();
        }}
      />
    </div>
  );
}
