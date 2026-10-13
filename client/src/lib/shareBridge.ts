/* AN-08 T6（C9/C13）：分享落地桥（SEND/SEND_MULTIPLE intent 双臂汇流入发送清单）。
   热臂：MainActivity onNewIntent → Kotlin trigger("share-intent") → 本桥 Channel；
   冷臂：插件 load() 暂存 pendingShare → Rust 代理 share_pending_take 拉取（plugin:
   直调实证死路，fgsBridge.ts:28 同判例）。序钉死：先注册热通道再拉冷存——拉取即清
   （pull 设计），注册前到达的热事件由 Kotlin 冷存兜住，两臂不双投递（onNewIntent
   只收活 activity 的新 intent，冷启动 share 只走 load 暂存）。
   非组件——store 消费经 getState() 形（zustand React 外消费，navGo 同款先例）。
   进件链入参映射复刻 SendScreen.tsx:344-351 实文形（PickedFile 字段 ≠ addFiles
   入参，直传 tsc 必红）；C13 调用序钉死 = 先 navGo（清除臂先行）后 setViaShare(true)，
   反序被清除臂同帧相消。失败静默（fgsBridge 吞失败纪律——禁在分享入口造新错误面）。 */
import { Channel, invoke } from "@tauri-apps/api/core";
import { isMobile, resolveSendFiles } from "./api/invoke";
import { useAppStore, useSenderStore } from "../state/store";

interface ShareIntentPayload {
  uris: string[];
}

async function ingestShare(uris: string[]): Promise<void> {
  const resolved = await resolveSendFiles(uris);
  // 入参映射逐字复刻 SendScreen.tsx:344-351（rel_path=display_name、size=size??0、
  // abs_path=cached_path——size null=stat 失败 0 占位禁伪造，注释同源）
  useSenderStore.getState().addFiles(
    resolved.map((r) => ({
      rel_path: r.display_name,
      size: r.size ?? 0,
      abs_path: r.cached_path,
    })),
  );
  useAppStore.getState().navGo("sender", "send");
  useSenderStore.getState().setViaShare(true);
}

let started = false;

export function initShareBridge(): void {
  if (started) return;
  started = true;
  void (async () => {
    if (!(await isMobile())) return; // 仅移动面有分享 intent（桌面零进）
    const ch = new Channel<ShareIntentPayload>();
    ch.onmessage = (msg) => {
      const uris = msg.uris ?? [];
      if (uris.length === 0) return; // 空列表零进件（负路径静默语义，Kotlin 同臂）
      void ingestShare(uris).catch(() => {});
    };
    // 先注册热通道（onmessage 先于 register 挂好），再拉冷存；app 自有命令代理
    //（免 ACL，fgsBridge.ts:28-31 同判例）
    await invoke("share_intent_listen", { channel: ch });
    const pending = await invoke<{ uris: string[] }>("share_pending_take");
    if (pending.uris.length === 0) return;
    await ingestShare(pending.uris);
  })().catch(() => {
    started = false; // 允许下一次挂载重试（注册失败不锁死，fgsBridge 同形）
  });
}
