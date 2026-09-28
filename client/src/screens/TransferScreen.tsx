import SessionCard from "../components/session/SessionCard";
import { useSessionStore } from "../state/store";

/* 传输屏（UR-03 T4 真化）：会话状态机图例（域文档）+ 真会话卡（store 驱动，
   idle 无会话时空态）。三张假会话卡与假降级对话框已清场——真降级确认由全局
   AwaitingConsentDialog 承担。 */
export function TransferScreen() {
  const sessionId = useSessionStore((s) => s.sessionId);
  const state = useSessionStore((s) => s.state);
  const hasSession = sessionId !== null && state !== "idle";
  return (
    <section>
      <div className="af-page-title">传输</div>
      <div className="af-page-desc">
        链路类型、实测速率、是否占用服务端带宽如实标注——数据全部来自会话事件流。
      </div>

      <div className="af-card">
        <div className="af-card-h">
          <span className="af-card-t">会话状态机（图例）</span>
          <span className="af-card-d">UI 以可读叙事呈现，而非状态码</span>
        </div>
        <div className="af-card-b">
          <div className="af-legendflow">
            <span className="af-statechip">pending 待确认</span>
            <span className="sep">→</span>
            <span className="af-statechip">accepted 已接受</span>
            <span className="sep">→</span>
            <span className="af-statechip">connecting 建链中</span>
            <span className="sep">→</span>
            <span className="af-statechip">relay_verifying 中继验收</span>
            <span className="sep">→</span>
            <span className="af-statechip">awaiting_consent 等待知情决策</span>
            <span className="sep">→</span>
            <span className="af-statechip af-statechip-hl">transferring 传输中</span>
            <span className="sep">→</span>
            <span className="af-statechip">completed 完成</span>
          </div>
          <div className="af-legendflow" style={{ marginTop: "10px" }}>
            侧支：<span className="af-statechip">paused 暂停</span>
            <span className="af-statechip">rejected 拒绝</span>
            <span className="af-statechip">failed 失败</span>
            <span className="af-statechip">expired 过期</span>
          </div>
        </div>
      </div>

      {hasSession ? (
        <SessionCard />
      ) : (
        <div className="af-card">
          <div
            className="af-card-b"
            style={{ padding: "32px 20px", textAlign: "center", color: "var(--color-text-secondary)" }}
          >
            当前无进行中的传输任务——从「发送」页发起投递后，这里显示会话状态机与实时进度。
          </div>
        </div>
      )}
    </section>
  );
}
