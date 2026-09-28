import { useEffect, useState } from "react";
import StatusDot from "./StatusDot";
import {
  isTauri,
  onPresenceStatus,
  presenceStatus,
  type PresenceInfo,
  type UnlistenFn,
} from "../../lib/api/invoke";

/* presence 指示（U-C-01 T9/C-11 最小视觉）：消费 presence://status（Rust 壳广播，
   C-3）。非 Tauri 环境（浏览器 dev/demo）无 invoke 桥，订阅短路、恒离线渲染——
   demo 路径零改动。组件仅完成「订阅→渲染」最小面，不承担连接动作（动作在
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
  return (
    <span className="inline-flex items-center gap-2" role="status" aria-label="服务器连接状态">
      <StatusDot state={p?.online ? "online" : "offline"} />
      {p?.online ? "服务器在线" : "未连接服务器"}
    </span>
  );
}
