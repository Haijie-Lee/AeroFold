import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import StatusDot from "../components/ui/StatusDot";
import Button from "../components/ui/Button";
import {
  getRecvDir,
  getServerBase,
  getSettings,
  isMobile,
  isTauri,
  onPresenceStatus,
  openRecvDir,
  presenceStatus,
  setKeyTtl,
  setRecvDir,
} from "../lib/api/invoke";

/* 设置·接收端屏：hifi.html 接收端 #sub-settings 满配展示态 1:1 重建。
   U-R-03 T4（C-5）双态钉死：Tauri 形态 = 目录行实化（getRecvDir 显示 + 「浏览…」经
   dialog open({directory:true}) 选目录 → setRecvDir 落档）+ TTL 下拉实化（[1,60] 分钟
   常用档 → setKeyTtl）；浏览器形态 = 原静态壳逐字保留（无 invoke 桥，demo 路径零改动
   ——D-24 开关组件态裁定同口径）。FR chips 为裁定排除项不渲染。
   UR-03 T3：无持久化源/不可证的开关与静态参数行已清场（D6），接收行为转事实卡。 */

// TTL 常用档（T4/C-5 钉面）：[1,60] 分钟域（server create 校验面 60–3600s 换算）
// 内取常用六档；setKeyTtl Rust 侧再钳 [1,60]，双面一致
const TTL_CHOICES = [1, 5, 10, 15, 30, 60];
// TTL 缺省档显示值（settings.key_ttl_minutes=null = 默认 10min，keyring 缺省同源）
const TTL_DEFAULT_MINUTES = 10;

export function ReceiverSettingsScreen() {
  /* UR-03 T3：原演示开关面（switches/toggleSwitch）已随假开关清场整体删除——
     接收行为卡转「当前版本固定」事实卡，自动刷新转恒开启事实文本。 */

  /* Tauri 实化态（C-5）：生效目录（getRecvDir 优先级链解析+惰性建目录）/ TTL 档
     （getSettings null→默认 10min）；浏览器恒 null = 静态占位原文（双态钉死）。
     UR-03 T3 补：服务器卡真源两态（getServerBase host + presence 在线），照 T2
     SettingsScreen 头部写法。 */
  const tauri = isTauri();
  const [recvDir, setRecvDirState] = useState<string | null>(null);
  const [ttlMinutes, setTtlMinutes] = useState<number | null>(null);
  const [busy, setBusy] = useState(false);
  const [dirErr, setDirErr] = useState<string | null>(null);
  // UR-03 T3 服务器卡真源两态（照 T2 SettingsScreen 头部写法）
  const [serverHost, setServerHost] = useState<string | null>(null);
  const [online, setOnline] = useState<boolean | null>(null);
  // AN-06 T2（CTR-A5/A6）：平台探测单源 is_mobile()——Android 固定目录臂分流
  const [mobile, setMobile] = useState(false);

  useEffect(() => {
    if (!tauri) return;
    void isMobile().then(setMobile);
    void getRecvDir().then(setRecvDirState);
    void getSettings().then((s) => setTtlMinutes(s.key_ttl_minutes ?? TTL_DEFAULT_MINUTES));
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
  }, [tauri]);

  /* 选目录（C-5）：dialog open({directory:true, multiple:false}) → string|null
     （null=用户取消，静默零状态变更）；选中即 setRecvDir 落档（RECV_DIR_MISSING/
     NOT_DIR reject 落 code 短行——G4 同口径，message 不入 UI 态），成功后回读生效值。 */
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

  /* 打开目录（AN-06 T2/CTR-A6）：open_recv_dir 移动臂 = 文件管理器 intent（壳侧
     AerofoldBridge.openDir best-effort）；失败落 code 短行（F10：message 可内嵌路径
     不入 UI 态，G4 同口径），OPEN_DIR_FAILED=设备无可接 intent 的文件管理器。 */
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

  /* TTL 换档（C-5）：乐观更新即时反馈，setKeyTtl reject 时回读壳内真值自愈 */
  const onTtlChange = (minutes: number) => {
    setTtlMinutes(minutes);
    void setKeyTtl(minutes).catch(() => {
      void getSettings().then((s) => setTtlMinutes(s.key_ttl_minutes ?? TTL_DEFAULT_MINUTES));
    });
  };

  return (
    <section>
      <div className="af-page-title">设置 · 接收端</div>
      <div className="af-page-desc">
        接收文件存放路径、密钥参数与接收行为。存放路径同时就是传输缓存位置——只设一处。
      </div>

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
                // AN-06 T2（CTR-A6）：Android recv 根固定（settings.recv_dir 不入链）——
                // 「浏览…」换「打开目录」（文件管理器 intent 臂）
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
          <dl className="af-kv" style={{ gridTemplateColumns: "170px 1fr" }}>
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

      <div className="af-g2" style={{ marginTop: "var(--space-24)" }}>
        <div className="af-card" style={{ marginBottom: 0 }}>
          <div className="af-card-h">
            <span className="af-card-t">临时密钥参数</span>
          </div>
          <div className="af-card-b">
            <dl className="af-kv" style={{ gridTemplateColumns: "170px 1fr" }}>
              <dt>TTL</dt>
              {tauri ? (
                <dd>
                  {/* TTL 下拉实化（C-5）：常用六档 → setKeyTtl 落档（keyring 后台循环
                      每轮重读 settings，下一轮 decide 即生效） */}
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

        <div className="af-card" style={{ marginBottom: 0 }}>
          <div className="af-card-h">
            <span className="af-card-t">接收行为（当前版本固定）</span>
          </div>
          <div className="af-card-b">
            <dl className="af-kv" style={{ gridTemplateColumns: "170px 1fr" }}>
              <dt>固定密钥免确认</dt>
              <dd style={{ fontSize: "var(--fs-13)" }}>恒开启 · 须叠加白名单（强制项）</dd>
              <dt>接收完成系统通知</dt>
              <dd style={{ fontSize: "var(--fs-13)" }}>恒开启 · 含「打开所在目录」动作</dd>
            </dl>
          </div>
        </div>
      </div>

      <div className="af-card" style={{ marginTop: "var(--space-24)" }}>
        <div className="af-card-h">
          <span className="af-card-t">服务器连接</span>
        </div>
        <div className="af-card-b">
          <dl className="af-kv" style={{ gridTemplateColumns: "170px 1fr" }}>
            <dt>服务端地址</dt>
            <dd className="af-mono" style={{ fontSize: "var(--fs-13)" }}>
              {serverHost ?? "—"}
            </dd>
            <dt>连通状态</dt>
            <dd className="inline-flex items-center gap-2">
              <StatusDot state={online ? "online" : "offline"} />
              {online === null ? "未连接" : online ? "已连接（心跳保活）" : "未连接"}
            </dd>
          </dl>
          <div className="af-annot" style={{ marginTop: "var(--space-14)" }}>
            地址由首次引导的注册流程写入本机身份档；连接状态来自 presence 心跳。
          </div>
        </div>
      </div>
    </section>
  );
}
