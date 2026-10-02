import * as Dialog from "@radix-ui/react-dialog";
import { useState } from "react";
import Button from "./Button";
import { ensureDevice } from "../../lib/api/rest";
import { isTauri, presenceStart, registerDevice } from "../../lib/api/invoke";
import { useAppStore } from "../../state/store";

/* 首次引导层：hifi.html:1260-1304 1:1 重建（文案逐字）。偏离登记：
   1. <span class="fr">C3</span> 按 FR 溯源 chips 既有排除裁定省略（learnings 方法论 §一）；
   2. 「下一步：连接服务器 →」在 hifi 为无 handler 死按钮；U-M2-08/T8b 起接真实连接
      流程（步骤 2 面板：地址输入 → GET /api/v1/health 探测 → ensureDevice 设备注册
      → 成功 onPick 进下一步）；步骤 3「命名本机」仍仅指示器无面板（checklist §6-8 移交面）；
   3. 显隐 = Radix Dialog 受控 open（UI-04：自绘遮罩 div 与其 CSS 块撤除，换
      Portal/Overlay/Content 四件套——焦点陷阱/Esc/焦点归还内建）；
   4. role="radiogroup"/"radio" 与 Enter/Space 键盘选中为 React 侧新增语义（hifi 无
      对应件，同 .af-side-info 先例）；dialog/aria-modal 由 Radix Content 内建。
   台账（T8b）：服务器地址持久化 = dev 会话内存（组件 useState——组件现状无持久化
   机制，brief 授权内存形态）；地址校验取简 = 非空 + http(s) URL 可解析。
   修正注（D-23/C1）：brief「dev 默认 http://127.0.0.1:8091 即 vite proxy」系表述错位
   （8091 是 proxy 转发目标、页面跑在 5173，预填 8091 跨源必断）——默认地址改取
   运行时 window.location.origin，恒同源；头注第 2 条原文「8091 即 vite proxy」
   类错误表述一并以此为准。 */

interface OnboardingProps {
  open: boolean;
  onClose: () => void;
  onPick: (role: "sender" | "receiver") => void;
}

/* C-12 公网入口：Tauri 桌面壳内默认服务器（壳内无 vite proxy，window.location.origin
   是 tauri://localhost 无意义）；浏览器 dev 默认仍 origin（D-23/C1 不动）。 */
const TAURI_DEFAULT_SERVER = "https://203-0-113-10.sslip.io";

/* Radix 迁移（UI-04）inline 样式，沿 ConfirmDialog 同形态：Overlay 背景与 z-index:100
   为旧遮罩类现值逐字移植（该类基础态 display:none，禁挂 Overlay——挂上即隐形）；
   Content 是纯定位壳不承视觉（背景/边框/内边距由内卡 .af-onboarding 类自带），
   width 48px 沟槽 = 旧遮罩 padding 24px×2 等效。 */
const overlayStyle: React.CSSProperties = {
  position: "fixed",
  inset: 0,
  zIndex: 100,
  background: "color-mix(in srgb, var(--color-text-primary) 50%, transparent)",
};

const contentStyle: React.CSSProperties = {
  position: "fixed",
  top: "50%",
  left: "50%",
  transform: "translate(-50%, -50%)",
  width: "min(820px, calc(100vw - 48px))",
  /* 与 Overlay 同级同值：Portal 下两者为兄弟节点，单侧携 z 值会让色罩绘于卡上
     （T1 审查 F1）；同值时靠树序 Content 在 Overlay 之后 → 卡在罩上 */
  zIndex: 100,
};

export default function Onboarding({ open, onClose, onPick }: OnboardingProps) {
  /* hifi 默认发送端卡 picked */
  const [picked, setPicked] = useState<"sender" | "receiver">("sender");
  /* T8b 两步流：1=选角色（hifi 原面板）→ 2=连接服务器（真流程面板）；步骤 3 无面板 */
  const [step, setStep] = useState<1 | 2>(1);
  // 默认地址 = 运行时 origin（D-23/C1）：dev 页面在 vite 5173，fetch 相对同源经 proxy
  // 转发 8091——直接预填 8091 是跨源（mock/server 均不发 CORS 头，必 Failed to fetch）；
  // 恒同源让默认动点「连接」恒可达，显式改指其他源属用户自担。
  // Tauri 壳内（U-C-01 T9/C-12）：无 proxy，默认改取公网入口。
  const [addr, setAddr] = useState(() =>
    isTauri() ? TAURI_DEFAULT_SERVER : window.location.origin,
  );
  const [addrErr, setAddrErr] = useState<string | null>(null);
  const [connecting, setConnecting] = useState(false);

  /* 连接真流程：探测 → 设备注册 → onPick。探测失败 = 输入框错误提示态，
     不自动重试、不阻断再编辑（改地址即清错误态）。 */
  const connect = async () => {
    let base: URL;
    try {
      base = new URL(addr.trim());
      if (base.protocol !== "http:" && base.protocol !== "https:") {
        throw new Error("protocol");
      }
    } catch {
      setAddrErr("地址须为形如 http://host:port 的 URL");
      return;
    }
    setConnecting(true);
    setAddrErr(null);
    try {
      if (isTauri()) {
        // invoke 面（U-C-01 T9）：Rust identity.json 身份（C-1 全链在 Rust 内核）
        // + presence 心跳循环。
        // 审查 P1 修：壳内 webview origin（tauri.localhost/5173）对公网入口跨源且
        // 服务端零 CORS 头，webview fetch 探测必 reject → 永落 catch 阻断 invoke 链
        // ——壳内跳过探测且先于一切 fetch；可达性由 registerDevice 内核验证
        //（失败以 CmdError 落下方 catch 展示）。
        // 身份双源注记（R-2）：下方 ensureDevice 是旧 TS 源（仅浏览器面走），
        // Tauri 壳内不触发——全迁 = U-C-03。
        const info = await registerDevice(base.origin);
        // 注册即回写全局 store（批 0 T3）：侧栏 SideInfo 订阅此位，「设备：未注册」注册后即时刷新
        useAppStore.getState().setDeviceId(info.device_id);
        await presenceStart(base.origin);
      } else {
        // 探测走契约 §3.1 免鉴权 GET /api/v1/health（浏览器面保留，同源无 CORS 面）；
        // 根路径 /healthz 是容器探针、不经 /api 代理也不在契约，禁用（闸口 FINDING 1 实证）
        const res = await fetch(new URL("/api/v1/health", base.origin).toString());
        if (!res.ok) throw new Error(`HTTP ${res.status}`);
        await ensureDevice(); // 既有设备注册封装（rest.ts：注册一次档存 localStorage + 401 自愈同源）
      }
      onPick(picked); // 成功进下一步 = 按所选角色关闭引导层进入主界面
    } catch (e) {
      setAddrErr(e instanceof Error ? `连接失败：${e.message}` : "连接失败");
    } finally {
      setConnecting(false);
    }
  };

  return (
    <Dialog.Root
      open={open}
      onOpenChange={(o) => {
        if (!o) onClose();
      }}
    >
      <Dialog.Portal>
        <Dialog.Overlay style={overlayStyle} />
        <Dialog.Content style={contentStyle} aria-label="首次启动引导" aria-describedby={undefined}>
          <div className="af-onboarding">
            <div className="af-ob-head">
              <div className="af-ob-eyebrow">首次启动 · 选择本机角色</div>
              <div className="af-ob-h1">AeroFold</div>
              <div className="af-ob-h2">角色决定本机运行哪一套功能面板，之后可在设置中更改</div>
              <div className="af-ob-steps">
                <span className={`af-ob-s ${step === 1 ? "af-ob-s-cur" : ""}`}>
                  <b>1</b>选择角色
                </span>
                <span className={`af-ob-s ${step === 2 ? "af-ob-s-cur" : ""}`}>
                  <b>2</b>连接服务器
                </span>
                <span className="af-ob-s">
                  <b>3</b>命名本机
                </span>
              </div>
            </div>
            <div className="af-ob-body">
              {step === 1 ? (
                <>
                  <div className="af-role-cards" role="radiogroup" aria-label="本机角色">
                    <div
                      className={`af-role-card ${picked === "sender" ? "af-picked" : ""}`}
                      data-role="sender"
                      role="radio"
                      aria-checked={picked === "sender"}
                      tabIndex={0}
                      onClick={() => setPicked("sender")}
                      onKeyDown={(e) => {
                        if (e.key === "Enter" || e.key === " ") setPicked("sender");
                      }}
                    >
                      <div className="af-rc-t">
                        <span className="af-rc-icon">↑</span>发送端
                      </div>
                      <div className="af-rc-d">
                        这台电脑<b>向别人投递文件</b>：拖拽、密钥、链路体检、传输监控。
                      </div>
                      <div className="af-rc-list">
                        <b>将启用</b> — 发送 · 传输 · 链路体检
                        <br />
                        <b>不启用</b> — 密钥槽位 · 白名单 · 收件箱
                        <br />
                        <b>不接收</b> — 对端不会将本机视为可接收目标
                      </div>
                    </div>
                    <div
                      className={`af-role-card ${picked === "receiver" ? "af-picked" : ""}`}
                      data-role="receiver"
                      role="radio"
                      aria-checked={picked === "receiver"}
                      tabIndex={0}
                      onClick={() => setPicked("receiver")}
                      onKeyDown={(e) => {
                        if (e.key === "Enter" || e.key === " ") setPicked("receiver");
                      }}
                    >
                      <div className="af-rc-t">
                        <span className="af-rc-icon">↓</span>接收端
                      </div>
                      <div className="af-rc-d">
                        这台电脑<b>常驻待命、接收文件</b>：掌管密钥、槽位与白名单。
                      </div>
                      <div className="af-rc-list">
                        <b>将启用</b> — 待命 · 收件箱 · 存放路径
                        <br />
                        <b>不启用</b> — 拖拽发送 · 链路体检
                        <br />
                        {/* FR chip C3 按排除裁定省略（见头注 1） */}
                        <b>须常驻</b> — 后台 Agent + 托盘
                      </div>
                    </div>
                  </div>
                  <div
                    className="af-annot"
                    style={{
                      borderTop: "none",
                      paddingTop: "var(--space-12)",
                      marginTop: "var(--space-12)",
                      textAlign: "center",
                    }}
                  >
                    角色只裁剪导航，不改变核心（两角色共用同一传输引擎）；既要发又要收 →
                    页头「发送端 / 接收端」页签随时切换；设置内现有 严格直连 · 自动续传 · 开机自启
                    三开关。
                  </div>
                </>
              ) : (
                <div>
                  <div className="af-annot" style={{ borderTop: "none", paddingTop: 0 }}>
                    输入 AeroFold 服务器地址完成连接（探测 /api/v1/health 并注册本机设备）；
                    默认地址随运行环境——浏览器 dev 为本页同源（vite proxy 转发到本地服务），
                    桌面壳为公网入口。
                  </div>
                  <div
                    style={{
                      display: "flex",
                      gap: "var(--space-10)",
                      marginTop: "var(--space-16)",
                    }}
                  >
                    <input
                      className="af-input"
                      style={{ flex: 1 }}
                      value={addr}
                      onChange={(e) => {
                        setAddr(e.target.value);
                        setAddrErr(null); // 再编辑即清错误态，不阻断
                      }}
                      placeholder="http://host:port"
                      aria-label="服务器地址"
                      aria-invalid={addrErr !== null}
                    />
                  </div>
                  {addrErr !== null && (
                    <div
                      role="alert"
                      style={{
                        color: "var(--color-state-danger)",
                        fontSize: "var(--fs-13)",
                        marginTop: "var(--space-10)",
                      }}
                    >
                      {addrErr}
                    </div>
                  )}
                </div>
              )}
            </div>
            <div className="af-ob-foot">
              <Button variant="ghost" onClick={onClose}>
                稍后再说（以发送端临时进入）
              </Button>
              <div style={{ marginLeft: "auto", display: "flex", gap: "var(--space-12)" }}>
                {step === 2 && (
                  <Button
                    variant="ghost"
                    onClick={() => {
                      setStep(1);
                      setAddrErr(null);
                    }}
                  >
                    返回
                  </Button>
                )}
                {step === 1 ? (
                  <Button variant="primary" onClick={() => setStep(2)}>
                    下一步：连接服务器 →
                  </Button>
                ) : (
                  <Button variant="primary" onClick={() => void connect()} disabled={connecting}>
                    {connecting ? "连接中…" : "连接"}
                  </Button>
                )}
              </div>
            </div>
          </div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
