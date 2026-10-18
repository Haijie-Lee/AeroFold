import * as Dialog from "@radix-ui/react-dialog";
import { useEffect, useState } from "react";
import { useSessionStore, type RelayOffer } from "../../state/store";
import { postConsent, type ConsentDecision } from "../../lib/api/rest";
import {
  answerStart,
  fetchRelayOffer,
  getServerBase,
  getSettings,
  sessionAccept,
  sessionReject,
  diagTrace,
} from "../../lib/api/invoke";
import { formatBytes, maskSids } from "../../lib/format";
// KI-063②：offerError 码面过 CODE_TEXT 中文映射（copy.ts 集中单源）
import { codeText } from "../../lib/copy";

/* 同意弹窗 — Radix 受控，双开窗路径：
   mock 路径 = state==awaiting_consent（fallback.verdict below_floor 推入）+ MOCK 闸，
   内容三要素：relay_region + measured_mbps + 预计耗时 + 服务端带宽占用声明；三
   data-demo 按钮为 demo 录证专用（demoRun.ts 定位消费），保留。
   真路径（U-R-02 T3，C-4/F1 重钉）= store.incomingRequest 非空（真服务端 pair.request
   推入）即弹窗——不再等 offer：offer 只在 accept 成功后双推，弹窗若以 offer 为开窗
   源则 accept 只能发自弹窗 = 生产死链（plan §9-0 F1）。文案用 incomingRequest 载荷
   （sender 三元组/IP/文件清单/总大小，SRS :2112）。accept 链：sessionAccept（壳内
   invoke——2026-09-28 hotfix 十段：原 rest.ts acceptSession/rejectSession/
   getRelayOffer apiFetch 在壳内跨源确定性必挂（U-C-01 T9 判例），真路径=纯壳内面，
   WS 鉴权帧修复后弹窗复活即必踩，同批清场）→ 等 guest offer（store.relayOffer 轮询
   + deadline 尽 invoke fetch_relay_offer 兜底）→
   answerStart（recvRoot Rust 侧派生，前端零路径面）；offer 等待/answer 失败 →
   错误提示不清弹窗可重试。mock 线恒不发 pair.request，零回归。
   Radix onOpenChange(false)（Esc/遮罩）：mock 路径 = cancel；真路径 = 关即弃请求清
   incomingRequest 位（请求链必须可关；pending 期间关窗忽略——链进行中禁弃）。
   台账（T8b）：mock 判定形态 = 显式 dev 开关 import.meta.env.DEV（vite dev 才有
   /__mock 控制面可打，checklist §2-2；生产构建下 postConsent 分支整体不可达）。 */

// reject body 的 reason 契约 §3.6 必填 ≤256；无 reason 采集面，取简固定文案
const REJECT_REASON = "declined by receiver";

// 409 死锁闸（U-R-02 终审 Fix-1）：server accept 一次性迁移非幂等（sessions.go 非
// pending 再 accept → 409 SESSION_STATE_CONFLICT），链失败（如 offer 15s 超时）后重试
// 若重复 POST accept 必吃 409 死锁。req 级 acceptedDone：已 accept 的 session 重试跳过
// accept 直入 offer 等待——409=已 accepted（本端或前次成功），继续 offer 链。
const acceptedDone = new Set<string>();

// guest offer 等待窗（任务钉：15s 超时）与轮询步长；窗尽走 GET relay-offer 兜底
const OFFER_WAIT_MS = 15_000;
const OFFER_POLL_MS = 200;

const overlayStyle: React.CSSProperties = {
  position: "fixed",
  inset: 0,
  background: "rgba(0, 0, 0, 0.45)",
};

const contentStyle: React.CSSProperties = {
  position: "fixed",
  top: "50%",
  left: "50%",
  transform: "translate(-50%, -50%)",
  width: "min(520px, calc(100vw - 48px))",
  background: "var(--color-bg-surface)",
  border: "1px solid var(--color-border)",
  borderRadius: "8px",
  padding: "var(--space-24) var(--space-28)",
  color: "var(--color-text-primary)",
};

const btnRow: React.CSSProperties = {
  display: "flex",
  gap: "var(--space-12)",
  marginTop: "var(--space-22)",
  justifyContent: "flex-end",
};

/* guest offer 到达等待（C-4/F1 重钉）：accept 后 server 双推 connect.session_offer
   （ws.ts 写 store.relayOffer），按 session_id+role 双匹配轮询消费；deadline 尽做
   GET relay-offer 兜底（server 确定性重取面——晚建连/推送丢达同形重铸；
   十段起走壳内 invoke fetch_relay_offer——本函数只在真路径可达=纯壳内面），
   仍败则 reject 归 offerError（弹窗保持可重试）。 */
async function waitForGuestOffer(sessionId: string): Promise<RelayOffer> {
  const deadline = Date.now() + OFFER_WAIT_MS;
  for (;;) {
    const offer = useSessionStore.getState().relayOffer;
    if (offer && offer.role === "guest" && offer.session_id === sessionId) return offer;
    if (Date.now() >= deadline) break;
    await new Promise((r) => setTimeout(r, OFFER_POLL_MS));
  }
  // FI-6（GUI 验收）：原兜底为 deadline 后单发 fetch——撞瞬态错（推送晚到/建连竞态）
  // 即整链 INTERNAL_ERROR、二击才过。改短窗重试（OFFER_WAIT_MS/2），终局码照抛不吞。
  const fallbackDeadline = Date.now() + OFFER_WAIT_MS / 2;
  for (;;) {
    try {
      const base = await getServerBase();
      return await fetchRelayOffer(base, sessionId);
    } catch (e) {
      const code =
        typeof e === "object" && e !== null && "code" in e
          ? String((e as { code: unknown }).code)
          : "";
      diagTrace(`[accept] offer fallback err code=${code}`);
      if (code === "KEY_INVALID" || code === "SESSION_NOT_FOUND") throw e;
      if (Date.now() >= fallbackDeadline) throw e;
      await new Promise((r) => setTimeout(r, OFFER_POLL_MS));
    }
  }
}

export default function AwaitingConsentDialog() {
  const state = useSessionStore((s) => s.state);
  const awaiting = useSessionStore((s) => s.awaiting);
  const sessionId = useSessionStore((s) => s.sessionId);
  const totalBytes = useSessionStore((s) => s.progress.total_bytes);
  const incomingRequest = useSessionStore((s) => s.incomingRequest);

  // mock 路径加 incomingRequest===null 守卫：真/mock 开窗源互斥，防两套按钮同屏
  const mockOpen =
    import.meta.env.DEV &&
    state === "awaiting_consent" &&
    awaiting !== null &&
    incomingRequest === null;
  // 角色表（P1 终审，钉点 1/2，另一处在 App.tsx SendBridge 触发闸）：host = 发送端
  // 自动跑（SendBridge 起跑发送）/ guest = 弹窗（本组件，接收端 UI）。开窗源 =
  // incomingRequest（F1 重钉）；guest offer 到位后不再驱动开窗（本组件 accept 链内消费）
  const realOpen = incomingRequest !== null;

  // 十一段诊断埋点：开窗位变化打点（realOpen 判定的数据源观测——弹窗不弹时先看本行
  // 是否缺席）；sid 只取前 8（G4 短标识面），null = 位清（关窗/拒绝/链完成）
  useEffect(() => {
    diagTrace(
      `[dialog] incomingRequest=${
        incomingRequest ? incomingRequest.session_id.slice(0, 8) : "null"
      } realOpen=${realOpen}`,
    );
  }, [incomingRequest, realOpen]);
  const open = mockOpen || realOpen;
  const etaSec =
    awaiting && awaiting.measured_mbps > 0
      ? (totalBytes * 8) / (awaiting.measured_mbps * 1_000_000)
      : 0;

  const decide = (decision: ConsentDecision) => {
    if (sessionId) void postConsent(sessionId, decision);
  };

  // 真路径按钮状态：pending = accept/reject 或其后的 offer 等待/answerStart 链进行中
  //（双击防抖）；offerError = accept 链失败提示（不清弹窗可重试——任务钉 15s 超时语义）；
  // rejectErr = reject REST 失败提示（UI-8：失败留窗可重试，同 offerError 不清弹窗语义）
  const [pending, setPending] = useState(false);
  const [offerError, setOfferError] = useState<string | null>(null);
  // KI-059③：accept 链自动重试进行时提示（独立于 offerError——offerError 契约恒为
  // 错误码过 codeText 映射，等待文案混入会被终败行包壳错显；同锚区域互斥展示）
  const [retryNote, setRetryNote] = useState<string | null>(null);
  const [rejectErr, setRejectErr] = useState<string | null>(null);
  const decideReal = (accept: boolean) => {
    const req = incomingRequest;
    if (!req || pending) return;
    setPending(true);
    setOfferError(null);
    setRetryNote(null);
    // 新一次决定开始即清上次 reject 错：成功路径关窗是程序化清位不经 onOpenChange，
    // 只靠关窗清则「失败→重试成功→下一请求」仍带旧错上屏（T2 Minor 同族残留）
    setRejectErr(null);
    void (async () => {
      // 基址一次现取（壳内单源 get_server_base）；reject/accept 两腿同击共用
      const base = await getServerBase();
      if (!accept) {
        // reject 分支（UI-8 重钉，原无条件清位 = 失败也关窗静默丢请求）：失败留窗可重试
        try {
          await sessionReject(base, req.session_id, REJECT_REASON);
          // 成功路径才清位关弹窗（仿 accept 臂「全链成功尾清位」形态）；失败在 await
          // 处抛出即跳 catch 永不达本行——失败路径结构性不可达任一清位
          useSessionStore.getState().set({ incomingRequest: null });
        } catch (err) {
          console.error("[aerofold-consent] session reject 失败：", err);
          // U3 同 accept 臂 offerError 转换形态：禁 err.message/String(e) 直显（报错
          // 可含 session_id URL 路径/本机路径）——只取 err.code 短码，无 code 落
          // INTERNAL_ERROR 兜底，原文只进 console 不上屏
          setRejectErr(
            typeof err === "object" && err !== null && "code" in err
              ? String((err as { code: unknown }).code)
              : "INTERNAL_ERROR",
          );
          // 不清 incomingRequest：弹窗保持，用户可重试拒绝
        }
        // 失败/成功两臂都复位 pending：留窗重试的另一半——按钮必须回可点（防卡死）
        setPending(false);
        return;
      }
      // FI-6 终修（2026-10-03 实测 msg=relay connect failed … SESSION_EXPIRED）：
      // host/guest 双腿竞速下 guest 首连可落进 host 已关的中继会话窗（sessionAccept
      // 有 Fix-1 闸不重复 POST；answer_start 防重入仅在成功连接后占册，失败路径零
      // 残留）——SESSION_EXPIRED/RELAY_CONNECT_FAILED 按码判自动重试至多 4 发
      //（2/3/5s 节奏，见下重试条件），4 发尽/其余码首轮即上屏。
      for (let attempt = 1; ; attempt++) {
        try {
          // 已 accept 过（本组件前次链尝试）不重复 POST：重试直入 offer 等待（Fix-1 闸）
          if (!acceptedDone.has(req.session_id)) {
            await sessionAccept(base, req.session_id);
            acceptedDone.add(req.session_id);
          }
          // offer 到达后起跑接收应答（strict/prefer_direct 读壳内持久化双键；recvRoot
          // Rust 派生零传参）
          const offer = await waitForGuestOffer(req.session_id);
          const { strict_direct: strict, prefer_direct } = await getSettings();
          // sessionId 先落：SessionCard 挂载判据（recv session-started 才置 transferring）
          useSessionStore.getState().set({ sessionId: req.session_id });
          // K8（S1 裁定）：accept→answerStart 发起触发位清 pathMetrics（上会话完成卡
          // 信息行保留至此；session-started 臂禁清——帧恒先于 session-started 到达）
          useSessionStore.getState().set({ pathMetrics: null });
          await answerStart({
            session_id: offer.session_id,
            ticket: offer.ticket,
            relay_urls: offer.relay_urls,
            sid: offer.sid,
            // offer 载荷缺 rate_hint 时 ws.ts 宽容解析落 0：0 视为未设 → null（引擎默认）
            rate_hint: offer.rate_hint > 0 ? offer.rate_hint : null,
            strict,
            prefer_direct,
            stun_servers: offer.stun_servers,
          });
          // 全链成功才清位关弹窗（失败路径位残留 = 不可关弹窗回归的反面：位清早了
          // 链没起来 = 假成功，故清位时点后置到 answerStart resolve）
          useSessionStore.getState().set({ incomingRequest: null });
          // 终审 E5：成功关窗清 retryNote 与终败腿 setRetryNote(null) 对称——组件
          // 常驻挂载时残留的「已重试 N 次」不得带进下一次链路（:160 开场清位保留）
          setRetryNote(null);
          break;
        } catch (err) {
          console.error("[aerofold-consent] accept/answer 链失败：", err);
          const relayExpired =
            typeof err === "object" &&
            err !== null &&
            "message" in err &&
            String((err as { message: unknown }).message).includes("SESSION_EXPIRED");
          // KI-059③：code 一律从 catch 形参 err 取——offerError 状态在本判定点是陈旧值
          //（首轮恒 null），用它判码则重试条件恒 false、自动重试静默失效；取码语义照抄
          // 原 diag 裸块 const c 三行，提出到重试判定点与终败 setOfferError 共用
          const code =
            typeof err === "object" && err !== null && "code" in err
              ? String((err as { code: unknown }).code)
              : "INTERNAL_ERROR";
          // FI-6 追诊（GUI 验收 2026-10-03）：code 不足以定位失败段（本次实证卡
          // answerStart 中继连接）——diag 补 message 短面（过 maskSids+140 截断；
          // 仅入本机 diag 不上屏，G4 面不变）
          {
            const m =
              typeof err === "object" && err !== null && "message" in err
                ? String((err as { message: unknown }).message)
                : "";
            diagTrace(
              `[accept] chain err (attempt ${attempt}) code=${code} msg=${maskSids(m).slice(0, 140)}`,
            );
          }
          // KI-059③ 重写重试条件（原 `attempt === 1 && relayExpired` 仅 SESSION_EXPIRED
          // 一发重试）：放宽为共 4 发、按码判不按文案串判，建连失败也自动重试；节奏
          // t=0/2/5/10s——1→2 睡 2s、2→3 睡 3s、3→4 睡 5s；第 4 发失败落终败行
          if (attempt < 4 && (relayExpired || code === "RELAY_CONNECT_FAILED")) {
            // 进行时文案落 offerError 同锚展示行；重试期间 pending 仍 true，按钮保持禁用
            setRetryNote(`等待发送端起跑…（已重试 ${attempt} 次）`);
            await new Promise((r) =>
              setTimeout(r, attempt === 1 ? 2000 : attempt === 2 ? 3000 : 5000),
            );
            continue;
          }
          // G4 对齐（send 线 App.tsx SendBridge catch 同纪律，终审 Fix-3）：禁直显
          // err.message（REST/invoke 报错可含完整 session_id 的 URL 路径/本机路径）——
          // 只取 err.code 短码入 UI（无 code 的 REST fetch Error 落 INTERNAL_ERROR
          // 兜底码，原文只进 console 不上屏；三分类码中文映射在 SessionCard failed 臂）
          setRetryNote(null);
          setOfferError(code);
          // 不清 incomingRequest：弹窗保持，用户可重试 accept
          break;
        }
      }
      // 失败/成功两臂都复位 pending：留窗重试的另一半——按钮必须回可点（防卡死）；
      // FI-6 自动重跑轮不经过此处（continue 直入下轮），重跑期间按钮保持禁用
      setPending(false);
    })();
  };

  return (
    <Dialog.Root
      open={open}
      onOpenChange={(o) => {
        if (o) return;
        if (mockOpen) decide("cancel");
        // 真路径 Esc/遮罩可关（P1）：关即弃请求清位；pending 期间忽略（链进行中禁弃，
        // 防 15s 等待窗内误关产生孤儿 answer 会话）
        else if (realOpen && !pending) {
          useSessionStore.getState().set({ incomingRequest: null });
          // 关窗同清 rejectErr（T2 Minor 同族预防：错误态不跨请求残留）
          setRejectErr(null);
        }
      }}
    >
      <Dialog.Portal>
        <Dialog.Overlay style={overlayStyle} />
        <Dialog.Content style={contentStyle} aria-describedby={undefined}>
          <Dialog.Title style={{ fontSize: "var(--fs-16)", fontWeight: 700 }}>
            {mockOpen ? "直连未达标 · 是否改走中继？" : "收到传输请求 · 是否接受？"}
          </Dialog.Title>
          {awaiting && (
            <div style={{ marginTop: "14px", fontSize: "var(--fs-13)", lineHeight: 1.9 }}>
              <div>
                中继区域：<b>{awaiting.relay_region}</b> · 实测中继速率：
                <b className="af-num">{awaiting.measured_mbps.toFixed(1)} Mbps</b>（低于直连下限）
              </div>
              <div>
                预计耗时：约 <b className="af-num">{etaSec.toFixed(1)} 秒</b>（
                {formatBytes(totalBytes)} @ {awaiting.measured_mbps.toFixed(1)} Mbps）
              </div>
              <div style={{ color: "var(--color-state-danger)" }}>
                注意：中继兜底将占用服务端带宽，速率受中继节点限制。
              </div>
            </div>
          )}
          {realOpen && incomingRequest && (
            <div style={{ marginTop: "14px", fontSize: "var(--fs-13)", lineHeight: 1.9 }}>
              <div>
                来自 <b>{incomingRequest.sender.name || incomingRequest.sender.device_id}</b>（
                {incomingRequest.sender.platform || "未知平台"}）的传输请求
              </div>
              <div>
                <b className="af-num">{incomingRequest.files.length}</b> 个文件 · 共{" "}
                <b className="af-num">{formatBytes(incomingRequest.total_bytes)}</b> · 来源 IP{" "}
                <b className="af-num">{incomingRequest.ip || "未知"}</b>
              </div>
              {/* FR-5.2 四要素核对（U-R-03 T4/C-6）：设备名/IP/总大小三要素已在上方两行；
                  第四要素「文件清单含大小」原只有首文件名行（无大小、非全量）——补全为
                  全量清单逐项 rel_path+大小（载荷 PairRequestPayload.files 面逐字，G4 无
                  绝对路径面——rel_path 是对端申报的相对路径）。多文件滚动收纳防弹窗爆高。 */}
              {incomingRequest.files.length > 0 && (
                <div
                  style={{
                    marginTop: "var(--space-8)",
                    maxHeight: "160px",
                    overflowY: "auto",
                    border: "1px solid var(--color-border)",
                    borderRadius: "6px",
                    padding: "var(--space-8) var(--space-12)",
                    fontSize: "var(--fs-12)",
                  }}
                >
                  {incomingRequest.files.map((f, i) => (
                    <div
                      key={`${i}-${f.rel_path}`}
                      style={{
                        display: "flex",
                        justifyContent: "space-between",
                        gap: "var(--space-12)",
                        lineHeight: 1.8,
                      }}
                    >
                      <span style={{ overflowWrap: "anywhere" }}>{f.rel_path}</span>
                      <span
                        className="af-num"
                        style={{
                          whiteSpace: "nowrap",
                          color: "var(--color-text-secondary)",
                        }}
                      >
                        {formatBytes(f.size)}
                      </span>
                    </div>
                  ))}
                </div>
              )}
              {/* KI-059③：accept 链自动重试进行时提示——渲染点=offerError 同锚展示行；
                  终败落错误行前已清 retryNote，同一时刻两行互斥不并显 */}
              {retryNote && <div style={{ color: "var(--color-state-danger)" }}>{retryNote}</div>}
              {offerError && (
                <div style={{ color: "var(--color-state-danger)" }}>
                  {/* KI-063②：码面过 CODE_TEXT 映射；RELAY_CONNECT_FAILED 按码判
                      （不按文案串判——映射表改词不破判据）行尾追加受限提示 */}
                  接收链未就绪（{codeText(offerError)}）——可重试接受
                  {offerError === "RELAY_CONNECT_FAILED" && "（发送端可能网络受限）"}
                </div>
              )}
              {rejectErr && (
                <div style={{ color: "var(--color-state-danger)" }}>
                  拒绝失败（{rejectErr}）——可重试拒绝
                </div>
              )}
            </div>
          )}
          {mockOpen ? (
            <div style={btnRow}>
              <button
                data-demo="consent-strict"
                className="af-btn"
                onClick={() => decide("strict")}
              >
                严格直连
              </button>
              <button
                data-demo="consent-cancel"
                className="af-btn"
                onClick={() => decide("cancel")}
              >
                取消
              </button>
              <button
                data-demo="consent-continue"
                className="af-btn af-btn-primary"
                onClick={() => decide("continue")}
              >
                继续（接受中继速率）
              </button>
            </div>
          ) : (
            <div style={btnRow}>
              <button className="af-btn" disabled={pending} onClick={() => decideReal(false)}>
                {pending ? "处理中…" : "拒绝"}
              </button>
              <button
                className="af-btn af-btn-primary"
                disabled={pending}
                onClick={() => decideReal(true)}
              >
                {pending ? "处理中…" : "接受"}
              </button>
            </div>
          )}
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
