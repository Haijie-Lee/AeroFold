/* Tauri invoke 消费面（U-C-01 T9，C-11）：Rust 四命令 + presence://status 事件的
   唯一 TS 薄层。类型与 C-4 serde 输出逐字对应（Rust 字段本为 snake_case，serde
   默认不重写——前端类型即其镜像，禁本地改名）。
   身份双源注记（R-2）：本面走 Rust identity.json；rest.ts 的 localStorage 身份为
   旧 TS 源，本单元不动——全迁 = U-C-03。 */
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type { UnlistenFn };

/** Tauri 壳内判定：浏览器 dev/demo 无 invoke 桥，订阅与调用必须短路（demo 路径零改动）。 */
export function isTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

/** C-4 逐字：DeviceInfo{device_id, created} */
export interface DeviceInfo {
  device_id: string;
  created: boolean;
}

/** C-4 逐字：PresenceInfo{online, since_unix} */
export interface PresenceInfo {
  online: boolean;
  since_unix: number;
}

/** C-4 逐字：SessionInfo（镜像 server sessionResponse json tag 十字段） */
export interface SessionInfo {
  session_id: string;
  state: string;
  key_type: string;
  total_bytes: number;
  transferred_bytes: number;
  pause_reason: string | null;
  reject_reason: string | null;
  created_at: string;
  accepted_at: string | null;
  ended_at: string | null;
}

/** CmdError{code, message}（Rust Serialize 面镜像；code=契约码或本地态码） */
export interface CmdError {
  code: string;
  message: string;
}

/** C-1 注册链（Rust 内核）：已注册短路 created=false，零出站。 */
export function registerDevice(server: string): Promise<DeviceInfo> {
  return invoke<DeviceInfo>("register_device", { server });
}

/** presence 心跳循环启动（幂等：同 server 重入 resolve）。 */
export function presenceStart(server: string): Promise<void> {
  return invoke<void>("presence_start", { server });
}

/** 纯内存态读取（未启动 = online:false + since_unix:0）。 */
export function presenceStatus(): Promise<PresenceInfo> {
  return invoke<PresenceInfo>("presence_status");
}

/** 会话查询（Bearer 取自 identity.json 的 device_token）。 */
export function sessionGet(server: string, sessionId: string): Promise<SessionInfo> {
  return invoke<SessionInfo>("session_get", { server, sessionId });
}

/** 订阅 presence://status（Rust 壳 AppHandle 广播，payload = PresenceInfo）。 */
export function onPresenceStatus(handler: (p: PresenceInfo) => void): Promise<UnlistenFn> {
  return listen<PresenceInfo>("presence://status", (e) => handler(e.payload));
}
