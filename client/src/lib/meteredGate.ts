/* AN-11 T2/T3（FR-11.12 前后半）：计量网络确认闸（同一闸函数 + 切换侦测，全断点）。
   链：invoke("network_cost_hint")（Android=ConnectivityManager 代理/Windows=FFI 真
   值，降级恒 (true,true)）→ 谓词 → ConfirmDialog 既有件（MeteredPromptDialog 承接）。
   谓词钉死（裁定 R1-F5/S-1）：(metered=true) → 弹（含 known=false 未知态——checkup
   「降级恒确认」哲学同源，禁 unknown 直通）；(metered=false, known=true) → 直通。
   切换侦测（T3，裁定 R1-F11 统一形）：回调桥优先（mobile）/轮询兜底（desktop），
   只消费 unmetered→metered 臂；弹「继续传输/取消传输」双钮——不暂停在飞传输（引擎
   双侧均无 pause 语义，禁调 me_set_receiving_paused 冒充——KI 登记面），取消走既有
   cancel 流。R25：确认语义单次（文案含「仅本次」）。G4：弹窗只进字节数，零路径零名。 */
import { Channel, invoke } from "@tauri-apps/api/core";
import { create } from "zustand";
import {
  answerCancel,
  isMobile,
  isTauri,
  networkCostHint,
  sendCancel,
  type CostHint,
} from "./api/invoke";
import { formatBytes } from "./format";
import { useSessionStore } from "../state/store";

/* ---- 弹窗态（单例窗：Radix ConfirmDialog 受控四件套，promise 裁决） ---- */

interface MeteredPromptState {
  open: boolean;
  title: string;
  description: string;
  confirmLabel: string;
  cancelLabel: string;
  resolve: ((ok: boolean) => void) | null;
  set: (patch: Partial<Omit<MeteredPromptState, "set">>) => void;
}

// zustand 外置 store（useSessionStore 同形）：Host 组件订阅渲染，闸函数只投递态
export const useMeteredPrompt = create<MeteredPromptState>((set) => ({
  open: false,
  title: "",
  description: "",
  confirmLabel: "",
  cancelLabel: "",
  resolve: null,
  set: (patch) => set(patch),
}));

export interface MeteredPromptOptions {
  title: string;
  description: string;
  confirmLabel: string;
  cancelLabel: string;
}

/** 弹窗即 promise：确认 resolve(true)/取消或关窗 resolve(false)。既有未决窗先裁决
    false（新决策点取代旧窗，旧 promise 不悬挂——SendBridge startingSends 竞态同族）。 */
export function confirmMetered(opts: MeteredPromptOptions): Promise<boolean> {
  return new Promise<boolean>((resolve) => {
    useMeteredPrompt.getState().resolve?.(false);
    useMeteredPrompt.getState().set({ ...opts, open: true, resolve });
  });
}

/** Host 关窗收口（MeteredPromptDialog 消费）：先落态再裁决，防 resolve 闭包重入。 */
export function settleMeteredPrompt(ok: boolean): void {
  const { resolve } = useMeteredPrompt.getState();
  useMeteredPrompt.getState().set({ open: false, resolve: null });
  resolve?.(ok);
}

/* ---- T2：发送前计量闸（App.tsx SendBridge + SessionCard 续传双调用点同款） ---- */

/** 谓词单源：直通当且仅当 (metered=false, known=true)——其余组合（metered/未知/
    探测失败）一律弹（降级恒确认，S-1 修正锚）。 */
export function shouldGateMetered(hint: CostHint): boolean {
  return hint.metered || !hint.known;
}

/** 发送闸：返回 true=放行（直通或用户确认「仅本次」），false=用户取消（中止不发）。
    estimatedBytes=null=无字节先验源（自动续传腿只有 paths 档）——文案改「未知」诚实
    面，禁伪造 0（G 纪律禁伪造同源）。审查 R1 修：四调用点同此一闸（App.tsx
    SendBridge/SessionCard 续传/SenderHistoryScreen 历史/autoResume 自动腿）。 */
export async function gateMeteredSend(estimatedBytes: number | null): Promise<boolean> {
  let hint: CostHint;
  try {
    hint = await networkCostHint();
  } catch {
    // 命令面恒成功（降级在值域内表达）——reject 只可能壳异常：fail-closed 弹窗
    //（禁静默直通，G 纪律「禁静默降级」）
    hint = { metered: true, known: false };
  }
  if (!shouldGateMetered(hint)) return true;
  const est =
    estimatedBytes !== null
      ? `本次发送预估流量 ≈ ${formatBytes(estimatedBytes)}`
      : "本次发送预估流量未知（按会话剩余清单计）";
  return confirmMetered({
    title: "计量网络传输确认",
    description: `当前网络按流量计费。${est}；确认仅对本次生效。`,
    confirmLabel: "继续发送（仅本次）",
    cancelLabel: "暂不发送",
  });
}

/* ---- T3：传输中计量切换（回调桥优先/轮询兜底；确认=继续，取消=既有 cancel 流） ---- */

const POLL_INTERVAL_MS = 10_000;

let started = false;
// 上次计量观测（null=未观测）：只消费 false→true 臂（首观测不触发——冷启在计量网
// 络上不弹，发送闸已覆盖起跑面）
let lastObserved: boolean | null = null;

/** 挂载一次幂等（initFgsBridge 同形）：mobile=registerDefaultNetworkCallback 回调桥
    （Kotlin watchNetworkMetered→trigger→Channel）；desktop=轮询兜底（Windows FFI 真
    值探测面，10s 间隔——传输周期内探测，裁定「执行时实读选型」落定形）。 */
export function initMeteredWatch(): void {
  if (started || !isTauri()) return;
  started = true;
  void (async () => {
    if (!(await isMobile())) {
      window.setInterval(() => {
        void (async () => {
          try {
            const hint = await networkCostHint();
            // 未知态不入观测链（探测面异常不该伪造切换事件；下次已知观测照常比对）
            if (hint.known) onMeteredObservation(hint.metered);
          } catch {
            /* 轮询失败静默（EventBridge 吞失败纪律——禁在传输链上造新错误面） */
          }
        })();
      }, POLL_INTERVAL_MS);
      return;
    }
    const ch = new Channel<{ metered: boolean }>();
    ch.onmessage = (msg) => onMeteredObservation(msg.metered === true);
    // app 自有命令代理（免 ACL——fgs_cancel_listen T7② 同判）；Kotlin 侧注册幂等
    await invoke("network_metered_listen", { channel: ch });
  })().catch(() => {
    started = false; // 允许下一次挂载重试（注册失败不锁死）
  });
}

/** 计量观测入流（回调桥/轮询双源汇点）：unmetered→metered 且会话在飞才弹。 */
function onMeteredObservation(metered: boolean): void {
  const prev = lastObserved;
  lastObserved = metered;
  if (!metered || prev !== false) return;
  const st = useSessionStore.getState();
  // 在飞判据=transferring（paused 无流量——续传面走 T2 闸；无会话不弹）
  if (st.state !== "transferring" || st.sessionId === null) return;
  const remain = remainingBytes(st);
  void confirmMetered({
    title: "已切换至计量网络",
    description: `传输进行中检测到网络切换为按流量计费${
      remain !== null ? `，预估剩余流量 ≈ ${formatBytes(remain)}` : ""
    }。继续传输将在计量网络下继续消耗流量。`,
    // 双钮语义（裁定 R1-F4/R1-F11 统一形）：确认=传输不中断（关窗即继续）；
    // 取消=走既有 cancel 流。危险钮=取消传输（SessionCard 二次确认弹窗同位形）
    confirmLabel: "取消传输",
    cancelLabel: "继续传输",
  }).then((cancel) => {
    if (!cancel) return; // 继续传输：零动作（不暂停——在飞 pause 语义双侧不存在，KI）
    const cur = useSessionStore.getState();
    if (cur.sessionId === null) return;
    // 方向判据（审查 R2 修）：recvProgress 残留 non-null 贯穿 send 会话（recv 完成后
    // 也不清位——App.tsx session-done 保留对象），裸 `!== null` 会把发送在飞误入
    // answerCancel（false 被 catch 吞=假取消）。done=false 才是在飞接收判据。
    // 对照：SessionCard:248 同款裸真值判据=先在项（gate 件记对照，不随本批修）。
    if (cur.recvProgress !== null && !cur.recvProgress.done) {
      void answerCancel(cur.sessionId).catch(() => {});
    } else {
      void sendCancel(cur.sessionId).catch(() => {});
    }
  });
}

/** 剩余流量估算（弹窗文案面；近似口径沿 App.tsx 分片占比折算判例，禁伪造精确值）：
    send 线 = total-sent（progress 帧差）；recv 线 = total_bytes_hint × 剩余分片占比
    （recv 载荷无字节面）。无源返回 null（文案省略字节面——禁 0 伪造）。 */
function remainingBytes(st: ReturnType<typeof useSessionStore.getState>): number | null {
  if (st.recvProgress !== null) {
    let acked = 0;
    let total = 0;
    for (const f of Object.values(st.recvProgress.files)) {
      acked += f.acked_in_file;
      total += f.total_in_file;
    }
    if (st.recvProgress.total_bytes_hint > 0 && total > 0) {
      return Math.max(0, Math.round(st.recvProgress.total_bytes_hint * (1 - acked / total)));
    }
    return null;
  }
  if (st.progress.total_bytes > 0) {
    return Math.max(0, st.progress.total_bytes - st.progress.bytes_sent);
  }
  return null;
}
