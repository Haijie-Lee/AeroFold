import { useState } from "react";
import StatusDot from "../components/ui/StatusDot";
import Button from "../components/ui/Button";

/* 接收屏：hifi.html #sub-standby 满配展示态 1:1 重建（纯静态；槽位表为字面 5 行 JSX，禁 .map）
   开关为纯组件态演示交互（D-24 裁定）：Enter/Space 可翻转，关联静态文案联动挂起 M3+。 */
export function ReceiveScreen() {
  /* 开关布尔态=纯组件态演示交互（D-24 裁定 A）；初值对齐原硬编码类名，初渲染字节级不变 */
  const [switches, setSwitches] = useState({
    autoRefresh: true, // 自动刷新密钥
    slot1: true, // 槽位 S1
    slot2: true, // 槽位 S2
    slot3: false, // 槽位 S3
    slot4: false, // 槽位 S4（空槽位）
    slot5: false, // 槽位 S5（空槽位）
    paused: false, // 暂停接收
  });
  // Enter/Space 翻转由各 span 内联 onKeyDown 调用；Space preventDefault 防页面滚动（D-24 细则①）
  const toggleSwitch = (key: keyof typeof switches) =>
    setSwitches((s) => ({ ...s, [key]: !s[key] }));

  return (
    <section>
      <div className="af-page-title">待命 · 密钥与授权</div>
      <div className="af-page-desc">
        密钥的生成、轮换、撤销的主动权全部在接收端；发送端只消费。常驻后台，收到配对请求时系统通知 +
        UI 弹窗提醒。
      </div>

      <div className="af-g2">
        <div className="af-card" style={{ marginBottom: 0 }}>
          <div className="af-card-h">
            <span className="af-card-t">临时密钥</span>
            <span className="af-tag">单次有效 · 绑定本机</span>
            <div className="af-card-h-right">
              <Button variant="ghost" size="sm">
                使用记录
              </Button>
            </div>
          </div>
          <div className="af-card-b">
            <div style={{ display: "flex", gap: "28px", alignItems: "center" }}>
              <div style={{ position: "relative", width: "104px", height: "104px", flex: "none" }}>
                <svg
                  width="104"
                  height="104"
                  viewBox="0 0 104 104"
                  style={{ transform: "rotate(-90deg)" }}
                  aria-hidden="true"
                >
                  <circle
                    cx="52"
                    cy="52"
                    r="44"
                    fill="none"
                    style={{ stroke: "var(--color-border)" }}
                    strokeWidth="6"
                  />
                  <circle
                    cx="52"
                    cy="52"
                    r="44"
                    fill="none"
                    style={{ stroke: "var(--color-action-primary)" }}
                    strokeWidth="6"
                    strokeDasharray="276"
                    strokeDashoffset="97"
                    strokeLinecap="butt"
                  />
                </svg>
                <div
                  className="af-mono"
                  style={{
                    position: "absolute",
                    inset: 0,
                    display: "flex",
                    flexDirection: "column",
                    alignItems: "center",
                    justifyContent: "center",
                    fontSize: "var(--fs-18)",
                    fontWeight: 700,
                    color: "var(--color-text-primary)",
                  }}
                >
                  06:24
                  <small
                    style={{
                      fontSize: "var(--fs-9)",
                      color: "var(--color-text-secondary)",
                      marginTop: "2px",
                    }}
                  >
                    剩余
                  </small>
                </div>
              </div>
              <div>
                <div className="af-keycode">AF7K-2M9Q</div>
                <div
                  className="af-mono"
                  style={{
                    fontSize: "var(--fs-11)",
                    color: "var(--color-text-secondary)",
                    margin: "8px 0 14px",
                  }}
                >
                  TTL 10 分钟（可调 1–60 分钟）
                </div>
                <div style={{ display: "flex", gap: "10px", flexWrap: "wrap" }}>
                  <Button variant="default" size="sm">
                    复制
                  </Button>
                  <Button variant="default" size="sm">
                    手动刷新（旧密钥立即失效）
                  </Button>
                </div>
              </div>
            </div>
            <div
              style={{
                display: "flex",
                justifyContent: "space-between",
                alignItems: "center",
                marginTop: "18px",
                padding: "14px 18px",
                border: "1px solid var(--color-border)",
                borderRadius: "4px",
                background: "var(--color-bg-surface)",
              }}
            >
              <div style={{ fontSize: "var(--fs-14)", color: "var(--color-text-primary)" }}>
                <b>自动刷新密钥</b>
                <div
                  className="af-mono"
                  style={{
                    fontSize: "var(--fs-12)",
                    color: "var(--color-text-secondary)",
                    marginTop: "3px",
                  }}
                >
                  开启时剩余 ≤ 120 s 自动轮换 · 旧密钥宽限 120 s
                </div>
              </div>
              <span
                className={switches.autoRefresh ? "af-switch af-switch-on" : "af-switch"}
                role="switch"
                aria-checked={switches.autoRefresh ? "true" : "false"}
                tabIndex={0}
                onKeyDown={(e) => {
                  if (e.key === "Enter" || e.key === " ") {
                    e.preventDefault();
                    toggleSwitch("autoRefresh");
                  }
                }}
              >
                <i></i>
              </span>
            </div>
            <div className="af-alert af-alert-warn" style={{ margin: "16px 0 0" }}>
              <div className="af-alert-t">轮换状态：自动轮换已暂停</div>
              <div className="af-alert-b">
                存在待确认 /
                进行中会话时暂停轮换，避免「用户正念密钥，界面却换了」。关闭自动刷新后仅到期失效，不自动生成新密钥。
              </div>
            </div>
          </div>
        </div>

        <div className="af-card" style={{ marginBottom: 0 }}>
          <div className="af-card-h">
            <span className="af-card-t">固定密钥 · 槽位管理</span>
            <span className="af-tag">5 个槽位</span>
            <div className="af-card-h-right">
              <Button variant="primary" size="sm">
                + 生成新密钥
              </Button>
            </div>
          </div>
          <div className="af-card-b" style={{ padding: "0 20px 10px" }}>
            <div className="af-tbl-wrap">
              <table className="af-tbl">
                <thead>
                  <tr>
                    <th style={{ width: "44px" }}>槽位</th>
                    <th>密钥</th>
                    <th>状态</th>
                    <th>最近使用</th>
                    <th style={{ width: "100px" }}>操作</th>
                    <th style={{ width: "56px" }}>启用</th>
                  </tr>
                </thead>
                <tbody>
                  <tr>
                    <td className="af-num">S1</td>
                    <td className="af-mono" style={{ fontSize: "var(--fs-12)" }}>
                      AF-7K2M-9QXC-…
                    </td>
                    <td>
                      <span className="inline-flex items-center gap-2">
                        <StatusDot state="online" />
                        生效中
                      </span>
                    </td>
                    <td className="af-num">今天 14:02</td>
                    <td>
                      <Button variant="ghost" size="sm">
                        更换密钥
                      </Button>
                    </td>
                    <td>
                      <span
                        className={switches.slot1 ? "af-switch af-switch-on" : "af-switch"}
                        role="switch"
                        aria-checked={switches.slot1 ? "true" : "false"}
                        tabIndex={0}
                        onKeyDown={(e) => {
                          if (e.key === "Enter" || e.key === " ") {
                            e.preventDefault();
                            toggleSwitch("slot1");
                          }
                        }}
                      >
                        <i></i>
                      </span>
                    </td>
                  </tr>
                  <tr>
                    <td className="af-num">S2</td>
                    <td className="af-mono" style={{ fontSize: "var(--fs-12)" }}>
                      AF-M4PD-8HKN-…
                    </td>
                    <td>
                      <span className="inline-flex items-center gap-2">
                        <StatusDot state="online" />
                        生效中
                      </span>
                    </td>
                    <td className="af-num">昨天 21:37</td>
                    <td>
                      <Button variant="ghost" size="sm">
                        更换密钥
                      </Button>
                    </td>
                    <td>
                      <span
                        className={switches.slot2 ? "af-switch af-switch-on" : "af-switch"}
                        role="switch"
                        aria-checked={switches.slot2 ? "true" : "false"}
                        tabIndex={0}
                        onKeyDown={(e) => {
                          if (e.key === "Enter" || e.key === " ") {
                            e.preventDefault();
                            toggleSwitch("slot2");
                          }
                        }}
                      >
                        <i></i>
                      </span>
                    </td>
                  </tr>
                  <tr>
                    <td className="af-num">S3</td>
                    <td
                      className="af-mono"
                      style={{ fontSize: "var(--fs-12)", color: "var(--color-text-secondary)" }}
                    >
                      AF-C29X-4TQE-…
                    </td>
                    <td>
                      <span className="inline-flex items-center gap-2">
                        <StatusDot state="offline" />
                        已禁用 · 暂停校验
                      </span>
                    </td>
                    <td className="af-num">09-15</td>
                    <td>
                      <Button variant="ghost" size="sm">
                        更换密钥
                      </Button>
                    </td>
                    <td>
                      <span
                        className={switches.slot3 ? "af-switch af-switch-on" : "af-switch"}
                        role="switch"
                        aria-checked={switches.slot3 ? "true" : "false"}
                        tabIndex={0}
                        onKeyDown={(e) => {
                          if (e.key === "Enter" || e.key === " ") {
                            e.preventDefault();
                            toggleSwitch("slot3");
                          }
                        }}
                      >
                        <i></i>
                      </span>
                    </td>
                  </tr>
                  <tr>
                    <td className="af-num">S4</td>
                    <td
                      className="af-mono"
                      style={{ fontSize: "var(--fs-11)", color: "var(--color-text-secondary)" }}
                    >
                      空槽位
                    </td>
                    <td>—</td>
                    <td>—</td>
                    <td>
                      <Button variant="ghost" size="sm">
                        放入密钥
                      </Button>
                    </td>
                    <td>
                      <span
                        className={switches.slot4 ? "af-switch af-switch-on" : "af-switch"}
                        role="switch"
                        aria-checked={switches.slot4 ? "true" : "false"}
                        tabIndex={0}
                        onKeyDown={(e) => {
                          if (e.key === "Enter" || e.key === " ") {
                            e.preventDefault();
                            toggleSwitch("slot4");
                          }
                        }}
                      >
                        <i></i>
                      </span>
                    </td>
                  </tr>
                  <tr>
                    <td className="af-num">S5</td>
                    <td
                      className="af-mono"
                      style={{ fontSize: "var(--fs-11)", color: "var(--color-text-secondary)" }}
                    >
                      空槽位
                    </td>
                    <td>—</td>
                    <td>—</td>
                    <td>
                      <Button variant="ghost" size="sm">
                        放入密钥
                      </Button>
                    </td>
                    <td>
                      <span
                        className={switches.slot5 ? "af-switch af-switch-on" : "af-switch"}
                        role="switch"
                        aria-checked={switches.slot5 ? "true" : "false"}
                        tabIndex={0}
                        onKeyDown={(e) => {
                          if (e.key === "Enter" || e.key === " ") {
                            e.preventDefault();
                            toggleSwitch("slot5");
                          }
                        }}
                      >
                        <i></i>
                      </span>
                    </td>
                  </tr>
                </tbody>
              </table>
            </div>
            <div
              style={{
                border: "1px dashed var(--color-text-secondary)",
                borderRadius: "4px",
                padding: "14px 18px",
                margin: "14px 0",
                display: "flex",
                alignItems: "center",
                gap: "14px",
                flexWrap: "wrap",
              }}
            >
              <span className="af-tag">新密钥暂存区 · 生成后出现</span>
              <span
                className="af-mono"
                style={{
                  fontSize: "var(--fs-15)",
                  fontWeight: 700,
                  letterSpacing: "1.5px",
                  color: "var(--color-text-primary)",
                }}
              >
                AF-XR8N-2QLM-VD4P-K7TC
              </span>
              <span
                className="af-mono"
                style={{ fontSize: "var(--fs-11)", color: "var(--color-text-secondary)" }}
              >
                尚未放入槽位，暂不生效
              </span>
              <div
                style={{ marginLeft: "auto", display: "flex", gap: "8px", alignItems: "center" }}
              >
                <Button variant="default" size="sm">
                  放入槽位…
                </Button>
                <Button variant="primary" size="sm">
                  放入
                </Button>
                <Button variant="ghost" size="sm">
                  丢弃
                </Button>
              </div>
            </div>
            <div className="af-annot">
              ① 槽位独立启停，禁用即暂停校验（不删除，可随时恢复）；②
              更换后旧密钥立即失效，白名单不受影响（白名单绑定本机设备而非密钥）；③
              新密钥须手动放入槽位才生效；④ 免确认 = 槽位启用 <b>且</b> 密钥正确 <b>且</b> 白名单{" "}
              <b>且</b> 本机在线
            </div>
          </div>
        </div>
      </div>

      <div
        className="af-card"
        style={{
          display: "flex",
          alignItems: "center",
          gap: "18px",
          padding: "18px 22px",
          flexWrap: "wrap",
          marginTop: "24px",
        }}
      >
        <div style={{ flex: 1, minWidth: "240px" }}>
          <span className="af-card-t">暂停接收</span>
          <div
            style={{
              fontSize: "var(--fs-12)",
              color: "var(--color-text-secondary)",
              marginTop: "6px",
            }}
          >
            暂停期间所有密钥（含全部固定密钥槽位与临时密钥）失效，对端无法发起投递
          </div>
        </div>
        <span
          className={switches.paused ? "af-switch af-switch-on" : "af-switch"}
          role="switch"
          aria-checked={switches.paused ? "true" : "false"}
          tabIndex={0}
          onKeyDown={(e) => {
            if (e.key === "Enter" || e.key === " ") {
              e.preventDefault();
              toggleSwitch("paused");
            }
          }}
        >
          <i></i>
        </span>
        <span className="af-tag">未暂停 · 正常待命中</span>
      </div>

      <div className="af-card" style={{ marginTop: "24px" }}>
        <div className="af-card-h">
          <span className="af-card-t">发送端白名单</span>
          <span className="af-card-d">
            固定密钥免确认的强制叠加项 · 绑定设备公钥指纹而非设备名 / IP
          </span>
          <div className="af-card-h-right">
            <Button variant="primary" size="sm">
              + 录入设备指纹
            </Button>
          </div>
        </div>
        <div className="af-card-b" style={{ padding: "0 20px 10px" }}>
          <div className="af-tbl-wrap">
            <table className="af-tbl">
              <thead>
                <tr>
                  <th>设备名</th>
                  <th>平台</th>
                  <th>公钥指纹</th>
                  <th>最近投递</th>
                  <th>状态</th>
                  <th style={{ width: "100px" }}>操作</th>
                </tr>
              </thead>
              <tbody>
                <tr>
                  <td>
                    <b>WIN-OFFICE-BJ</b>
                  </td>
                  <td>
                    <span className="af-tag">Windows</span>
                  </td>
                  <td className="af-mono" style={{ fontSize: "var(--fs-12)" }}>
                    3F:9A:C2:8E:…
                  </td>
                  <td className="af-num">今天 14:02</td>
                  <td>
                    <span className="inline-flex items-center gap-2">
                      <StatusDot state="online" />
                      已授权
                    </span>
                  </td>
                  <td>
                    <Button variant="ghost" size="sm">
                      移除
                    </Button>
                  </td>
                </tr>
                <tr>
                  <td>
                    <b>Lab-WS-01</b>
                  </td>
                  <td>
                    <span className="af-tag">Windows</span>
                  </td>
                  <td className="af-mono" style={{ fontSize: "var(--fs-12)" }}>
                    7C:21:99:0B:…
                  </td>
                  <td className="af-num">今天 11:20</td>
                  <td>
                    <span className="inline-flex items-center gap-2">
                      <StatusDot state="online" />
                      已授权
                    </span>
                  </td>
                  <td>
                    <Button variant="ghost" size="sm">
                      移除
                    </Button>
                  </td>
                </tr>
                <tr>
                  <td
                    colSpan={6}
                    className="af-mono"
                    style={{ fontSize: "var(--fs-12)", lineHeight: 2 }}
                  >
                    非白名单设备即使密钥正确，也一律降级为人工确认（不直接拒绝）·
                    变更即时生效，不影响进行中会话
                  </td>
                </tr>
              </tbody>
            </table>
          </div>
        </div>
      </div>
    </section>
  );
}
