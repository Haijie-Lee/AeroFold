import { useEffect, useState } from "react";

/* 呈显三态：connecting = 未就绪（真值 null）或去抖抑制窗前的中性面 */
export type ConnectionPhase = "connecting" | "online" | "offline";

/* KI-047 实测闪断 ≤1.3s：3s 窗全包闪断面，且真离线（断网 >3s）仍必显——防去抖误伤 */
const OFFLINE_DEBOUNCE_MS = 3000;

/* C10 连接去抖呈显闸（FR-11.11 / KI-047 余波）：真值源（presence.online / wsHealth）
   保真不动，去抖只发生在呈显层——store 语义零改。语义钉死（plan T7 步骤 2）：
   - true 到达 → 零延迟呈显 online，并取消未决的 offline 计时；
   - false 到达 → 启动 3s 计时，抑制窗内维持窗前稳定态（不显离线也不谎报——窗前
     online 呈显正是 FR-11.11 不闪断语义），到点仍 false 才落 offline；
   - null（未就绪，含浏览器面订阅短路恒 null）→ 中性 connecting，禁显「在线」。 */
export function useDebouncedOffline(online: boolean | null): ConnectionPhase {
  // 挂载首帧除 true 直呈外一律中性：此时无「窗前稳定态」可沿用，离线未经 3s 窗验证不可呈显
  const [phase, setPhase] = useState<ConnectionPhase>(online === true ? "online" : "connecting");
  useEffect(() => {
    if (online === true) {
      // online 零延迟呈显；先前未决计时由依赖变化触发的 cleanup 清除
      setPhase("online");
      return;
    }
    if (online === false) {
      // 抑制窗：setPhase 只在窗后发生，窗内渲染保持上次 phase（= 维持上一稳定状态）
      const timer = setTimeout(() => setPhase("offline"), OFFLINE_DEBOUNCE_MS);
      // 窗内回 true/null 或组件卸载 → 取消计时，离线不落显
      return () => clearTimeout(timer);
    }
    setPhase("connecting"); // null：未就绪中性面
  }, [online]);
  return phase;
}
