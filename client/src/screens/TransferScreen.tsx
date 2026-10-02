import SessionCard from "../components/session/SessionCard";
import { useSessionStore } from "../state/store";

/* 传输屏（UR-03 T4 真化）：真会话卡 + 空态（图例卡已按用户裁定移除，client-021
   UC-01；store 驱动，idle 无会话时空态）。三张假会话卡与假降级对话框已清场——真降级
   确认由全局 AwaitingConsentDialog 承担。 */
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

      {hasSession ? (
        <SessionCard />
      ) : (
        <div className="af-card">
          <div
            className="af-card-b"
            style={{
              padding: "var(--space-32) var(--space-20)",
              textAlign: "center",
              color: "var(--color-text-secondary)",
            }}
          >
            当前无进行中的传输任务——从「发送」页发起投递后，这里显示会话状态机与实时进度。
          </div>
        </div>
      )}
    </section>
  );
}
