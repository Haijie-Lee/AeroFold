import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import Button from "../components/ui/Button";
import { ServerAddressCard } from "../components/ui/ServerAddressCard";
import {
  deviceIdGet,
  getRecvDir,
  getSettings,
  isMobile,
  isTauri,
  openRecvDir,
  requestNotifPermission,
  setKeyTtl,
  setRecvDir,
  setSettings,
} from "../lib/api/invoke";
import { shortId } from "../lib/format";
import { useAppStore } from "../state/store";

/* AN-08 T4（C8 设置双端合段）：六段单列——服务器地址/连接与路径/通知权限 ← SettingsScreen、
   密钥参数/接收路径 ← ReceiverSettingsScreen、设备信息 ← SideInfo 消费链（plan 修订
   案 B：指纹行全客户端无数据源，删除挂起待 invoke 产出面，T9 汇总入 TODO）。桌面
   双旧屏零改（GC3），本件仅入移动导航（更多→设置，C5 m-settings）。invoke 消费点
   逐字复用源件；连接与路径段为 T3/C7 新增（直连模式三选，SettingsScreen 同款双键
   写入）——原「桌面『连接与路径』开关组（strictDirect/autostart 等）不在 C8 五段
   序，不迁移」表述随三选迁移失效：strictDirect 面已迁入本段，autostart 仍不迁移
   （移动端无 OS 自启注册面，GC-A5 不展示同口径）。通知权限段门控 (!tauri || mobile)：
   桌面壳 notif_permission_request 恒 Err（commands.rs:958-962），GC-A5 无 OS 对应物
   不展示；浏览器臂保留静态行（六段结构面齐 + ReceiverSettingsScreen 浏览器静态臂
   同口径——Button 无 handler 点击零效，demo 线不触 invoke）。 */

// TTL 常用档（ReceiverSettingsScreen :23-25 逐字）：[1,60] 分钟域（server create
// 校验面 60–3600s 换算）内取常用六档；setKeyTtl Rust 侧再钳 [1,60]，双面一致
const TTL_CHOICES = [1, 5, 10, 15, 30, 60];
// TTL 缺省档显示值（settings.key_ttl_minutes=null = 默认 10min，keyring 缺省同源）
const TTL_DEFAULT_MINUTES = 10;

export function MobileSettingsScreen() {
  const tauri = isTauri();
  // 通知权限重试结果短讯（SettingsScreen :31 逐字：设置页重试面）
  const [notifPerm, setNotifPerm] = useState<string | null>(null);
  // 接收路径/TTL 实化态（ReceiverSettingsScreen :36-41 逐字；busy/dirErr 两段共用一链）
  const [recvDir, setRecvDirState] = useState<string | null>(null);
  const [ttlMinutes, setTtlMinutes] = useState<number | null>(null);
  const [busy, setBusy] = useState(false);
  const [dirErr, setDirErr] = useState<string | null>(null);
  // 直连模式三选态（T3/C7，SettingsScreen :26-29 同源）：strict=严格档仅直连、
  // prefer=机会式直连——缺档 Rust 侧 serde default-fn 补 true（Ruling-5）；modeErr
  // 短码面沿本件 dirErr 同形（code 变体名提取，本屏 invoke 错误统一裸短码口径）
  const [strictDirect, setStrictDirect] = useState(false);
  const [preferDirect, setPreferDirect] = useState(true);
  const [modeErr, setModeErr] = useState<string | null>(null);
  // 平台探测单源 is_mobile（AN-06 裁定 C）：通知权限臂分流
  const [mobile, setMobile] = useState(false);
  // 设备 id 全局订阅（SideInfo :20 逐字）：Onboarding 注册后 setDeviceId 回写即刷新
  const deviceId = useAppStore((s) => s.deviceId);

  useEffect(() => {
    if (!tauri) return;
    // ReceiverSettingsScreen :43-48 逐字：目录/TTL/平台三读同链
    void isMobile().then(setMobile);
    void getRecvDir().then(setRecvDirState);
    void getSettings().then((s) => {
      setTtlMinutes(s.key_ttl_minutes ?? TTL_DEFAULT_MINUTES);
      // T3/C7：直连模式双 bool 同链回读（复用同一次 getSettings，禁双 invoke）
      setStrictDirect(s.strict_direct);
      setPreferDirect(s.prefer_direct);
    });
  }, [tauri]);

  useEffect(() => {
    if (!isTauri()) return;
    // SideInfo :38-42 消费链（disposed 旗为其 presence 订阅清理专用，本段一次性拉取无需）
    void deviceIdGet()
      .then((id) => useAppStore.getState().setDeviceId(id))
      .catch(() => {});
  }, []);

  // SettingsScreen :32-37 逐字：POST_NOTIFICATIONS 重试链
  const onRetryNotif = () => {
    setNotifPerm(null);
    void requestNotifPermission()
      .then((granted) => setNotifPerm(granted ? "已授权" : "已拒绝（传输不受影响）"))
      .catch(() => setNotifPerm("请求失败"));
  };

  // ReceiverSettingsScreen :53-72 逐字：dialog open 选目录 → setRecvDir 落档 → 回读生效值
  const onPickDir = () => {
    if (busy) return;
    setBusy(true);
    setDirErr(null);
    void open({ directory: true, multiple: false })
      .then((picked) => {
        if (picked === null) return;
        return setRecvDir(picked)
          .then(() => getRecvDir())
          .then(setRecvDirState);
      })
      .catch((err) => {
        setDirErr(
          typeof err === "object" && err !== null && "code" in err
            ? String((err as { code: unknown }).code)
            : "INTERNAL_ERROR",
        );
      })
      .finally(() => setBusy(false));
  };

  // ReceiverSettingsScreen :77-90 逐字：open_recv_dir 移动臂（文件管理器 intent）
  const onOpenDir = () => {
    if (busy) return;
    setBusy(true);
    setDirErr(null);
    void openRecvDir()
      .catch((err) => {
        setDirErr(
          typeof err === "object" && err !== null && "code" in err
            ? String((err as { code: unknown }).code)
            : "INTERNAL_ERROR",
        );
      })
      .finally(() => setBusy(false));
  };

  // ReceiverSettingsScreen :93-98 逐字：TTL 换档乐观更新，reject 回读壳内真值自愈
  const onTtlChange = (minutes: number) => {
    setTtlMinutes(minutes);
    void setKeyTtl(minutes).catch(() => {
      void getSettings().then((s) => setTtlMinutes(s.key_ttl_minutes ?? TTL_DEFAULT_MINUTES));
    });
  };

  // 直连模式显示映射（T3/C7/Ruling-2，SettingsScreen directMode 同款）：strict=true →
  // 仅直连（strict 赢，prefer 不参与解析）；else prefer=true → 优先直连；else → 仅中继
  const directMode: "relayOnly" | "preferDirect" | "directOnly" = strictDirect
    ? "directOnly"
    : preferDirect
      ? "preferDirect"
      : "relayOnly";

  // 直连模式三选写入（T3/Ruling-2，SettingsScreen selectMode 同款双键）：仅中继
  // (false,false)／优先直连 (false,true)／仅直连 (true,true)——radio 每次一次 patch
  // 双键；仅直连写 prefer=true 保持「切回优先直连」恢复默认档（往返稳定）；失败回滚
  // 乐观置位 + 行内短码（dirErr 同形提取）
  const onSelectMode = (mode: "relayOnly" | "preferDirect" | "directOnly") => {
    const next =
      mode === "relayOnly"
        ? { strict: false, prefer: false }
        : mode === "preferDirect"
          ? { strict: false, prefer: true }
          : { strict: true, prefer: true };
    setModeErr(null);
    setStrictDirect(next.strict);
    setPreferDirect(next.prefer);
    if (tauri)
      void setSettings({ strict_direct: next.strict, prefer_direct: next.prefer }).catch(
        (err) => {
          setStrictDirect(!next.strict);
          setPreferDirect(!next.prefer);
          setModeErr(
            typeof err === "object" && err !== null && "code" in err
              ? String((err as { code: unknown }).code)
              : "INTERNAL_ERROR",
          );
        },
      );
  };

  return (
    <section>
      {/* 题面逐字 = hifi:179-180 sub-settings 段（fr-anchor 为设计稿标本注记不入 impl，T3 同判） */}
      <div className="af-page-title">设置</div>
      <div className="af-page-desc">双端合段：发送/接收通用项。</div>

      {/* 段1 服务器地址：ServerAddressCard 既有件零改复用（双端设置页同消费单件）；
          其内联 marginBottom:0，次卡以 marginTop 补栈距（24px = .af-card 默认 rhythm） */}
      <ServerAddressCard />

      {/* 段2 连接与路径（T3/C7 新增）：直连模式三选，SettingsScreen 同款（radio 组
          name 唯一：desktop=direct-mode / mobile=direct-mode-mobile 防双挂载撞组）；
          浏览器臂 onChange 不挂（demo 静态口径——Button 无 handler 点击零效同判例） */}
      <div className="af-card" style={{ marginTop: "var(--space-24)" }}>
        <div className="af-card-h">
          <span className="af-card-t">连接与路径</span>
        </div>
        <div className="af-card-b">
          <div
            role="radiogroup"
            aria-label="直连模式"
            style={{ display: "flex", gap: "var(--space-24)", flexWrap: "wrap" }}
          >
            <label style={{ display: "flex", alignItems: "center", gap: "var(--space-8)" }}>
              <input
                type="radio"
                name="direct-mode-mobile"
                checked={directMode === "relayOnly"}
                onChange={tauri ? () => onSelectMode("relayOnly") : undefined}
                readOnly={!tauri}
              />
              仅中继
            </label>
            <label style={{ display: "flex", alignItems: "center", gap: "var(--space-8)" }}>
              <input
                type="radio"
                name="direct-mode-mobile"
                checked={directMode === "preferDirect"}
                onChange={tauri ? () => onSelectMode("preferDirect") : undefined}
                readOnly={!tauri}
              />
              优先直连
            </label>
            <label style={{ display: "flex", alignItems: "center", gap: "var(--space-8)" }}>
              <input
                type="radio"
                name="direct-mode-mobile"
                checked={directMode === "directOnly"}
                onChange={tauri ? () => onSelectMode("directOnly") : undefined}
                readOnly={!tauri}
              />
              仅直连
            </label>
          </div>
          {tauri && modeErr !== null && (
            <span
              className="af-mono"
              style={{
                display: "block",
                marginTop: "var(--space-8)",
                fontSize: "var(--fs-11)",
                color: "var(--color-state-danger)",
              }}
            >
              {modeErr}
            </span>
          )}
          <div className="af-annot" style={{ marginTop: "var(--space-10)" }}>
            仅直连=严格模式：禁用中继兜底，直连失败即停止（并给出原因与「可切换模式」提示）；
            优先直连=先试局域网直连，未达自动回中继（降级叙事可见）。
          </div>
        </div>
      </div>

      {/* 段3 通知权限（SettingsScreen :271-293 行复用）：门控见头注——桌面壳隐藏、
          Android 臂交互、浏览器臂静态；浏览器 Button 无 handler = demo 静态臂口径 */}
      {(!tauri || mobile) && (
        <div className="af-card" style={{ marginTop: "var(--space-24)" }}>
          <div className="af-card-h">
            <span className="af-card-t">通知权限</span>
          </div>
          <div className="af-card-b" style={{ padding: "0 var(--space-20) var(--space-10)" }}>
            <div className="af-tbl-wrap">
              <table className="af-tbl">
                <tbody>
                  <tr>
                    <td>系统通知权限</td>
                    <td style={{ fontSize: "var(--fs-13)" }}>
                      传输进度与「取消」按钮的通知需要此权限；拒绝不影响传输本身
                    </td>
                    <td>
                      {tauri ? (
                        <Button size="sm" variant="ghost" onClick={onRetryNotif}>
                          请求权限
                        </Button>
                      ) : (
                        <Button size="sm" variant="ghost">
                          请求权限
                        </Button>
                      )}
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
                </tbody>
              </table>
            </div>
          </div>
        </div>
      )}

      {/* 段4 密钥参数（ReceiverSettingsScreen :181-232 逐字；af-g2 内联 marginBottom:0
          随栈布局撤除，改吃 .af-card 默认底距） */}
      <div className="af-card">
        <div className="af-card-h">
          <span className="af-card-t">临时密钥参数</span>
        </div>
        <div className="af-card-b">
          <dl className="af-kv">
            <dt>TTL</dt>
            {tauri ? (
              <dd>
                {/* TTL 下拉实化（C-5 逐字）：常用六档 → setKeyTtl 落档 */}
                <select
                  aria-label="临时密钥 TTL"
                  disabled={busy}
                  value={ttlMinutes ?? TTL_DEFAULT_MINUTES}
                  onChange={(e) => onTtlChange(Number(e.target.value))}
                  style={{
                    fontFamily: "var(--font-mono)",
                    fontSize: "var(--fs-13)",
                    padding: "var(--space-6) var(--space-10)",
                    background: "var(--color-bg-surface)",
                    color: "var(--color-text-primary)",
                    border: "1px solid var(--color-border)",
                    borderRadius: "4px",
                  }}
                >
                  {TTL_CHOICES.map((m) => (
                    <option key={m} value={m}>
                      {m} 分钟
                    </option>
                  ))}
                </select>
                <span
                  style={{
                    fontSize: "var(--fs-11)",
                    color: "var(--color-text-secondary)",
                    marginLeft: "var(--space-10)",
                  }}
                >
                  可调 1–60 分钟（常用档）
                </span>
              </dd>
            ) : (
              <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
                600 s（可调 60–3600 s）
              </dd>
            )}
            <dt>自动刷新</dt>
            <dd style={{ fontSize: "var(--fs-13)" }}>恒开启 · 剩余 ≤ 120 s 自动轮换</dd>
          </dl>
        </div>
      </div>

      {/* 段5 接收路径（ReceiverSettingsScreen :107-178 逐字）：目录行三态臂
          （Android 打开目录/桌面浏览…/浏览器静态）+ received/ 人类可读注分流 */}
      <div className="af-card">
        <div className="af-card-h">
          <span className="af-card-t">接收文件存放路径</span>
          <span className="af-tag">同时为传输缓存位置 · 只需一个路径</span>
        </div>
        <div className="af-card-b">
          <div
            style={{
              display: "flex",
              gap: "var(--space-10)",
              alignItems: "center",
              marginBottom: "var(--space-18)",
              flexWrap: "wrap",
            }}
          >
            <input
              className="af-input"
              style={{ flex: "1", minWidth: "280px", fontSize: "var(--fs-12)" }}
              value={tauri ? (recvDir ?? "读取中…") : "/Users/leo/Downloads/AeroFold"}
              readOnly
            />
            {tauri ? (
              mobile ? (
                // Android recv 根固定（settings.recv_dir 不入链）——「打开目录」intent 臂
                <Button variant="default" size="sm" disabled={busy} onClick={onOpenDir}>
                  {busy ? "打开中…" : "打开目录"}
                </Button>
              ) : (
                <Button variant="default" size="sm" disabled={busy} onClick={onPickDir}>
                  {busy ? "选择中…" : "浏览…"}
                </Button>
              )
            ) : (
              <Button variant="default" size="sm">
                浏览…
              </Button>
            )}
            {tauri && dirErr !== null && (
              <span
                className="af-mono"
                style={{ fontSize: "var(--fs-11)", color: "var(--color-state-danger)" }}
              >
                {dirErr}
              </span>
            )}
          </div>
          <dl className="af-kv">
            <dt>传输缓存（.part）</dt>
            <dd style={{ fontSize: "var(--fs-13)" }}>
              与最终文件<b>同目录</b>：接收中写 .part，校验后<b>原子改名</b>为最终文件
            </dd>
            <dt>位图 / 元数据</dt>
            <dd style={{ fontSize: "var(--fs-13)" }}>存于本地 SQLite，与路径无关，不受变更影响</dd>
            <dt>空间预检</dt>
            <dd style={{ fontSize: "var(--fs-13)" }}>
              确认接收前校验剩余空间 ≥ 待收总量；不足则拒绝并提示更换路径
            </dd>
          </dl>
          {tauri && mobile ? (
            <div className="af-annot" style={{ marginTop: "var(--space-14)" }}>
              Android 端目录<b>固定为应用内 received/</b>（CTR-A6/C3：系统缓存清不掉、
              媒体库不索引）；「打开目录」经系统文件管理器查看（设备不支持时提示失败）。
            </div>
          ) : (
            <div className="af-annot" style={{ marginTop: "var(--space-14)" }}>
              <b>修改路径的影响</b>：新会话用新路径；进行中会话继续写原路径；已有 .part
              与待续收会话保留在原路径；残留保留期默认 7 天。
            </div>
          )}
        </div>
      </div>

      {/* 段6 设备信息（plan 修订案 B）：SideInfo :60 消费链成段——短形短 id，
          浏览器/未注册态「未注册」兜底；指纹行无数据源不设（头注） */}
      <div className="af-card">
        <div className="af-card-h">
          <span className="af-card-t">设备信息</span>
        </div>
        <div className="af-card-b">
          <dl className="af-kv">
            <dt>设备 ID</dt>
            <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
              {deviceId ? shortId(deviceId) : "未注册"}
            </dd>
          </dl>
        </div>
      </div>
    </section>
  );
}
