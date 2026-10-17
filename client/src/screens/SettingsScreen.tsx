import { useEffect, useState } from "react";
import StatusDot from "../components/ui/StatusDot";
import Button from "../components/ui/Button";
import { ServerAddressCard } from "../components/ui/ServerAddressCard";
import {
  checkupRun,
  getSettings,
  isTauri,
  onCheckupProgress,
  setSettings,
  toCmdError,
  toggleAutostart,
  isMobile,
  requestNotifPermission,
  type CheckupLayerADto,
} from "../lib/api/invoke";
import { maskSids } from "../lib/format";
import { codeText } from "../lib/copy";

/* 设置屏 · 发送端（UR-03 T2 真化）：服务器卡=ServerAddressCard 单件（AN-10 T2 起
   地址可编辑+来源标注）；镜像缓存卡/传输参数卡无源整卡移除（D6：值不可证=不展示）；
   连接与路径卡 strictDirect 真开关改直连模式三选（T3/C7：仅中继/优先直连/仅直连，
   radio 每次双键写入 strict_direct+prefer_direct），autostart 真开关保留，4 个无
   持久化源开关移除（规划中 annot 承接）。 */
export function SettingsScreen() {
  const [strictDirect, setStrictDirect] = useState(false);
  // 机会式直连（T3/C2）：true=非严格档先试局域网直连、失败回中继（F 回退 T4 接线）；
  // 存档缺字段 Rust 侧 serde default-fn 补 true（Ruling-5 默认能走就走）
  const [preferDirect, setPreferDirect] = useState(true);
  const [autostart, setAutostart] = useState(false);
  const [autoResume, setAutoResume] = useState(true);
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
      setPreferDirect(s.prefer_direct);
      setAutostart(s.autostart ?? false);
      setAutoResume(s.auto_resume);
    });
  }, []);

  // F4（RB-02）：row→key 改显式传参（禁 label 字符串比对：新行漏配映射会落 else 臂
  // 误触 toggleAutostart=OS 自启注册，编译门抓不住）；T3 strictDirect 键移除（该行
  // 改直连模式三选走 selectMode 双键写入），键联合收两键
  const toggleSwitch = (key: "autostart" | "autoResume") => {
    // 新操作先清陈旧错误：错误短码只描述最近一次开关操作的结果
    setErrCode(null);
    if (key === "autoResume") {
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

  type SwitchKey = "autostart" | "autoResume";

  // 直连模式显示映射（T3/C7/Ruling-2）：strict=true → 仅直连（strict 赢，prefer 不参
  // 与解析）；else prefer=true → 优先直连；else → 仅中继
  const directMode: "relayOnly" | "preferDirect" | "directOnly" = strictDirect
    ? "directOnly"
    : preferDirect
      ? "preferDirect"
      : "relayOnly";

  // 直连模式三选写入（T3/Ruling-2）：radio 每次写双键（setSettings 一次 patch 两键）
  // ——仅中继 (false,false)／优先直连 (false,true)／仅直连 (true,true)；仅直连写
  // prefer=true 保持「切回优先直连」恢复默认档，显示映射 (true,*) 恒显示仅直连故往返稳定
  const selectMode = (mode: "relayOnly" | "preferDirect" | "directOnly") => {
    const next =
      mode === "relayOnly"
        ? { strict: false, prefer: false }
        : mode === "preferDirect"
          ? { strict: false, prefer: true }
          : { strict: true, prefer: true };
    // 新操作先清陈旧错误（toggleSwitch 同语义）：错误短码只描述最近一次操作
    setErrCode(null);
    setStrictDirect(next.strict);
    setPreferDirect(next.prefer);
    // 对象形（RB-02 F7）：双键同 patch，Rust 侧 None 不覆写其余字段
    if (isTauri())
      void setSettings({ strict_direct: next.strict, prefer_direct: next.prefer })
        .then(() => setErrCode(null))
        .catch((e) => {
          // 失败回滚乐观置位 + 行内短码（原 strictDirect 开关臂承接至此；转换沿 U3：
          // toCmdError+maskSids，SessionCard 先例）
          setStrictDirect(!next.strict);
          setPreferDirect(!next.prefer);
          const err = toCmdError(e);
          setErrCode(`${codeText(err.code)}：${maskSids(err.message)}`);
        });
  };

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
        {/* 服务器连接卡（AN-10 T2 单件化：地址可编辑+保存/恢复默认+来源标注） */}
        <ServerAddressCard />

        <div className="af-card" style={{ marginBottom: 0 }}>
          <div className="af-card-h">
            <span className="af-card-t">连接与路径</span>
          </div>
          <div className="af-card-b" style={{ padding: "0 var(--space-20) var(--space-10)" }}>
            {/* 直连模式三选（T3/C7）：原「严格直连模式」开关行替换——原生 radio 组
                name 唯一（CheckupScreen checkup-tier 同形），双键写入映射 Ruling-2 */}
            <div
              role="radiogroup"
              aria-label="直连模式"
              style={{ paddingTop: "var(--space-12)", paddingBottom: "var(--space-10)" }}
            >
              <div style={{ fontSize: "var(--fs-13)", fontWeight: 600, marginBottom: "var(--space-6)" }}>
                直连模式
              </div>
              <div style={{ display: "flex", gap: "var(--space-24)", flexWrap: "wrap" }}>
                <label style={{ display: "flex", alignItems: "center", gap: "var(--space-8)" }}>
                  <input
                    type="radio"
                    name="direct-mode"
                    checked={directMode === "relayOnly"}
                    onChange={() => selectMode("relayOnly")}
                  />
                  仅中继
                </label>
                <label style={{ display: "flex", alignItems: "center", gap: "var(--space-8)" }}>
                  <input
                    type="radio"
                    name="direct-mode"
                    checked={directMode === "preferDirect"}
                    onChange={() => selectMode("preferDirect")}
                  />
                  优先直连
                </label>
                <label style={{ display: "flex", alignItems: "center", gap: "var(--space-8)" }}>
                  <input
                    type="radio"
                    name="direct-mode"
                    checked={directMode === "directOnly"}
                    onChange={() => selectMode("directOnly")}
                  />
                  仅直连
                </label>
              </div>
            </div>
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
              仅直连=严格模式：禁用中继兜底，直连失败即停止（并给出原因与「可切换模式」提示）；
              优先直连=先试局域网直连，未达自动回中继（降级叙事可见）。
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
