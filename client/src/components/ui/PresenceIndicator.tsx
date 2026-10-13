import { useEffect, useState } from "react";
import StatusDot from "./StatusDot";
import { useDebouncedOffline } from "../../lib/useDebouncedOffline";
import {
  isTauri,
  onPresenceStatus,
  presenceStatus,
  type PresenceInfo,
  type UnlistenFn,
} from "../../lib/api/invoke";

/* presence 指示（U-C-01 T9/C-11 最小视觉）：消费 presence://status（Rust 壳广播，
   C-3）。非 Tauri 环境（浏览器 dev/demo）无 invoke 桥，订阅短路、p 恒 null →
   useDebouncedOffline 呈中性「连接中」（AN-08 T7 后语义；pre-T7 该 null 误渲染
   「未连接服务器」）。离线呈显经 3s 去抖闸（FR-11.11/KI-047，语义见 hook）。
   组件仅完成「订阅→渲染」最小面，不承担连接动作（动作在
   Onboarding 连接流）。 */
export default function PresenceIndicator() {
  const [p, setP] = useState<PresenceInfo | null>(null);
  useEffect(() => {
    if (!isTauri()) return;
    let un: UnlistenFn | null = null;
    let disposed = false;
    // UR-03 D1 初值拉取：订阅前先读内存镜像一次——挂载即呈真连接态，不再等首个事件
    void presenceStatus().then((init) => {
      if (!disposed) setP(init);
    });
    void onPresenceStatus((next) => setP(next)).then((u) => {
      if (disposed) u();
      else un = u;
    });
    return () => {
      disposed = true;
      if (un) un();
    };
  }, []);
  // 呈显层去抖闸（C10）：presence 真值 p.online 保真不动，offline 延迟 3s / online 零延迟
  const phase = useDebouncedOffline(p?.online ?? null);
  return (
    <span className="inline-flex items-center gap-2" role="status" aria-label="服务器连接状态">
      <StatusDot
        state={phase === "online" ? "online" : phase === "offline" ? "offline" : "pending"}
      />
      {phase === "online" ? "服务器在线" : phase === "offline" ? "未连接服务器" : "连接中"}
    </span>
  );
}
