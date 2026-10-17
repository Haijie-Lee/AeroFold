import { useEffect, useState } from "react";
import StatusDot from "../components/ui/StatusDot";
import Button from "../components/ui/Button";
import ConfirmDialog from "../components/ui/ConfirmDialog";
import SessionCard from "../components/session/SessionCard";
import {
  allowlistAdd,
  allowlistDelete,
  allowlistList,
  getMe,
  getServerBase,
  isTauri,
  keysCreateFixed,
  keysList,
  keyCopyCurrent,
  keyRotateNow,
  meSetReceivingPaused,
  onKeyRotated,
  toCmdError,
  type AllowlistEntryInfo,
  type KeyCreateFixedResult,
  type KeyRotatedPayload,
  type KeySlotInfo,
} from "../lib/api/invoke";
import { useSessionStore } from "../state/store";
import { codeText } from "../lib/copy";

/* 接收屏：hifi.html #sub-standby 满配展示态 1:1 重建。
   U-R-03 起接收侧静态壳按 plan 逐卡实化（发送侧零动）：白名单卡（T2）isTauri 分支
   真数据（GET/POST/DELETE /api/v1/allowlist），浏览器分支保留静态壳——client-mock
   无 allowlist 端点（reconcile/registry.go 仅登记「接收端域」），浏览器真数据必 404，
   双态不沿用 SendScreen「数据层共用」模式（其成立前提=mock 有对位端点）。临时密钥卡
   （T3）isTauri 分支实化（key-rotated 事件→组件态倒计时/复制/手动刷新）。固定密钥
   槽位卡（2026-09-28 hotfix 七段 B）isTauri 分支实化（keys_list 投影 + keys_create_fixed
   一次性明文——原 S1-S5 假行与无 onClick 假按钮清场，浏览器线静态保留）；暂停接收卡
   （批 0 T4）isTauri 分支实化（GET/PATCH /me 的 receiving_paused，乐观更新+失败回滚），
   浏览器线静态保留（原暂停卡 JSX 原样内迁 PauseCardStatic）。 */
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
        {/* 临时密钥卡（U-R-03 T3）：isTauri 实化（key-rotated 事件源）/ 浏览器静态壳 */}
        {isTauri() ? (
          <TempKeyCardLive />
        ) : (
          <TempKeyCardStatic switches={switches} onToggle={() => toggleSwitch("autoRefresh")} />
        )}

        {/* 固定密钥槽位卡（2026-09-28 hotfix 七段 B）：isTauri 真数据（keys_list 投影 +
           keys_create_fixed 一次性明文，S1-S5 假行与无 onClick 假按钮清场）/ 浏览器线
           保留原静态壳（demo 面，JSX 原样） */}
        {isTauri() ? (
          <SlotCardLive />
        ) : (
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
            <div className="af-card-b" style={{ padding: "0 var(--space-20) var(--space-10)" }}>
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
                          aria-label="密钥槽位 1 开关"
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
                          aria-label="密钥槽位 2 开关"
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
                          aria-label="密钥槽位 3 开关"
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
                          aria-label="密钥槽位 4 开关"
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
                          aria-label="密钥槽位 5 开关"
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
                  padding: "var(--space-14) var(--space-18)",
                  margin: "var(--space-14) 0",
                  display: "flex",
                  alignItems: "center",
                  gap: "var(--space-14)",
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
                  style={{
                    marginLeft: "auto",
                    display: "flex",
                    gap: "var(--space-8)",
                    alignItems: "center",
                  }}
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
        )}
      </div>

      <SessionCard />

      {/* 暂停接收卡（批 0 T4）：isTauri 实化（GET/PATCH /me 接真，乐观更新+失败回滚）/
         浏览器线保留原静态壳（demo 面，JSX 原样内迁） */}
      {isTauri() ? (
        <PauseCardLive />
      ) : (
        <PauseCardStatic switches={switches} onToggle={() => toggleSwitch("paused")} />
      )}

      {/* 白名单卡（U-R-03 T2）：isTauri 真数据 / 浏览器保留静态壳（demo 面，JSX 原样） */}
      {isTauri() ? <AllowlistCardLive /> : <AllowlistCardStatic />}
    </section>
  );
}

/* 浏览器/demo 分支静态壳：原白名单卡 JSX 原样内迁（demo 线零改动面） */
function AllowlistCardStatic() {
  return (
    <div className="af-card" style={{ marginTop: "var(--space-24)" }}>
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
      <div className="af-card-b" style={{ padding: "0 var(--space-20) var(--space-10)" }}>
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
  );
}

/* 白名单卡实化分支（U-R-03 T2，契约 §3.4）：数据源 = GET/POST/DELETE /api/v1/allowlist。
   2026-09-28 hotfix 十段：原 rest.ts 三封装 apiFetch 在壳内对公网 base 跨源确定性必挂
  （U-C-01 T9 判例，GUI「TypeError: Failed to fetch」实证）——整面切壳内 allowlist_*
   invoke（401 自愈在 Rust authed 统一层，server 基址唯一源 getServerBase，SlotCardLive
   同判例）。列取实文四字段（sender_device_id/fingerprint 缩略 8 位/last_delivered_at/
   操作）——静态壳的设备名/平台/状态列在契约载荷无源，不伪造。移除确认 = 行内两击
  （首击置 confirmId 换「确认移除」，再击执行）；录入表单前端校验文案逐字对齐
   allowlist.go 400 面（:139/:142/:145 三条 literal）。 */
function AllowlistCardLive() {
  const [entries, setEntries] = useState<AllowlistEntryInfo[] | null>(null);
  const [cursor, setCursor] = useState("");
  const [loadErr, setLoadErr] = useState<string | null>(null);
  const [formOpen, setFormOpen] = useState(false);
  const [sender, setSender] = useState("");
  const [fingerprint, setFingerprint] = useState("");
  const [formErr, setFormErr] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [confirmId, setConfirmId] = useState<string | null>(null);
  // 列表拉取 in-flight 态（终审 P3）：加载更多连点防重发的第一道守卫
  const [loading, setLoading] = useState(false);

  const loadPage = (c: string) => {
    // in-flight 守卫只拦追加分页（c 非空 =「加载更多」）：c 为空的变更后刷新不被
    // 吞——刷新与在途追加任意交错，经下方 Map 去重均收敛到无重复的 server 真相
    if (c !== "" && loading) return;
    setLoading(true);
    void getServerBase()
      .then((server) => allowlistList(server, c))
      .then((r) => {
        // cursor 非空 = 加载更多追加；空 = 首页/变更后刷新整表。追加前按
        // sender_device_id Map 去重（第二道）：翻页与服务端写入竞态下同键重复行
        // 在渲染前滤除；Map 保插入序 → keep-first，旧页序不动
        setEntries((prev) => {
          if (!c) return r.entries;
          const seen = new Map<string, AllowlistEntryInfo>();
          for (const e of [...(prev ?? []), ...r.entries]) {
            if (!seen.has(e.sender_device_id)) seen.set(e.sender_device_id, e);
          }
          return [...seen.values()];
        });
        setCursor(r.cursor);
        setLoadErr(null);
      })
      // invoke reject（CmdError）须取 code+message：String(e) 落 "[object Object]"
      .catch((e) => setLoadErr(cmdErrMsg(e)))
      .finally(() => setLoading(false));
  };

  useEffect(() => {
    loadPage("");
  }, []);

  const submit = () => {
    // 文案逐字 = allowlist.go writeError message（:139/:142/:145）——前端先行拦下
    // 同一 400 面，文案不二义
    if (sender === "") {
      setFormErr("sender_device_id is required");
      return;
    }
    if (!/^[A-Za-z0-9_-]+$/.test(sender)) {
      setFormErr("sender_device_id contains invalid characters");
      return;
    }
    if (!/^[0-9a-f]{64}$/.test(fingerprint)) {
      setFormErr("public_key_fingerprint must be 64 lowercase hex characters");
      return;
    }
    setFormErr(null);
    setBusy(true);
    void getServerBase()
      .then((server) => allowlistAdd(server, sender, fingerprint))
      .then(() => {
        setSender("");
        setFingerprint("");
        setFormOpen(false);
        loadPage("");
      })
      .catch((e) => setFormErr(cmdErrMsg(e)))
      .finally(() => setBusy(false));
  };

  const remove = (deviceId: string) => {
    if (confirmId !== deviceId) {
      setConfirmId(deviceId); // 首击仅置确认位（换行内按钮文案），不发生请求
      return;
    }
    setConfirmId(null);
    setBusy(true);
    void getServerBase()
      .then((server) => allowlistDelete(server, deviceId))
      .then(() => loadPage(""))
      .catch((e) => setLoadErr(cmdErrMsg(e)))
      .finally(() => setBusy(false));
  };

  return (
    <div className="af-card" style={{ marginTop: "var(--space-24)" }}>
      <div className="af-card-h">
        <span className="af-card-t">发送端白名单</span>
        <span className="af-card-d">
          固定密钥免确认的强制叠加项 · 绑定设备公钥指纹而非设备名 / IP
        </span>
        <div className="af-card-h-right">
          <Button
            variant="primary"
            size="sm"
            onClick={() => {
              setFormOpen(!formOpen);
              setFormErr(null);
            }}
          >
            {formOpen ? "收起录入" : "+ 录入设备指纹"}
          </Button>
        </div>
      </div>
      <div className="af-card-b" style={{ padding: "0 var(--space-20) var(--space-10)" }}>
        {formOpen && (
          <div
            style={{
              border: "1px dashed var(--color-text-secondary)",
              borderRadius: "4px",
              padding: "var(--space-14) var(--space-18)",
              margin: "var(--space-14) 0",
              display: "flex",
              gap: "var(--space-10)",
              alignItems: "center",
              flexWrap: "wrap",
            }}
          >
            <input
              className="af-input"
              style={{ flex: "1", minWidth: "160px", fontSize: "var(--fs-12)" }}
              placeholder="sender_device_id（发送端设备号）"
              value={sender}
              onChange={(e) => setSender(e.target.value.trim())}
            />
            <input
              className="af-input af-mono"
              style={{ flex: "2", minWidth: "280px", fontSize: "var(--fs-12)" }}
              placeholder="public_key_fingerprint（64 位小写 hex）"
              value={fingerprint}
              onChange={(e) => setFingerprint(e.target.value.trim())}
            />
            <Button variant="default" size="sm" disabled={busy} onClick={submit}>
              {busy ? "提交中…" : "录入"}
            </Button>
          </div>
        )}
        {formErr && (
          <div className="af-alert af-alert-warn" style={{ margin: "0 0 var(--space-14)" }}>
            <div className="af-alert-t">录入被拒</div>
            <div className="af-alert-b af-mono" style={{ fontSize: "var(--fs-12)" }}>
              {formErr}
            </div>
          </div>
        )}
        {loadErr && (
          <div className="af-alert af-alert-warn" style={{ margin: "0 0 var(--space-14)" }}>
            <div className="af-alert-t">白名单加载失败</div>
            <div className="af-alert-b af-mono" style={{ fontSize: "var(--fs-12)" }}>
              {loadErr}
            </div>
          </div>
        )}
        <div className="af-tbl-wrap">
          <table className="af-tbl">
            <thead>
              <tr>
                <th>设备</th>
                <th>公钥指纹</th>
                <th>最近投递</th>
                <th style={{ width: "120px" }}>操作</th>
              </tr>
            </thead>
            <tbody>
              {entries === null ? (
                <tr>
                  <td colSpan={4} className="af-mono" style={{ fontSize: "var(--fs-12)" }}>
                    加载中…
                  </td>
                </tr>
              ) : entries.length === 0 ? (
                <tr>
                  <td colSpan={4} className="af-mono" style={{ fontSize: "var(--fs-12)" }}>
                    白名单为空 · 非白名单设备将一律走人工确认
                  </td>
                </tr>
              ) : (
                entries.map((e) => (
                  <tr key={e.sender_device_id}>
                    <td>
                      <b className="af-mono" style={{ fontSize: "var(--fs-12)" }}>
                        {e.sender_device_id}
                      </b>
                    </td>
                    <td className="af-mono" style={{ fontSize: "var(--fs-12)" }}>
                      {e.fingerprint.slice(0, 8)}…
                    </td>
                    <td className="af-num">{fmtDelivered(e.last_delivered_at)}</td>
                    <td>
                      <Button
                        variant="ghost"
                        size="sm"
                        disabled={busy}
                        onClick={() => remove(e.sender_device_id)}
                      >
                        {confirmId === e.sender_device_id ? "确认移除" : "移除"}
                      </Button>
                    </td>
                  </tr>
                ))
              )}
              <tr>
                <td
                  colSpan={4}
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
        {cursor !== "" && (
          <div
            style={{
              display: "flex",
              justifyContent: "center",
              padding: "var(--space-6) 0 var(--space-14)",
            }}
          >
            <Button
              variant="ghost"
              size="sm"
              disabled={busy || loading}
              onClick={() => loadPage(cursor)}
            >
              加载更多
            </Button>
          </div>
        )}
      </div>
    </div>
  );
}

/* 最近投递格式化：null（无会话）→ —；RFC3339 → 本地时区可读形态；坏值原样显
   （禁伪造占位日期）。 */
function fmtDelivered(iso: string | null): string {
  if (iso === null) return "—";
  const d = new Date(iso);
  return Number.isNaN(d.getTime()) ? iso : d.toLocaleString();
}

/* 浏览器/demo 分支静态壳：原临时密钥卡 JSX 原样内迁（demo 线零改动面；自动刷新
   开关保持 D-24 演示交互，开关态由父组件传入） */
function TempKeyCardStatic({
  switches,
  onToggle,
}: {
  switches: { autoRefresh: boolean };
  onToggle: () => void;
}) {
  return (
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
        <div style={{ display: "flex", gap: "var(--space-28)", alignItems: "center" }}>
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
                  marginTop: "var(--space-2)",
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
                margin: "var(--space-8) 0 var(--space-14)",
              }}
            >
              TTL 10 分钟（可调 1–60 分钟）
            </div>
            <div style={{ display: "flex", gap: "var(--space-10)", flexWrap: "wrap" }}>
              <Button variant="default" size="sm">
                复制
              </Button>
              <Button variant="default" size="sm">
                手动刷新
              </Button>
            </div>
          </div>
        </div>
        <div
          style={{
            display: "flex",
            justifyContent: "space-between",
            alignItems: "center",
            marginTop: "var(--space-18)",
            padding: "var(--space-14) var(--space-18)",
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
                marginTop: "var(--space-3)",
              }}
            >
              开启时剩余 ≤ 120 s 自动轮换 · 旧密钥宽限 120 s
            </div>
          </div>
          <span
            className={switches.autoRefresh ? "af-switch af-switch-on" : "af-switch"}
            role="switch"
            aria-label="自动刷新密钥开关"
            aria-checked={switches.autoRefresh ? "true" : "false"}
            tabIndex={0}
            onKeyDown={(e) => {
              if (e.key === "Enter" || e.key === " ") {
                e.preventDefault();
                onToggle();
              }
            }}
          >
            <i></i>
          </span>
        </div>
        <div className="af-alert af-alert-warn" style={{ margin: "var(--space-16) 0 0" }}>
          <div className="af-alert-t">轮换状态：自动轮换已暂停</div>
          <div className="af-alert-b">
            存在待确认 /
            进行中会话时暂停轮换，避免「用户正念密钥，界面却换了」。关闭自动刷新后仅到期失效，不自动生成新密钥。
          </div>
        </div>
      </div>
    </div>
  );
}

/* 临时密钥卡实化分支（U-R-03 T3，C-4/F4）：数据源 = key-rotated 事件（后台轮换与
   key_rotate_now 手动刷新共用面）→ 组件态 {plaintext,prefix,expires_at}——G4：明文
   禁入 store 长驻/日志，组件卸载即随态销毁（切视图回来显示空、复制走壳内缓存面，
   为钉定机制的设计代价，已报备）。倒计时 = expires_at（权威）− 本地钟（1s tick 展示
   折算）；环进度以「事件到达时刻≈新钥签发时刻」近似 TTL 全长（载荷无签发时刻字段）。
   宽限期提示：key-rotated 载荷无 grace 字段（keyring.rs RotatedPayload 实文核对），
   按钉定口径不显示。 */
function TempKeyCardLive() {
  const [key, setKey] = useState<KeyRotatedPayload | null>(null);
  const [arrivedAt, setArrivedAt] = useState(0);
  const [now, setNow] = useState(Date.now());
  const [hint, setHint] = useState<string | null>(null);
  const [rotating, setRotating] = useState(false);
  // 立即刷新二次确认（UI-02 T2/UI-4）：包裹层确认后才调 rotate，rotate 函数体零改动
  const [rotateOpen, setRotateOpen] = useState(false);
  // 轮换暂停展示（FR-3.6b 真实投影）：判定源与 KeyringPauseBridge 同式
  const paused = useSessionStore((s) => s.incomingRequest !== null || s.state === "transferring");

  useEffect(() => {
    let alive = true;
    let un: (() => void) | null = null;
    void onKeyRotated((p) => {
      if (!alive) return;
      setKey(p);
      setArrivedAt(Date.now());
    }).then((u) => {
      if (alive) un = u;
      else u();
    });
    return () => {
      alive = false;
      un?.();
    };
  }, []);

  // 1s tick 只驱动倒计时数字/环偏移的重渲染，不触碰密钥态
  useEffect(() => {
    const h = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(h);
  }, []);

  const expiresMs = key ? Date.parse(key.expires_at) : Number.NaN;
  const remainingMs = Number.isNaN(expiresMs) ? 0 : Math.max(0, expiresMs - now);
  const totalMs = Number.isNaN(expiresMs) ? 1 : Math.max(1, expiresMs - arrivedAt);
  const remainingSec = Math.floor(remainingMs / 1000);
  const countdown = `${String(Math.floor(remainingSec / 60)).padStart(2, "0")}:${String(
    remainingSec % 60,
  ).padStart(2, "0")}`;
  // 环周长 276（静态稿同值）；偏移 = 已流逝占比（0=满环）
  const dashOffset = 276 * (1 - Math.min(1, remainingMs / totalMs));

  const copy = () => {
    void keyCopyCurrent()
      .then((p) => {
        if (p === null) {
          setHint("密钥未就绪：等待首次生成或轮换");
          return;
        }
        // 剪贴板写入沿 SendScreen 粘贴钮既有 catch 静默口径，失败落提示行
        void navigator.clipboard
          .writeText(p)
          .then(() => setHint("已复制到剪贴板"))
          .catch(() => setHint("复制失败：剪贴板不可用"));
      })
      .catch(() => setHint("复制失败：读取密钥出错"));
  };

  const rotate = () => {
    if (rotating) return;
    setRotating(true);
    setHint(null);
    void keyRotateNow()
      .catch((err) => {
        const code =
          typeof err === "object" && err !== null && "code" in err
            ? String((err as { code: unknown }).code)
            : "INTERNAL_ERROR";
        setHint(`刷新失败：${codeText(code)}`);
      })
      .finally(() => setRotating(false));
  };

  return (
    <div className="af-card" style={{ marginBottom: 0 }}>
      <div className="af-card-h">
        <span className="af-card-t">临时密钥</span>
        <span className="af-tag">单次有效 · 绑定本机</span>
      </div>
      <div className="af-card-b">
        <div style={{ display: "flex", gap: "var(--space-28)", alignItems: "center" }}>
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
                strokeDashoffset={dashOffset}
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
              {key ? countdown : "--:--"}
              <small
                style={{
                  fontSize: "var(--fs-9)",
                  color: "var(--color-text-secondary)",
                  marginTop: "var(--space-2)",
                }}
              >
                剩余
              </small>
            </div>
          </div>
          <div style={{ flex: 1, minWidth: 0 }}>
            {key ? (
              <>
                <div
                  className="af-mono"
                  style={{
                    fontSize: "var(--fs-15)",
                    fontWeight: 700,
                    letterSpacing: "1px",
                    color: "var(--color-text-primary)",
                    wordBreak: "break-all",
                  }}
                >
                  {key.plaintext}
                </div>
                <div
                  className="af-mono"
                  style={{
                    fontSize: "var(--fs-11)",
                    color: "var(--color-text-secondary)",
                    margin: "var(--space-8) 0 var(--space-14)",
                  }}
                >
                  密钥前缀 {key.prefix} · 剩余 ≤ 120 s 自动轮换，旧密钥宽限 120 s
                </div>
              </>
            ) : (
              <div
                className="af-mono"
                style={{
                  fontSize: "var(--fs-13)",
                  color: "var(--color-text-secondary)",
                  margin: "var(--space-8) 0 var(--space-14)",
                }}
              >
                密钥未就绪 · 等待首次生成（可点「立即刷新」立即建钥）
              </div>
            )}
            <div style={{ display: "flex", gap: "var(--space-10)", flexWrap: "wrap" }}>
              <Button variant="default" size="sm" onClick={copy}>
                复制密钥
              </Button>
              <Button
                variant="default"
                size="sm"
                disabled={rotating}
                onClick={() => setRotateOpen(true)}
              >
                {rotating ? "刷新中…" : "立即刷新"}
              </Button>
            </div>
            {hint && (
              <div
                className="af-mono"
                style={{
                  fontSize: "var(--fs-11)",
                  color: "var(--color-text-secondary)",
                  marginTop: "var(--space-8)",
                }}
              >
                {hint}
              </div>
            )}
          </div>
        </div>
        <div
          style={{
            display: "flex",
            justifyContent: "space-between",
            alignItems: "center",
            marginTop: "var(--space-18)",
            padding: "var(--space-14) var(--space-18)",
            border: "1px solid var(--color-border)",
            borderRadius: "4px",
            background: "var(--color-bg-surface)",
          }}
        >
          <div style={{ fontSize: "var(--fs-14)", color: "var(--color-text-primary)" }}>
            <b>自动轮换</b>
            <div
              className="af-mono"
              style={{
                fontSize: "var(--fs-12)",
                color: "var(--color-text-secondary)",
                marginTop: "var(--space-3)",
              }}
            >
              剩余 ≤ 120 s 自动生成新钥 · 旧密钥宽限 120 s（宽限面由服务端承载）
            </div>
          </div>
        </div>
        {paused && (
          <div className="af-alert af-alert-warn" style={{ margin: "var(--space-16) 0 0" }}>
            <div className="af-alert-t">轮换状态：自动轮换已暂停</div>
            <div className="af-alert-b">
              存在待确认 /
              进行中会话，自动轮换暂停以免「用户正念密钥，界面却换了」；会话结束自动恢复。
            </div>
          </div>
        )}
      </div>
      {/* 立即刷新二次确认（UI-02 T2/UI-4）：busy=rotating 防确认中重复触发 */}
      <ConfirmDialog
        open={rotateOpen}
        onOpenChange={(o) => !o && setRotateOpen(false)}
        title="立即刷新密钥？"
        description="旧密钥将立即失效，接收方需重新获取新密钥。"
        confirmLabel="立即刷新"
        cancelLabel="暂不刷新"
        busy={rotating}
        onConfirm={() => {
          setRotateOpen(false);
          rotate();
        }}
      />
    </div>
  );
}

/* invoke reject（CmdError{code,message}）→ 展示串：String(e) 会落 "[object Object]"
   （新接真面统一取 code+message；2026-09-28 hotfix 十段起 AllowlistCardLive 同判例
   接入——原 String(e) 病灶随切 invoke 一并清场）。 */
function cmdErrMsg(e: unknown): string {
  if (typeof e === "object" && e !== null && "code" in e) {
    const c = e as { code: unknown; message?: unknown };
    const msg = typeof c.message === "string" && c.message ? ` · ${c.message}` : "";
    return `${codeText(String(c.code))}${msg}`;
  }
  return String(e);
}

/* server 派生态五值（keys/service.go State 枚举逐字）→ 点态 + 中文标签；未知值原样显
   （禁伪造标签）。active=生效 / grace=轮换宽限 / expired|used|revoked=终态。 */
function slotStateView(state: string): { dot: "online" | "offline" | "pending"; label: string } {
  switch (state) {
    case "active":
      return { dot: "online", label: "生效中" };
    case "grace":
      return { dot: "pending", label: "宽限期" };
    case "revoked":
      return { dot: "offline", label: "已撤销" };
    case "expired":
      return { dot: "offline", label: "已过期" };
    case "used":
      return { dot: "offline", label: "已使用" };
    default:
      return { dot: "offline", label: state };
  }
}

/* 过期时间：fixed 恒 NeverExpires 哨兵 9999-…（server keys/service.go:22-24）→
   「永不过期」；其余 RFC3339 → 本地日期；坏值原样显（禁伪造占位日期，fmtDelivered 同判例）。 */
function fmtExpires(iso: string): string {
  if (iso.startsWith("9999-")) return "永不过期";
  const d = new Date(iso);
  return Number.isNaN(d.getTime()) ? iso : d.toLocaleDateString();
}

/* 固定密钥槽位卡实化分支（2026-09-28 hotfix 七段 B）：数据源 = keys_list（GET
   /receive/keys 投影，Bearer 壳内 token、401 统一层自愈）+ keys_create_fixed（POST
   type=fixed，明文一次性回显）。fixed 过滤在此（temp 钥归临时卡）；「最近使用」列在
   server 实文无源（契约文档 §3.3 载有但 keys.go 列表投影未实现），恒 — 不伪造
   （AllowlistCardLive「不伪造无源列」同判例）。生成成功 → 一次性明文面板（复制 +
   「关闭后无法再次查看」，G3：组件态持有、关闭即弃，禁入 store/日志/磁盘）+ 列表刷新。
   错误面不静默：list/create 失败均 af-alert 显码（「点击无效」教训）。 */
function SlotCardLive() {
  const [slots, setSlots] = useState<KeySlotInfo[] | null>(null);
  const [loadErr, setLoadErr] = useState<string | null>(null);
  const [creating, setCreating] = useState(false);
  const [createErr, setCreateErr] = useState<string | null>(null);
  // 一次性明文面板态（G3：仅组件态，关闭置 null 随渲染树销毁；不写 store 不落 console）
  const [fresh, setFresh] = useState<KeyCreateFixedResult | null>(null);
  const [copied, setCopied] = useState(false);

  const load = () => {
    void getServerBase()
      .then((server) => keysList(server))
      .then((list) => {
        setSlots(list);
        setLoadErr(null);
      })
      .catch((e) => setLoadErr(cmdErrMsg(e)));
  };

  useEffect(() => {
    load();
  }, []);

  // fixed 过滤在此：列表全 type 投影返回（Rust 面不越权裁剪），temp 钥归临时密钥卡
  const fixed = (slots ?? []).filter((s) => s.type === "fixed");

  const create = () => {
    if (creating) return;
    setCreating(true);
    setCreateErr(null);
    setCopied(false);
    void getServerBase()
      .then((server) => keysCreateFixed(server))
      .then((r) => {
        setFresh(r);
        load();
      })
      .catch((e) => setCreateErr(cmdErrMsg(e)))
      .finally(() => setCreating(false));
  };

  const copyFresh = () => {
    if (!fresh) return;
    // 剪贴板写入沿 SendScreen 粘贴钮既有 catch 静默口径，结果落按钮文案
    void navigator.clipboard
      .writeText(fresh.plaintext)
      .then(() => setCopied(true))
      .catch(() => setCopied(false));
  };

  return (
    <div className="af-card" style={{ marginBottom: 0 }}>
      <div className="af-card-h">
        <span className="af-card-t">固定密钥 · 槽位管理</span>
        <span className="af-tag">{fixed.length} / 5 个槽位</span>
        <div className="af-card-h-right">
          <Button variant="primary" size="sm" disabled={creating} onClick={create}>
            {creating ? "生成中…" : "+ 生成新密钥"}
          </Button>
        </div>
      </div>
      <div className="af-card-b" style={{ padding: "0 var(--space-20) var(--space-10)" }}>
        {fresh && (
          <div
            style={{
              border: "1px solid var(--color-action-primary)",
              borderRadius: "4px",
              padding: "var(--space-14) var(--space-18)",
              margin: "var(--space-14) 0",
              display: "flex",
              alignItems: "center",
              gap: "var(--space-14)",
              flexWrap: "wrap",
            }}
          >
            <span className="af-tag">新密钥已生成 · 仅此一次展示</span>
            <span
              className="af-mono"
              style={{
                fontSize: "var(--fs-15)",
                fontWeight: 700,
                letterSpacing: "1.5px",
                color: "var(--color-text-primary)",
                wordBreak: "break-all",
              }}
            >
              {fresh.plaintext}
            </span>
            <span style={{ fontSize: "var(--fs-12)", color: "var(--color-text-secondary)" }}>
              关闭后无法再次查看，请立即复制保存
            </span>
            <div
              style={{
                marginLeft: "auto",
                display: "flex",
                gap: "var(--space-8)",
                alignItems: "center",
              }}
            >
              <Button variant="default" size="sm" onClick={copyFresh}>
                {copied ? "已复制" : "复制"}
              </Button>
              <Button variant="ghost" size="sm" onClick={() => setFresh(null)}>
                关闭
              </Button>
            </div>
          </div>
        )}
        {createErr && (
          <div className="af-alert af-alert-warn" style={{ margin: "var(--space-14) 0 0" }}>
            <div className="af-alert-t">生成被拒</div>
            <div className="af-alert-b af-mono" style={{ fontSize: "var(--fs-12)" }}>
              {createErr}
            </div>
          </div>
        )}
        {loadErr && (
          <div className="af-alert af-alert-warn" style={{ margin: "var(--space-14) 0 0" }}>
            <div className="af-alert-t">槽位加载失败</div>
            <div className="af-alert-b af-mono" style={{ fontSize: "var(--fs-12)" }}>
              {loadErr}
            </div>
          </div>
        )}
        <div className="af-tbl-wrap">
          <table className="af-tbl">
            <thead>
              <tr>
                <th style={{ width: "44px" }}>槽位</th>
                <th>密钥</th>
                <th>状态</th>
                <th>最近使用</th>
                <th style={{ width: "110px" }}>过期时间</th>
              </tr>
            </thead>
            <tbody>
              {slots === null ? (
                <tr>
                  <td colSpan={5} className="af-mono" style={{ fontSize: "var(--fs-12)" }}>
                    加载中…
                  </td>
                </tr>
              ) : fixed.length === 0 ? (
                <tr>
                  <td colSpan={5} className="af-mono" style={{ fontSize: "var(--fs-12)" }}>
                    暂无固定密钥 · 点「+ 生成新密钥」创建首把
                  </td>
                </tr>
              ) : (
                fixed.map((s, i) => {
                  const st = slotStateView(s.state);
                  return (
                    <tr key={s.key_id}>
                      <td className="af-num">S{i + 1}</td>
                      <td className="af-mono" style={{ fontSize: "var(--fs-12)" }}>
                        {s.prefix ? `${s.prefix}…` : "—"}
                      </td>
                      <td>
                        <span className="inline-flex items-center gap-2">
                          <StatusDot state={st.dot} />
                          {st.label}
                        </span>
                      </td>
                      <td className="af-num">—</td>
                      <td className="af-num">{fmtExpires(s.expires_at)}</td>
                    </tr>
                  );
                })
              )}
              <tr>
                <td
                  colSpan={5}
                  className="af-mono"
                  style={{ fontSize: "var(--fs-12)", lineHeight: 2 }}
                >
                  「最近使用」暂无数据源（服务端列表未回传该字段）· 密钥明文仅在生成时一次性展示 ·
                  槽位上限 5，占位 = 生效中 + 宽限期（超出返回 KEY_SLOT_LIMIT_REACHED）
                </td>
              </tr>
            </tbody>
          </table>
        </div>
      </div>
    </div>
  );
}

/* 浏览器/demo 分支静态壳：原暂停接收卡 JSX 原样内迁（demo 线零改动面；开关态由父
   组件传入，TempKeyCardStatic 同判例） */
function PauseCardStatic({
  switches,
  onToggle,
}: {
  switches: { paused: boolean };
  onToggle: () => void;
}) {
  return (
    <div
      className="af-card"
      style={{
        display: "flex",
        alignItems: "center",
        gap: "var(--space-18)",
        padding: "var(--space-18) var(--space-22)",
        flexWrap: "wrap",
        marginTop: "var(--space-24)",
      }}
    >
      <div style={{ flex: 1, minWidth: "240px" }}>
        <span className="af-card-t">暂停接收</span>
        <div
          style={{
            fontSize: "var(--fs-12)",
            color: "var(--color-text-secondary)",
            marginTop: "var(--space-6)",
          }}
        >
          暂停期间所有密钥（含全部固定密钥槽位与临时密钥）失效，对端无法发起投递
        </div>
      </div>
      <span
        className={switches.paused ? "af-switch af-switch-on" : "af-switch"}
        role="switch"
        aria-label="暂停接收开关"
        aria-checked={switches.paused ? "true" : "false"}
        tabIndex={0}
        onKeyDown={(e) => {
          if (e.key === "Enter" || e.key === " ") {
            e.preventDefault();
            onToggle();
          }
        }}
      >
        <i></i>
      </span>
      <span className="af-tag">
        {switches.paused ? "已暂停 · 全部密钥失效" : "未暂停 · 正常待命中"}
      </span>
    </div>
  );
}

/* 暂停接收卡实化分支（批 0 T4）：数据源 = GET/PATCH /api/v1/devices/me 的
   receiving_paused（server me.go meResponse 五键面；401 自愈在 Rust authed 统一层）。
   乐观更新先行——PATCH 往返期间 UI 即时翻转，失败回滚旧值并呈现契约码（plan §3-5）；
   挂载读失败静默回 null（加载中态开关禁点）——本卡无列表面，错误只在用户主动
   toggle 时才有操作语义可回滚，与白名单卡「列表加载失败显码」不同判。 */
function PauseCardLive() {
  const [paused, setPaused] = useState<boolean | null>(null);
  const [busy, setBusy] = useState(false);
  const [errCode, setErrCode] = useState<string | null>(null);

  useEffect(() => {
    void getMe()
      .then((m) => setPaused(m.receiving_paused))
      .catch(() => setPaused(null));
  }, []);

  const toggle = () => {
    // 加载中 / 上一击在途直接 return（防双击重复 PATCH）
    if (paused === null || busy) return;
    const old = paused;
    // 乐观翻转先行（失败回滚）——等待响应再翻会有可感知迟滞
    setPaused(!old);
    setBusy(true);
    void meSetReceivingPaused(!old)
      .then((m) => {
        // 以服务端响应为准收官（乐观值与服务端真相的竞态收敛点）
        setPaused(m.receiving_paused);
        setErrCode(null);
      })
      .catch((e) => {
        setPaused(old);
        setErrCode(codeText(toCmdError(e).code));
      })
      .finally(() => setBusy(false));
  };

  return (
    <div
      className="af-card"
      style={{
        display: "flex",
        alignItems: "center",
        gap: "var(--space-18)",
        padding: "var(--space-18) var(--space-22)",
        flexWrap: "wrap",
        marginTop: "var(--space-24)",
      }}
    >
      <div style={{ flex: 1, minWidth: "240px" }}>
        <span className="af-card-t">暂停接收</span>
        <div
          style={{
            fontSize: "var(--fs-12)",
            color: "var(--color-text-secondary)",
            marginTop: "var(--space-6)",
          }}
        >
          暂停期间所有密钥（含全部固定密钥槽位与临时密钥）失效，对端无法发起投递
        </div>
      </div>
      <span
        className={paused ? "af-switch af-switch-on" : "af-switch"}
        role="switch"
        aria-label="暂停接收开关"
        aria-checked={paused ? "true" : "false"}
        tabIndex={0}
        onClick={toggle}
        onKeyDown={(e) => {
          if (e.key === "Enter" || e.key === " ") {
            e.preventDefault();
            toggle();
          }
        }}
      >
        <i></i>
      </span>
      <span className="af-tag">
        {paused === null
          ? "连接中 · 状态读取中"
          : paused
            ? "已暂停 · 全部密钥失效"
            : "未暂停 · 正常待命中"}
        {errCode !== null && `（操作失败：${errCode}）`}
      </span>
    </div>
  );
}
