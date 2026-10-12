import { useEffect, useState } from "react";
import StatusDot from "../components/ui/StatusDot";
import Button from "../components/ui/Button";
import {
  checkupRun,
  getServerBase,
  getSettings,
  isTauri,
  onCheckupProgress,
  onPresenceStatus,
  presenceStatus,
  setSettings,
  toCmdError,
  toggleAutostart,
  isMobile,
  requestNotifPermission,
  type CheckupLayerADto,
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
  // AN-06 T3（CTR-A5）：POST_NOTIFICATIONS 重试结果短讯（设置页重试面）
  const [notifPerm, setNotifPerm] = useState<string | null>(null);
  const onRetryNotif = () => {
    setNotifPerm(null);
    void requestNotifPermission()
      .then((granted) => setNotifPerm(granted ? "已授权" : "已拒绝（传输不受影响）"))
      .catch(() => setNotifPerm("请求失败"));
  };
  // AN-06 定案（裁定 C）：平台探测单源 is_mobile——移动端隐藏 autostart 开关
  // （GC-A5 诚实形态：无 OS 对应物即不展示，禁留假开关面）
  const [mobile, setMobile] = useState(false);
  // Layer A 自检（PC-02 C7 设置页腿，壳 session_id 空=Layer A-only 语义单源）：
  // running 探测态 + 画像结果 + 行内错误面；进度订阅仅活本次 run（CheckupScreen 同形）
  const [aPhase, setAPhase] = useState<"idle" | "running" | "done" | "error">("idle");
  const [aState, setAState] = useState<string | null>(null);
  const [aResult, setAResult] = useState<CheckupLayerADto | null>(null);
  const [aErr, setAErr] = useState<string | null>(null);

  const runLayerA = () => {
    if (!isTauri() || aPhase === "running") return;
    setAPhase("running");
    setAState(null);
    setAResult(null);
    setAErr(null);
    let alive = true;
    let unlisten: (() => void) | null = null;
    void onCheckupProgress((p) => {
      if (p.layer === "A") setAState(p.state);
    }).then((u) => {
      if (alive) unlisten = u;
      else u();
    });
    // 卸订收口非 IIFE 内联（unlisten 收窄问题，CheckupScreen finishRun 同源注记）
    const finish = () => {
      alive = false;
      unlisten?.();
    };
    void checkupRun("", false)
      .then((dto) => {
        setAResult(dto.layer_a);
        setAPhase("done");
      })
      .catch((e) => {
        const ce = toCmdError(e);
        // 取消同义归位 idle（本腿无取消钮，防御 CHECKUP_CANCELLED 残留为错面）
        if (ce.code === "CHECKUP_CANCELLED") setAPhase("idle");
        else {
          setAErr(`${codeText(ce.code)}：${maskSids(ce.message)}`);
          setAPhase("error");
        }
      })
      .finally(finish);
  };

  useEffect(() => {
    if (!isTauri()) return;
    void isMobile()
      .then(setMobile)
      .catch(() => {});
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
                  {/* AN-06 定案：autostart 移动端无 OS 注册面，隐藏开关（GC-A5） */}
                  {!mobile &&
                    row("开机自启", autostart, "系统登录后自动启动 AeroFold 常驻接收", "autostart")}
                  {/* AN-06 T3（CTR-A5）：POST_NOTIFICATIONS 设置页重试（移动端）——
                      首传前壳已自动请求一次；拒绝=降级无通知 FGS，**不阻断传输** */}
                  {mobile && (
                    <tr>
                      <td>系统通知权限</td>
                      <td style={{ fontSize: "var(--fs-13)" }}>
                        传输进度与「取消」按钮的通知需要此权限；拒绝不影响传输本身
                      </td>
                      <td>
                        <Button size="sm" variant="ghost" onClick={onRetryNotif}>
                          请求权限
                        </Button>
                        {notifPerm !== null && (
                          <span
                            className="af-mono"
                            style={{
                              marginLeft: "var(--space-8)",
                              fontSize: "var(--fs-11)",
                              color: "var(--color-text-secondary)",
                            }}
                          >
                            {notifPerm}
                          </span>
                        )}
                      </td>
                    </tr>
                  )}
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

      {/* Layer A 自检入口（PC-02 C7，FR-9.4 无需对端注册前可用）：仅本机画像零带宽探针，
          不占带宽无 transferring 闸；进度/结果行内呈现（诊断接口=壳 checkup_run 空会话腿） */}
      <div className="af-card" style={{ marginTop: "var(--space-18)" }}>
        <div className="af-card-h">
          <span className="af-card-t">本机网络画像自检</span>
          <span className="af-card-d">Layer A · 无需对端 · 数秒完成</span>
        </div>
        <div className="af-card-b">
          <div style={{ display: "flex", gap: "var(--space-14)", alignItems: "center" }}>
            <Button
              variant="default"
              data-demo="layer-a-run"
              disabled={!isTauri() || aPhase === "running"}
              onClick={runLayerA}
            >
              {aPhase === "running" ? "探测中…" : aPhase === "done" ? "重新自检" : "运行自检"}
            </Button>
            {aState !== null && aPhase !== "idle" && (
              <b>
                Layer A：
                {aState === "running"
                  ? "探测中"
                  : aState === "ok"
                    ? "正常"
                    : aState === "degraded"
                      ? "受限"
                      : "失败"}
              </b>
            )}
          </div>
          {aPhase === "error" && aErr !== null && (
            <div
              role="alert"
              style={{
                marginTop: "var(--space-10)",
                color: "var(--color-state-danger)",
                fontSize: "var(--fs-13)",
              }}
            >
              {aErr}
            </div>
          )}
          {aResult !== null && (
            <dl className="af-kv" style={{ marginTop: "var(--space-14)" }}>
              <dt>UDP 出站</dt>
              <dd className="inline-flex items-center gap-2">
                <StatusDot state={aResult.udp_outbound ? "online" : "offline"} />
                {aResult.udp_outbound ? "通" : "停"}
              </dd>
              <dt>NAT 类型</dt>
              <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
                {aResult.nat_type}
                {aResult.cgnat && (
                  <span className="af-tag" style={{ marginLeft: "var(--space-8)" }}>
                    CGNAT
                  </span>
                )}
              </dd>
              <dt>MTU</dt>
              <dd className="af-num">{aResult.mtu === null ? "—" : aResult.mtu}</dd>
              <dt>信令 RTT</dt>
              <dd className="af-num">
                {aResult.signaling_rtt_ms === null ? "—" : `${aResult.signaling_rtt_ms} ms`}
              </dd>
              <dt>默认路由</dt>
              <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
                {aResult.default_route ?? "—"}
              </dd>
            </dl>
          )}
          <div className="af-annot" style={{ marginTop: "var(--space-12)" }}>
            仅探测本机出网能力与 NAT 形态，不含带宽实测；完整体检（路径+带宽）见「链路体检」页。
          </div>
        </div>
      </div>
    </section>
  );
}
