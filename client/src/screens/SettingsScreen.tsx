import { useEffect, useState } from "react";
import StatusDot from "../components/ui/StatusDot";
import {
  getServerBase,
  getSettings,
  isTauri,
  onPresenceStatus,
  presenceStatus,
  setSettings,
  toCmdError,
  toggleAutostart,
} from "../lib/api/invoke";
import { maskSids } from "../lib/format";
import { codeText } from "../lib/copy";

/* 设置屏 · 发送端（UR-03 T2 真化）：服务器卡=地址+在线两行真源；镜像缓存卡/传输
   参数卡无源整卡移除（D6：值不可证=不展示）；连接与路径卡保留 strictDirect/
   autostart 两真开关，4 个无持久化源开关移除（规划中 annot 承接）。 */
export function SettingsScreen() {
  const [strictDirect, setStrictDirect] = useState(false);
  const [autostart, setAutostart] = useState(false);
  const [autoResume, setAutoResume] = useState(true);
  const [serverHost, setServerHost] = useState<string | null>(null);
  const [online, setOnline] = useState<boolean | null>(null);
  // UI-01：开关乐观置位失败时的行内错误短码（null=无错；回滚语义见 plan UI-01）
  const [errCode, setErrCode] = useState<string | null>(null);

  useEffect(() => {
    if (!isTauri()) return;
    void getSettings().then((s) => {
      setStrictDirect(s.strict_direct);
      setAutostart(s.autostart ?? false);
      setAutoResume(s.auto_resume);
    });
    void getServerBase()
      .then((b) => {
        try {
          setServerHost(new URL(b).host);
        } catch {
          setServerHost(b);
        }
      })
      .catch(() => {});
    void presenceStatus().then((p) => setOnline(p.online));
    const sub = onPresenceStatus((p) => setOnline(p.online));
    return () => {
      void sub.then((u) => u());
    };
  }, []);

  // F4（RB-02）：键联合扩三键——row→key 改显式传参（禁 label 字符串比对：
  // 新行漏配映射会落 else 臂误触 toggleAutostart=OS 自启注册，编译门抓不住）
  const toggleSwitch = (key: "strictDirect" | "autostart" | "autoResume") => {
    // 新操作先清陈旧错误：错误短码只描述最近一次开关操作的结果
    setErrCode(null);
    if (key === "strictDirect") {
      const next = !strictDirect;
      setStrictDirect(next);
      // 对象形（RB-02 F7）：只传本键，Rust 侧 None 不覆写其余字段
      if (isTauri())
        void setSettings({ strict_direct: next })
          .then(() => setErrCode(null))
          .catch((e) => {
            // 失败回滚乐观置位 + 行内短码（转换沿 U3：toCmdError+maskSids，SessionCard 先例；回滚语义见 plan UI-01）
            setStrictDirect(!next);
            const err = toCmdError(e);
            setErrCode(`${codeText(err.code)}：${maskSids(err.message)}`);
          });
    } else if (key === "autoResume") {
      const next = !autoResume;
      setAutoResume(next);
      if (isTauri())
        void setSettings({ auto_resume: next })
          .then(() => setErrCode(null))
          .catch((e) => {
            setAutoResume(!next);
            const err = toCmdError(e);
            setErrCode(`${codeText(err.code)}：${maskSids(err.message)}`);
          });
    } else {
      const next = !autostart;
      setAutostart(next);
      if (isTauri())
        void toggleAutostart(next)
          .then(() => setErrCode(null))
          .catch((e) => {
            setAutostart(!next);
            const err = toCmdError(e);
            setErrCode(`${codeText(err.code)}：${maskSids(err.message)}`);
          });
    }
  };

  type SwitchKey = "strictDirect" | "autostart" | "autoResume";

  const row = (label: string, on: boolean, desc: string, key: SwitchKey) => (
    <tr>
      <td>{label}</td>
      <td style={{ fontSize: "var(--fs-13)" }}>{desc}</td>
      <td>
        <span
          className={on ? "af-switch af-switch-on" : "af-switch"}
          role="switch"
          aria-label={label}
          aria-checked={on ? "true" : "false"}
          tabIndex={0}
          onKeyDown={(e) => {
            if (e.key === "Enter" || e.key === " ") {
              e.preventDefault();
              toggleSwitch(key);
            }
          }}
          onClick={() => toggleSwitch(key)}
        >
          <i></i>
        </span>
      </td>
    </tr>
  );

  return (
    <section>
      <div className="af-page-title">设置 · 发送端</div>
      <div className="af-page-desc">服务器接入与路径策略。开关即改即生效（壳内持久化）。</div>

      <div className="af-g2">
        <div className="af-card" style={{ marginBottom: 0 }}>
          <div className="af-card-h">
            <span className="af-card-t">服务器连接</span>
          </div>
          <div className="af-card-b">
            <dl className="af-kv">
              <dt>服务端地址</dt>
              <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
                {serverHost ?? "—"}
              </dd>
              <dt>连通状态</dt>
              <dd className="inline-flex items-center gap-2">
                {/* null 三分支：presence 未回包=pending 半填充（勿与「未连接」失败态混淆） */}
                <StatusDot state={online === null ? "pending" : online ? "online" : "offline"} />
                {online === null ? "连接中" : online ? "已连接（心跳保活）" : "未连接"}
              </dd>
            </dl>
            <div className="af-annot" style={{ marginTop: "var(--space-14)" }}>
              地址由首次引导的注册流程写入本机身份档；连接状态来自 presence 心跳。
            </div>
          </div>
        </div>

        <div className="af-card" style={{ marginBottom: 0 }}>
          <div className="af-card-h">
            <span className="af-card-t">连接与路径</span>
          </div>
          <div className="af-card-b" style={{ padding: "0 var(--space-20) var(--space-10)" }}>
            <div className="af-tbl-wrap">
              <table className="af-tbl">
                <thead>
                  <tr>
                    <th>选项</th>
                    <th>当前值</th>
                    <th style={{ width: "64px" }}>开关</th>
                  </tr>
                </thead>
                <tbody>
                  {row(
                    "严格直连模式",
                    strictDirect,
                    "禁止中继兜底，直连失败明确报错",
                    "strictDirect",
                  )}
                  {row(
                    "自动续传",
                    autoResume,
                    "断链重连后自动继续未完成的传输（收发双侧）",
                    "autoResume",
                  )}
                  {row("开机自启", autostart, "系统登录后自动启动 AeroFold 常驻接收", "autostart")}
                </tbody>
              </table>
            </div>
            {errCode !== null && (
              <span
                className="af-mono"
                style={{
                  display: "block",
                  marginTop: "var(--space-8)",
                  fontSize: "var(--fs-11)",
                  color: "var(--color-state-danger)",
                }}
              >
                {errCode}
              </span>
            )}
            <div className="af-annot">
              严格模式：禁用中继兜底，直连失败即停止（并给出原因与「可关闭严格模式」提示）。
            </div>
            <div className="af-annot">
              保活双阈值：探测 15 s / 判死 30 s（RFC 7675）；建链总预算 10 s。
            </div>
            <div className="af-annot">
              IPv6 机会性路径、UDP 端口轮换、控制帧冗余、回切策略：随直连/路径优化批提供（规划中）。
            </div>
          </div>
        </div>
      </div>
    </section>
  );
}
