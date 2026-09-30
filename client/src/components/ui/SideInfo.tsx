import { useEffect, useState } from "react";
import StatusDot from "./StatusDot";
import {
  deviceIdGet,
  getServerBase,
  isTauri,
  onPresenceStatus,
  presenceStatus,
} from "../../lib/api/invoke";
import { shortId } from "../../lib/format";
import { useAppStore } from "../../state/store";

/* 侧栏信息盒（UR-03 D2）：真源三件——presence（在线点+连接文案）、getServerBase
   （host）、device_id_get（本机 ID 短形）。假设备名/延迟/假地址已清场（UR-03 D6）。 */
export default function SideInfo({ end }: { end: "sender" | "receiver" }) {
  const [online, setOnline] = useState<boolean | null>(null);
  const [serverHost, setServerHost] = useState<string | null>(null);
  // 批 0 T3：deviceId 改全局订阅（useState 已删）——Onboarding 注册后经 setDeviceId
  // 回写 store，此处即时刷新；本 effect 内 getState 回写仍是本机初始态唯一落位源
  const deviceId = useAppStore((s) => s.deviceId);

  useEffect(() => {
    if (!isTauri()) return;
    let disposed = false;
    void presenceStatus().then((p) => {
      if (!disposed) setOnline(p.online);
    });
    void getServerBase()
      .then((b) => {
        if (disposed) return;
        try {
          setServerHost(new URL(b).host);
        } catch {
          setServerHost(b);
        }
      })
      .catch(() => {});
    void deviceIdGet()
      .then((id) => {
        if (!disposed) useAppStore.getState().setDeviceId(id);
      })
      .catch(() => {});
    const sub = onPresenceStatus((p) => setOnline(p.online));
    return () => {
      disposed = true;
      void sub.then((u) => u());
    };
  }, []);

  const onlineText = online ? "已连接服务端" : "未连接服务端";
  return (
    <>
      <span className="inline-flex items-center gap-2">
        <StatusDot state={online ? "online" : "offline"} />
        {onlineText}
      </span>
      <br />
      {serverHost ?? "—"}
      <br />
      设备：{deviceId ? shortId(deviceId) : "未注册"}
      <br />
      {end === "sender" ? "角色：发送" : "角色：接收"}
      {end === "receiver" && (
        <>
          <br />
          后台 Agent + 托盘运行
        </>
      )}
    </>
  );
}
