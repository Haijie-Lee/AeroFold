import { useState } from "react";
import Button from "./Button";

/* 首次引导层：hifi.html:1260-1304 1:1 重建（文案逐字）。偏离登记：
   1. <span class="fr">C3</span> 按 FR 溯源 chips 既有排除裁定省略（learnings 方法论 §一）；
   2. 「下一步：连接服务器 →」在 hifi 为无 handler 死按钮；此处接 onPick(picked) 切角色
      = 登记微小偏离，U-M2-08 集成时替换为真实连接流程（checklist §3 已记账）；
   3. 显隐 = React 条件渲染（hifi 为常驻 DOM + .on 类切换），CSS 移植保持逐字；
   4. role="dialog"/"radiogroup"/"radio" 与 Enter/Space 键盘选中为 React 侧新增语义
      （hifi 无对应件，同 .af-side-info 先例）。 */

interface OnboardingProps {
  open: boolean;
  onClose: () => void;
  onPick: (role: "sender" | "receiver") => void;
}

export default function Onboarding({ open, onClose, onPick }: OnboardingProps) {
  /* hifi 默认发送端卡 picked */
  const [picked, setPicked] = useState<"sender" | "receiver">("sender");
  if (!open) return null;
  return (
    <div
      className="af-onboarding-mask af-onboarding-mask-on"
      role="dialog"
      aria-modal="true"
      aria-label="首次启动引导"
    >
      <div className="af-onboarding">
        <div className="af-ob-head">
          <div className="af-ob-eyebrow">首次启动 · 选择本机角色</div>
          <div className="af-ob-h1">AeroFold</div>
          <div className="af-ob-h2">角色决定本机运行哪一套功能面板，之后可在设置中更改</div>
          <div className="af-ob-steps">
            <span className="af-ob-s af-ob-s-cur">
              <b>1</b>选择角色
            </span>
            <span className="af-ob-s">
              <b>2</b>连接服务器
            </span>
            <span className="af-ob-s">
              <b>3</b>命名本机
            </span>
          </div>
        </div>
        <div className="af-ob-body">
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
                <b>将启用</b> — 发送 · 传输 · 链路体检 · 镜像备份缓存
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
              paddingTop: "12px",
              marginTop: "12px",
              textAlign: "center",
            }}
          >
            角色只裁剪导航，不改变核心（两角色共用同一传输引擎）；既要发又要收 →
            选「接收端」后在设置开启「允许发送」。
          </div>
        </div>
        <div className="af-ob-foot">
          <Button variant="ghost" onClick={onClose}>
            稍后再说（以发送端临时进入）
          </Button>
          <div style={{ marginLeft: "auto", display: "flex", gap: "12px" }}>
            <Button variant="primary" onClick={() => onPick(picked)}>
              下一步：连接服务器 →
            </Button>
          </div>
        </div>
      </div>
    </div>
  );
}
