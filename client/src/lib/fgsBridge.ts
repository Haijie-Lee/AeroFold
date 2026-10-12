/* AN-06 T3（CTR-A3/A4）：通知取消按钮回流桥（事件桥双向 Kotlin→JS 一半）。
   链：通知取消按钮 → MainActivity onNewIntent → AerofoldBridge.onNewIntent →
   trigger("fgs-cancel") → 本桥 Channel → 逐 id invoke 壳命令 send_cancel/
   answer_cancel（F11 禁直调 core——清档+计数语义在壳命令面）。控制面载荷
   session_ids（进程内直连不落盘，G4 管日志/指标/git）；陈旧 id 命中幂等命令
   无害。注册失败/回流失败静默（EventBridge 吞失败纪律——禁在传输链上造新错误面）。 */
import { Channel, invoke } from "@tauri-apps/api/core";
import { answerCancel, isMobile, sendCancel } from "./api/invoke";

interface FgsCancelPayload {
  session_ids: string[];
}

let started = false;

export function initFgsBridge(): void {
  if (started) return;
  started = true;
  void (async () => {
    if (!(await isMobile())) return; // 仅移动面有 FGS（桌面零进）
    const ch = new Channel<FgsCancelPayload>();
    ch.onmessage = (msg) => {
      for (const id of msg.session_ids ?? []) {
        void sendCancel(id).catch(() => {});
        void answerCancel(id).catch(() => {});
      }
    };
    // T7② 修：app 自有命令代理（免 ACL）——plugin: 路径被插件 ACL 拦
    //（authority.rs "Plugin not found"，CDP 真机实证）；Channel 经 invoke 参数
    // 自动序列化 __CHANNEL__ 标记
    await invoke("fgs_cancel_listen", { channel: ch });
  })().catch(() => {
    started = false; // 允许下一次挂载重试（注册失败不锁死）
  });
}
