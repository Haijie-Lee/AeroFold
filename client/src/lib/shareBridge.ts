/* AN-08 T6（C9/C13）：分享落地桥（SEND/SEND_MULTIPLE intent 双臂汇流入发送清单）。
   热臂：MainActivity onNewIntent → Kotlin trigger("share-intent") → 本桥 Channel；
   冷臂：插件 load() 暂存 pendingShare → Rust 代理 share_pending_take 拉取（plugin:
   直调实证死路，fgsBridge.ts:28 同判例）。序钉死：先注册热通道再拉冷存——拉取即清
   （pull 设计）。窗口缺口（审查 L1 实义）：冷臂只兜「冷启动直投」（load 读初始
   intent）；首启注册窗口内到达的 onNewIntent 热事件会丢（Kotlin onNewIntent 只
   trigger 不写暂存）——已知窄缺口，v1 不堵。
   非组件——store 消费经 getState() 形（zustand React 外消费，navGo 同款先例）。
   进件链入参映射复刻 SendScreen.tsx:344-351 实文形（PickedFile 字段 ≠ addFiles
   入参，直传 tsc 必红）；C13 调用序钉死 = 先 navGo（清除臂先行）后 setViaShare(true)，
   反序被清除臂同帧相消。闸拒/解析失败经 store shareNotice 送达 SendScreen 既有
   rejectMsg 面（审查 M1/M2——不再静默；code 短码形守 G4）。 */
import { Channel, invoke } from "@tauri-apps/api/core";
import { isMobile, resolveSendFiles, toCmdError } from "./api/invoke";
import { useAppStore, useSenderStore } from "../state/store";

interface ShareIntentPayload {
  uris: string[];
}

// 与 SendScreen.tsx:29-30 MAX_FILES/MSG_TOO_MANY 同值逐字（审查 M1 整批拒收同语义；
// lib→screen 反向 import 禁，故本地镜像 + 本注释为对账锚——改值须两侧同改）
const MAX_FILES = 9;
const MSG_TOO_MANY = "单次最多 9 个文件";

async function ingestShare(uris: string[]): Promise<void> {
  // 审查 M1：整批拒收——>9 零进件（与 SendScreen 四进件站点同语义），仍导航让用户
  // 看到反馈行；>9 分支无 adb 触发形（--eu 单件限制），证据=代码审查面
  if (uris.length > MAX_FILES) {
    useSenderStore.getState().setShareNotice(MSG_TOO_MANY);
    useAppStore.getState().navGo("sender", "send");
    return;
  }
  let resolved;
  try {
    resolved = await resolveSendFiles(uris);
  } catch (err) {
    // 审查 M2：失败不再静默——仅 code 短码（G4：CmdError.message 可内嵌路径禁入 UI，
    // toCmdError 非 CmdError 形落 UNKNOWN，零明文泄漏面）
    useSenderStore
      .getState()
      .setShareNotice(`分享导入失败：${toCmdError(err).code}`);
    useAppStore.getState().navGo("sender", "send");
    return;
  }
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
      void ingestShare(uris).catch(() => {}); // 兜底闸（预期失败已 M2 落 notice）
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
