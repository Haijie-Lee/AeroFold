/* FR-6.15 自动续传编排模块（RB-02 C5）：收端 presence online 自动腿 + 发端
   resume.state 自动腿。防重入态全模块级（store 零新字段——resumeHint 复用既有位）：
   resuming 闸 + sendAttempts 60s 抑制窗 + 扫描互斥锁。

   S3 时序注记（plan §2 D）：S3 逐文件串行 → N 个 resume.state 事件错峰到达——
   resuming 闸吞后续、idle 闸兜底。纯 idle 闸不够：sendStatus 在册晚于 start_send
   内建连成功（send_engine.rs:477 insert 在 connect 之后），闸窗有 1-3s 漏窗，错峰
   事件会落「idle 闸已过、sendStart 未在册」窗口并发双起跑（F1）——故发端腿的
   resuming.add 必须在任何 await 之前同步落。发端可能先于收端 answerStart 起跑：
   引擎建连重试 3-5 次覆盖该窗口（e2e-three-network-matrix.md :174 判例），零新增等待。

   A17 沿用：编排禁写 store.relayOffer（防 SendBridge 触发闸竞态双起跑）。
   G3/G4：日志只记 sid %.8s 与 CmdError.code（message 可含路径，禁取）。 */
import {
  answerStart,
  diagTrace,
  fetchRelayOffer,
  getServerBase,
  getSettings,
  isTauri,
  pendingRecvList,
  resumeState,
  sendSessionPaths,
  sendStart,
  sendStatus,
  toCmdError,
  type PendingRecvFile,
} from "./api/invoke";
import { gateMeteredSend } from "./meteredGate";
import { useSessionStore } from "../state/store";

/** 双腿共用判重闸（键=session_id；同一会话对本机只有一个角色，键空间不相交）。 */
const resuming = new Set<string>();

/** 发端自动起跑失败记录（session_id → 上次失败毫秒 ts）：60s 抑制窗防自旋。 */
const sendAttempts = new Map<string, number>();

/** 固定抑制窗（plan F9 登记：brief「新 resume.state 到达重置该窗」采固定窗读法——
    窗内事件全吞，防自旋最稳；手动「继续发送」不受限）。 */
const RETRY_SUPPRESS_MS = 60_000;

/** 收端扫描互斥锁：presence online 事件可连发（心跳抖动/mount 补扫+事件并发），
    重入即退——扫描本体逐会话串行，禁并发双扫。 */
let scanning = false;

/* ---- 收端腿（plan §2 F 抽取件先立，两调用方共用）---- */

/** 单会话接收续传核心（RB-02 F6 契约钉死）：入参 camelCase 归一（调用方映射
    PendingRecvFile → ResumeStateFileIn）；行为 = InboxScreen onResume 的
    「resumeState→fetchRelayOffer→answerStart」链逐字搬迁。错误契约 = reject 带
    原 CmdError，**核心内不 catch**——InboxScreen 调用方 catch 落 rowTip 原文
    （组件态零语义变化），autoResume 收端腿 catch 落 diagTrace 续下一台。 */
export async function resumeOneRecv(input: {
  sessionId: string;
  files: PendingRecvFile[];
}): Promise<void> {
  const base = await getServerBase();
  await resumeState(
    input.sessionId,
    input.files.map((f) => ({
      file_id: f.fileId,
      name: f.name,
      size: f.size,
      contiguous_offset: f.contiguousOffset,
      bitmap_ranges: f.bitmapRanges,
      verified_ok: f.verifiedOk,
    })),
  );
  const offer = await fetchRelayOffer(base, input.sessionId);
  // T4 F（C2 表）：strict/prefer_direct 双键同读透传（App.tsx 触发闸同链形态）
  const { strict_direct: strict, prefer_direct } = await getSettings();
  // sessionId 先落：SessionCard 挂载判据（AwaitingConsentDialog 同款时序）
  useSessionStore.getState().set({ sessionId: input.sessionId });
  await answerStart({
    session_id: input.sessionId,
    ticket: offer.ticket,
    relay_urls: offer.relay_urls,
    sid: offer.sid,
    // offer 载荷缺 rate_hint 时宽容解析落 0：0 视为未设 → null（引擎默认）
    rate_hint: offer.rate_hint > 0 ? offer.rate_hint : null,
    strict,
    prefer_direct,
    stun_servers: offer.stun_servers,
  });
}

/** 收端自动腿（PresenceResumeBridge 调）：presence online → 扫 pendingRecvList
    逐会话串行续传。全程 fire-and-forget；判重归属：本端 transferring 同会话拒绝
    的 store 层判重留 InboxScreen 不进核心（F6 记档）——自动腿由 recv_answer.rs
    运行表（:359-365）兜底。 */
export async function onPresenceOnline(): Promise<void> {
  if (!isTauri()) return;
  if (!(await getSettings()).auto_resume) return;
  if (scanning) return;
  scanning = true;
  try {
    const sessions = await pendingRecvList();
    if (sessions.length === 0) return;
    // 首会话起跑前写一次横幅（N 台 = 本次扫描待续收数；细节结果走 diagTrace）
    useSessionStore.getState().set({ resumeHint: `自动续传中（${sessions.length} 台）` });
    for (const s of sessions) {
      if (resuming.has(s.sessionId)) continue;
      resuming.add(s.sessionId);
      try {
        await resumeOneRecv({ sessionId: s.sessionId, files: s.files });
      } catch (err) {
        // 败一记一续下一台：单会话失败不堵后续（sid %.8s + code，G3/G4）
        diagTrace(`[auto-resume] recv ${s.sessionId.slice(0, 8)} err=${toCmdError(err).code}`);
      } finally {
        resuming.delete(s.sessionId);
      }
    }
  } catch {
    // pendingRecvList 失败静默收口：自动腿 fire-and-forget，禁冒泡（手动入口兜底）
  } finally {
    scanning = false;
  }
}

/* ---- 发端腿（C5，ws.ts resume.state 臂调）---- */

/** 发端自动腿：resume.state 到达 → 自动 sendStart（引擎级自愈的兜底腿）。闸序见
    模块头 S3 注记：isTauri / resuming / 抑制窗三闸同步判完即 resuming.add——
    **add 在首个 await 之前**（F1 核心），auto_resume 读档移入异步体内（off 时
    add/delete 一循环零副作用，语义与「首闸即退」等价）。 */
export function onResumeState(sessionId: string): void {
  if (!isTauri()) return;
  if (resuming.has(sessionId)) return;
  const lastAttempt = sendAttempts.get(sessionId);
  if (lastAttempt !== undefined && Date.now() - lastAttempt < RETRY_SUPPRESS_MS) {
    return;
  }
  resuming.add(sessionId);
  void (async () => {
    try {
      if (!(await getSettings()).auto_resume) return;
      const paths = await sendSessionPaths(sessionId);
      if (paths === null || paths.length === 0) return; // 无档=无续传物理基础
      const status = await sendStatus(sessionId);
      // 引擎在跑=引擎级自愈中，禁双跑（plan §5：ack 退避窗内旧引擎仍在重试）
      if (status !== "idle") return;
      const base = await getServerBase();
      const offer = await fetchRelayOffer(base, sessionId);
      // T4 F（C2 表）：strict/prefer_direct 双键同读透传（resumeOneRecv 收端腿同链形态）
      const { strict_direct: strict, prefer_direct } = await getSettings();
      // AN-11 审查 R1 修（FR-9.16）：自动腿与手动腿同闸——否则「计量网手动拒绝→
      // resume.state 到达→无闸自动起跑」= 用户刚拒绝的传输自动复活。无字节先验
      // （paths 档无 size 面）→ null 诚实文案；取消=暂缓（下个 resume.state 再问，
      // R25 禁会话级豁免——反复确认即 SRS 处方）。
      if (!(await gateMeteredSend(null))) return;
      await sendStart({
        session_id: sessionId,
        ticket: offer.ticket,
        relay_urls: offer.relay_urls,
        sid: offer.sid,
        rate_hint: offer.rate_hint > 0 ? offer.rate_hint : null,
        file_paths: paths,
        strict,
        prefer_direct,
        stun_servers: offer.stun_servers,
      });
      sendAttempts.delete(sessionId); // 成功清抑制窗
      useSessionStore.getState().set({ resumeHint: "自动续传已起跑" });
    } catch (err) {
      // T1-T2 审查 MEDIUM-2 修：SourceLost 与他败同走 60s 抑制窗**可自愈**（撤死端集
      // ——桌面源暂时不可及〔未挂载盘/网络共享〕恢复后续传必须自动回归；GC-A7「标不可
      // 续传」面收在手动入口 SenderHistoryScreen，自动腿只给提示）
      sendAttempts.set(sessionId, Date.now()); // 失败记窗（60s 防自旋）
      const e = toCmdError(err);
      // G4：只取 code 不取 message（message 可内嵌绝对路径）
      useSessionStore.getState().set({
        resumeHint:
          e.code === "SourceLost"
            ? "自动续传失败：源文件缺失，请到发送页重新选择"
            : `自动续传失败：${e.code}`,
      });
    } finally {
      resuming.delete(sessionId);
    }
  })();
}
