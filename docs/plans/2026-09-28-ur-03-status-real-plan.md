# UR-03 状态真化与假数据清场 plan（ML 级）

> 程序：ui-real-core Unit UR-03；依赖：无（UR-02 的 format.ts/invoke.ts 已就绪可复用）。
> 执行者须知：本 plan 自包含。盘点依据 = 2026-09-28 全 UI 假数据盘点（Explore 实读行号锚）。

## §1 目标

顶栏连接态补初值拉取、侧栏信息盒从假设备名/假延迟改真源（presence/server_base/device_id）、设置双屏服务器卡真化+无源卡清场、传输屏接真、导航清场（收件箱/浏览器变体/云端管理端三处假面移除、链路体检屏改规划中占位）。清场定性总表见 §3 D6。

## §2 现状锚点

| 事实 | 位置 |
|---|---|
| PresenceIndicator 只订阅不拉初值 | `client/src/components/ui/PresenceIndicator.tsx:16-28`（挂载后 p=null 恒显「未连接服务器」直到首个事件） |
| presenceStart 仅 Onboarding 连接流触发 | `client/src/screens/Onboarding.tsx:71-72`（「稍后再说」路径不启动 presence——顶栏恒离线是**正确语义**，本单元不改触发面） |
| 侧栏信息盒全假 | `client/src/App.tsx:68-81`（WIN-OFFICE-BJ/relay.example.cn/28ms/硬编码 online 点）与 `:92-106`（MacBook-Pro-M4/常驻待命中） |
| 侧栏信息盒挂载点 | `App.tsx:583` `<div className="af-side-info">{ENDS[end].info}</div>`；EndConfig.info: ReactNode（`:55`）；ENDS 常量 `:58-107` |
| 云端管理端 tab | `App.tsx:539-546` 按钮；`:564-566` cloud 分支整页 CloudScreen；`setEnd("cloud")` |
| ViewId/EndId 类型 | `client/src/state/store.ts:5`（EndId 三值）/`:7-18`（ViewId 十一值）/`:20-24`（END_DEFAULT_VIEW Record 全键——删成员必须同步） |
| 静态屏 nav 项 | 发送端 `App.tsx:63-64`（transfer/checkup）；接收端 `:87-88`（inbox/browser）；SCREENS 映射 `:109-121`；imports `:30-37` |
| identity 无本机名，device_id 有 | `client/src-tauri/src/identity.rs:70-78` IdentityFile 无 name 字段；服务端 devices.name="aerofold-windows" 非友好名——**侧栏显示 shortId(device_id)，不引入 /me 消费** |
| Rust 命令壳取件判例 | `commands.rs` keys_list：`resolve_identity_dir(&app)?` + `rest::http_client()`（本单元新命令不需要 http client——纯本地读） |
| identity::load_or_none | rest.rs 测试用 `crate::identity::load_or_none(&dir).unwrap().unwrap()` → `Result<Option<Identity>>`（io 错/文件缺 → Err 或 None 以实现为准，core 用 `.ok().flatten()` 兜 None） |
| SessionCard（store 驱动全态渲染） | `client/src/components/session/SessionCard.tsx`（idle 且无 sessionId 返回 null； transferring/paused/终态/awaiting_consent 全覆盖；含 DegradeNarrative） |
| TransferScreen 纯静态 | `client/src/screens/TransferScreen.tsx:1-269`（图例卡 + 3 假会话卡 + 假降级对话框） |
| CheckupScreen 纯静态 | `client/src/screens/CheckupScreen.tsx`（6 假卡；诊断链路服务端已备客户端未接） |
| SettingsScreen | `:61-90` 服务器卡假（relay.example.cn/28ms/v0.5.0/备用地址/自签证书/测试连接/导入导出死按钮）；`:92-133` 镜像缓存卡全假；`:136-173` 传输参数卡静态常量不可证；`:175-325` 连接与路径卡：strictDirect(:190-209 真)/autostart(:292-313 真) + 4 假开关 ipv6Path/udpRotation/ctrlRedundancy/failback(:210-291) |
| ReceiverSettingsScreen | `:91` 恢复默认死按钮；`:135-138` 186 GB 假行；`:199-217` 自动刷新开关（引擎恒开启，开关无持久化）；`:218-229` 轮换提前量/宽限期/确认超时三静态行不可证；`:234-333` 接收行为卡 4 开关（freeConfirm/sysNotify 语义真实但开关无状态，autoResume/silentPrecheck 未实现）；`:336-365` 服务器卡假（同发送端） |
| 复用件 | `client/src/lib/format.ts` shortId（UR-02）；invoke.ts `getServerBase:78`/`presenceStatus:60`/`onPresenceStatus:70`/`isTauri:13` |
| 闸 | 同 UR-02（cargo fmt -p aerofold-ui / clippy -D warnings / cargo test / npm run build） |

## §3 设计决策（已裁定）

- **D1 顶栏语义不变**：PresenceIndicator 只补初值拉取（挂载时 `presenceStatus()` 一次），不改「稍后再说不启动 presence」的语义（未连接是真状态）。
- **D2 侧栏信息盒真源三件**：presence（在线点+已连接/未连接文案）、getServerBase（host 部分）、device_id（shortId 短形，新 Rust 只读命令 **device_id_get，禁用 registerDevice 顶替**——未注册时它会触发注册副作用）。假设备名/28ms/relay.example.cn 全清。role 行按端静态（发送/接收——端结构本身即角色）。
- **D3 本机不引入设备名**：identity 无 name、服务端 name 非友好（aerofold-windows）——显示本机 ID 短形即可；/me 消费面（含 receiving_paused）留 TODO 不做。
- **D4 云端管理端整端移除**：运营看板无端点且近期不规划——顶栏 tab、cloud 分支、CloudScreen 文件、ViewId/EndId 成员、END_DEFAULT_VIEW 键全链删除。
- **D5 收件箱/浏览器变体移除**：inbox 真功能（确认弹窗=全局 AwaitingConsentDialog、接收进度=待命页 recvProgress）已由他处承担，nav 项+映射+文件删除；browser 变体未立项，同删。
- **D6 清场定性总表**（本单元执行面）：

| 面 | 定性 | 动作 |
|---|---|---|
| 顶栏 presence | 已真 | 补初值拉取 |
| 侧栏信息盒×2 | 假 | 真化（D2） |
| 设置双屏服务器卡 | 假 | 真化：地址+在线两行；删延迟/版本/备用/证书行与死按钮 |
| 镜像缓存卡/传输参数卡 | 无源 | 整卡移除（值不可证=不展示） |
| 连接与路径 4 假开关 | 规划中 | 移除开关行，卡底 annot 一句「IPv6 机会性路径、UDP 端口轮换、控制帧冗余、回切策略随直连/路径优化批提供」 |
| 接收端密钥静态参数三行 | 不可证 | 移除（自动刷新转恒开启事实文本，去开关） |
| 接收行为卡 | 半真半假 | 转「当前版本固定」事实卡两行（固定密钥免确认须叠加白名单·恒开启；接收完成系统通知·恒开启），删 4 开关 |
| 传输屏 | 假 | 真化：图例（保留，域文档非性质假数据）+ SessionCard + 空态；删 3 假卡与假对话框 |
| 链路体检屏 | 规划中 | 整屏改占位明标（nav 保留） |
| 收件箱/浏览器变体/云端管理端 | 移除 | D4/D5 |
| 待命页暂停接收卡 | 无客户端源 | 本单元不动，挂 TODO（devices/me receiving_paused） |

- **D7 TS/类型链完整性**：删 ViewId 成员必须同步 SCREENS Record、END_DEFAULT_VIEW、nav 数组、imports、文件删除——Record 穷尽性由 tsc 保证，漏一处即 build 红（这是闸不是风险）。
- **D8 EndId 收敛两值**：`"sender" | "receiver"`；ENDS 类型 `Record<EndId, EndConfig>`（Exclude 语句删除）。

## §4 任务分解

### T1 顶栏+侧卡真化

1. `client/src-tauri/src/commands.rs` 在 `history_list` 壳之后追加：
```rust
/// 本机 device_id 只读快照（identity.json 缺失/损坏 → None；禁触发注册副作用——
/// 侧栏显示面专用，与 register_device 的注册语义严格分离）。
pub(crate) fn device_id_get_core(dir: &std::path::Path) -> Option<String> {
    crate::identity::load_or_none(dir).ok().flatten().map(|id| id.device_id)
}

/// 壳：Tauri 命令注册面。
#[tauri::command]
pub async fn device_id_get(app: tauri::AppHandle) -> Result<Option<String>, CmdError> {
    let dir = resolve_identity_dir(&app)?;
    Ok(device_id_get_core(&dir))
}
```
   注：`load_or_none` 若返回类型与 `Result<Option<Identity>>` 不符（以 identity.rs 实际签名为准），core 改写为按实际形状取 `Option<String>`，语义不变：文件缺/损坏 → None。
2. `commands.rs` tests 模块追加：
```rust
#[test]
fn device_id_get_core_none_then_some() {
    let dir = temp_dir("devid");
    assert_eq!(device_id_get_core(&dir), None);
    let mut id = identity::generate();
    id.device_id = "dev_devid000000000000000".to_string();
    id.save(&dir).unwrap();
    assert_eq!(
        device_id_get_core(&dir).as_deref(),
        Some("dev_devid000000000000000")
    );
    std::fs::remove_dir_all(&dir).ok();
}
```
   （`temp_dir`/`identity::generate`/`id.save` 照 allowlist 测试判例；`identity::generate()` 恒产空 device_id（identity.rs:88 `String::new()`）——赋值行必须保留，save 的 load 校验不查 token/server 空串。）
3. `client/src-tauri/src/lib.rs` generate_handler：现末项 `commands::history_list` 行**补尾逗号**，续行加 `commands::device_id_get,`。
4. `client/src/lib/api/invoke.ts` 追加：
```typescript
/** 本机 device_id 只读快照（未注册 = null；不触发注册副作用）。 */
export function deviceIdGet(): Promise<string | null> {
  return invoke<string | null>("device_id_get");
}
```
5. `client/src/components/ui/PresenceIndicator.tsx`：useEffect 内 `void onPresenceStatus(...)` 之前插入初值拉取：
```typescript
    void presenceStatus().then((init) => {
      if (!disposed) setP(init);
    });
```
   import 行加 `presenceStatus`。
6. 新建 `client/src/components/ui/SideInfo.tsx`：
```tsx
import { useEffect, useState } from "react";
import StatusDot from "./StatusDot";
import {
  deviceIdGet,
  getServerBase,
  isTauri,
  onPresenceStatus,
  presenceStatus,
} from "../../lib/api/invoke";
import { shortId } from "../../lib/format";

/* 侧栏信息盒（UR-03 D2）：真源三件——presence（在线点+连接文案）、getServerBase
   （host）、device_id_get（本机 ID 短形）。假设备名/延迟/假地址已清场（UR-03 D6）。 */
export default function SideInfo({ end }: { end: "sender" | "receiver" }) {
  const [online, setOnline] = useState<boolean | null>(null);
  const [serverHost, setServerHost] = useState<string | null>(null);
  const [deviceId, setDeviceId] = useState<string | null>(null);

  useEffect(() => {
    if (!isTauri()) return;
    let disposed = false;
    void presenceStatus().then((p) => {
      if (!disposed) setOnline(p.online);
    });
    void getServerBase()
      .then((b) => {
        if (disposed) return;
        try {
          setServerHost(new URL(b).host);
        } catch {
          setServerHost(b);
        }
      })
      .catch(() => {});
    void deviceIdGet()
      .then((id) => {
        if (!disposed) setDeviceId(id);
      })
      .catch(() => {});
    const sub = onPresenceStatus((p) => setOnline(p.online));
    return () => {
      disposed = true;
      void sub.then((u) => u());
    };
  }, []);

  const onlineText = online ? "已连接服务端" : "未连接服务端";
  return (
    <>
      <span className="inline-flex items-center gap-2">
        <StatusDot state={online ? "online" : "offline"} />
        {onlineText}
      </span>
      <br />
      {serverHost ?? "—"}
      <br />
      设备：{deviceId ? shortId(deviceId) : "未注册"}
      <br />
      {end === "sender" ? "角色：发送" : "角色：接收"}
      {end === "receiver" && (
        <>
          <br />
          后台 Agent + 托盘运行
        </>
      )}
    </>
  );
}
```
7. `client/src/App.tsx`：
   - import `SideInfo`（`import SideInfo from "./components/ui/SideInfo";`）。
   - EndConfig 接口删 `info: ReactNode;` 行；ENDS 两端删整个 `info: (...)` 块（sender `:68-81`、receiver `:92-106`）。ENDS 的 Record 类型行**本步骤不动**（EndId 删 cloud 在 T5——先行改 Record 会使 T1~T4 区间 build 必红），其改动列 T5 步骤 2。
   - `:583` `<div className="af-side-info">{ENDS[end].info}</div>` → `<div className="af-side-info"><SideInfo end={end} /></div>`（此处 end 已被 `:564` 三元收窄为 sender|receiver，TS 对 JSX 条件分支收窄，T5 前即可编译）。
   - 未用 import 清理（info 块删除的唯一消费点后果，不删则 TS6133 build 红）：`App.tsx:1` 删 `type ReactNode`（保留 `type JSX`）；`App.tsx:38` 删 `import StatusDot ...` 行。

### T2 设置屏（发送端）真化——SettingsScreen.tsx 全文重写

```tsx
import { useEffect, useState } from "react";
import StatusDot from "../components/ui/StatusDot";
import {
  getServerBase,
  getSettings,
  isTauri,
  onPresenceStatus,
  presenceStatus,
  setSettings,
  toggleAutostart,
} from "../lib/api/invoke";

/* 设置屏 · 发送端（UR-03 T2 真化）：服务器卡=地址+在线两行真源；镜像缓存卡/传输
   参数卡无源整卡移除（D6：值不可证=不展示）；连接与路径卡保留 strictDirect/
   autostart 两真开关，4 个无持久化源开关移除（规划中 annot 承接）。 */
export function SettingsScreen() {
  const [strictDirect, setStrictDirect] = useState(false);
  const [autostart, setAutostart] = useState(false);
  const [serverHost, setServerHost] = useState<string | null>(null);
  const [online, setOnline] = useState<boolean | null>(null);

  useEffect(() => {
    if (!isTauri()) return;
    void getSettings().then((s) => {
      setStrictDirect(s.strict_direct);
      setAutostart(s.autostart ?? false);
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

  const toggleSwitch = (key: "strictDirect" | "autostart") => {
    if (key === "strictDirect") {
      const next = !strictDirect;
      setStrictDirect(next);
      if (isTauri()) void setSettings(next).catch(() => {});
    } else {
      const next = !autostart;
      setAutostart(next);
      if (isTauri()) void toggleAutostart(next).catch(() => {});
    }
  };

  const row = (label: string, on: boolean, desc: string) => (
    <tr>
      <td>{label}</td>
      <td style={{ fontSize: "var(--fs-13)" }}>{desc}</td>
      <td>
        <span
          className={on ? "af-switch af-switch-on" : "af-switch"}
          role="switch"
          aria-checked={on ? "true" : "false"}
          tabIndex={0}
          onKeyDown={(e) => {
            if (e.key === "Enter" || e.key === " ") {
              e.preventDefault();
              toggleSwitch(label === "严格直连模式" ? "strictDirect" : "autostart");
            }
          }}
          onClick={() => toggleSwitch(label === "严格直连模式" ? "strictDirect" : "autostart")}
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
                <StatusDot state={online ? "online" : "offline"} />
                {online === null ? "未连接" : online ? "已连接（心跳保活）" : "未连接"}
              </dd>
            </dl>
            <div className="af-annot" style={{ marginTop: "14px" }}>
              地址由首次引导的注册流程写入本机身份档；连接状态来自 presence 心跳。
            </div>
          </div>
        </div>

        <div className="af-card" style={{ marginBottom: 0 }}>
          <div className="af-card-h">
            <span className="af-card-t">连接与路径</span>
          </div>
          <div className="af-card-b" style={{ padding: "0 20px 10px" }}>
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
                  )}
                  {row("开机自启", autostart, "系统登录后自动启动 AeroFold 常驻接收")}
                </tbody>
              </table>
            </div>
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
```
   注：原文件 switches 对象/toggleSwitch 泛型键版全部废弃；row() 工厂内 label→key 映射仅两行，若执行者判断 onClick 与 onKeyDown 双通道重复别扭，可只保留 onKeyDown+tabIndex 或改 Button 化开关——**开关交互形态不变**（af-switch 类名+role=switch+Enter/Space 键盘面，D-24 细则①）。

### T3 接收端设置屏定点改（ReceiverSettingsScreen.tsx，不全文重写）

逐点：
1. `:91` 删 `<Button size="sm">恢复默认</Button>`（死按钮）。
2. `:135-138` 删「磁盘余量 186 GB 可用」整行 `<dt>`+`<dd>`。
3. `:199-217` 「自动刷新」行：删开关 span（`:201-215` 整个 span），dd 文本改纯文本 `恒开启 · 剩余 ≤ 120 s 自动轮换`。
4. `:218-229` 删三行：轮换提前量 / 旧密钥宽限期 / 确认超时（`<dt>`+`<dd>` 各三对）。
5. `:234-333` 「接收行为」卡：整卡替换为：
```tsx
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
```
   同时确定性删除：switches useState 整体（含 autoRefresh 全部剩余键——autoRefresh 唯一消费点已在步骤 3 删）与 toggleSwitch 函数整体（步骤 3、5 后全文件无消费点，保留即 TS6133 build 红）。
6. `:336-365` 「服务器连接」卡：对照 T2 发送端服务器卡真化——地址行=getServerBase host、连通行=presence（本文件需补 import 与 state，照 T2 SettingsScreen 头部三态写法）；删延迟/心跳假文案与死按钮（测试连接/导入导出若有）。

### T4 传输屏真化——TransferScreen.tsx 全文重写

```tsx
import SessionCard from "../components/session/SessionCard";
import { useSessionStore } from "../state/store";

/* 传输屏（UR-03 T4 真化）：会话状态机图例（域文档）+ 真会话卡（store 驱动，
   idle 无会话时空态）。三张假会话卡与假降级对话框已清场——真降级确认由全局
   AwaitingConsentDialog 承担。 */
export function TransferScreen() {
  const sessionId = useSessionStore((s) => s.sessionId);
  const state = useSessionStore((s) => s.state);
  const hasSession = sessionId !== null && state !== "idle";
  return (
    <section>
      <div className="af-page-title">传输</div>
      <div className="af-page-desc">
        链路类型、实测速率、是否占用服务端带宽如实标注——数据全部来自会话事件流。
      </div>

      <div className="af-card">
        <div className="af-card-h">
          <span className="af-card-t">会话状态机（图例）</span>
          <span className="af-card-d">UI 以可读叙事呈现，而非状态码</span>
        </div>
        <div className="af-card-b">
          <div className="af-legendflow">
            <span className="af-statechip">pending 待确认</span>
            <span className="sep">→</span>
            <span className="af-statechip">accepted 已接受</span>
            <span className="sep">→</span>
            <span className="af-statechip">connecting 建链中</span>
            <span className="sep">→</span>
            <span className="af-statechip">relay_verifying 中继验收</span>
            <span className="sep">→</span>
            <span className="af-statechip">awaiting_consent 等待知情决策</span>
            <span className="sep">→</span>
            <span className="af-statechip af-statechip-hl">transferring 传输中</span>
            <span className="sep">→</span>
            <span className="af-statechip">completed 完成</span>
          </div>
          <div className="af-legendflow" style={{ marginTop: "10px" }}>
            侧支：<span className="af-statechip">paused 暂停</span>
            <span className="af-statechip">rejected 拒绝</span>
            <span className="af-statechip">failed 失败</span>
            <span className="af-statechip">expired 过期</span>
          </div>
        </div>
      </div>

      {hasSession ? (
        <SessionCard />
      ) : (
        <div className="af-card">
          <div
            className="af-card-b"
            style={{ padding: "32px 20px", textAlign: "center", color: "var(--color-text-secondary)" }}
          >
            当前无进行中的传输任务——从「发送」页发起投递后，这里显示会话状态机与实时进度。
          </div>
        </div>
      )}
    </section>
  );
}
```
   注（图例双口径，以此为准）：主链 chip = **协议层会话态**（server SessionInfo.state 闭集，含 accepted）——保留 accepted；侧支 = **store SessionPhase 闭集**（`store.ts:42-53`，无 abandoned 故改 expired，无 verifying 故主链删 verifying 分片）。两条判据各管一段，勿交叉套用。

### T5 导航清场（App.tsx + store.ts + 删三文件）

1. `client/src/state/store.ts`：
   - `EndId = "sender" | "receiver"`（删 `"cloud"`）。
   - ViewId 删 `| "inbox" | "browser" | "cloud-dashboard"` 三成员。
   - END_DEFAULT_VIEW 删 `cloud: "cloud-dashboard",` 行。
   - 头注释（:3-4）「cloud 端无侧栏壳……view 固定 cloud-dashboard」句删除/改写为两端口径（不删则 A4 grep cloud 命中注释红）。
2. `client/src/App.tsx`：
   - 删 imports：`TransferScreen` 保留（T4 仍用）；删 `CheckupScreen`? **不删**（checkup nav 保留，T6 占位仍用）；删 `InboxScreen`、`BrowserVariantScreen`、`CloudScreen` 三行 import（`:33-34`、`:37`）。
   - 删接收端 nav 两项：`:87` inbox 行、`:88` browser 行。
   - 删 SCREENS 三映射：`inbox:`、`browser:`、`"cloud-dashboard":`。
   - 删云端管理端按钮（`:539-546`）。
   - `:483` `const nav = end === "cloud" ? [] : ENDS[end].nav;` → `const nav = ENDS[end].nav;`
   - ENDS 声明行 `Record<Exclude<EndId, "cloud">, EndConfig>` → `Record<EndId, EndConfig>`（EndId 已删 cloud，Exclude 语句删除；本步骤与 EndId 同批生效，build 才绿）。
   - `:564-566` cloud 三元分支 → 直接 `<div className="af-shell">`（删 `end === "cloud" ? (<CloudScreen />) : (` 与配对 `)}`，注意 JSX 括号配对）。
   - `:44` 文件头注「cloud 端无侧栏壳」句删除。
3. 删文件：`client/src/screens/InboxScreen.tsx`、`client/src/screens/BrowserVariantScreen.tsx`、`client/src/screens/CloudScreen.tsx`（git rm）。
4. 全局复查 `grep -rn "cloud" client/src --include="*.tsx" --include="*.ts"`：仅允许 demo/ 与注释性残留零处（EndId 已无 cloud，tsc 保证）。

### T6 链路体检占位 + TODO 挂账

1. `client/src/screens/CheckupScreen.tsx` 全文重写：
```tsx
/* 链路体检屏（UR-03 T6 规划中占位）：诊断链路（契约 §3.9 /diag/*）服务端已备、
   客户端未接入——假体检报告/假 NAT 画像已清场，占位明标规划中。 */
export function CheckupScreen() {
  return (
    <section>
      <div className="af-page-title">链路体检</div>
      <div className="af-page-desc">
        发起传输前的三层递进探测：本机网络画像 / 候选路径连通性 / 双向带宽实测（FR-9）。
      </div>
      <div className="af-card">
        <div
          className="af-card-b"
          style={{ padding: "32px 20px", textAlign: "center", color: "var(--color-text-secondary)" }}
        >
          该能力开发中——当前版本未接入诊断链路。发送前可参考「发送」页对端在线状态；传输中的实际速率以会话卡实时显示为准。
        </div>
      </div>
    </section>
  );
}
```
2. `docs/TODO.md` 追加一行（4 列格式）：
`| 2026-09-28 | 待命页「暂停接收」卡真源（服务端 devices/me 有 receiving_paused 字段，客户端零封装——GET/PATCH /me 消费面） | 收文件体验批或 /me 扩参批 | open |`

## §5 验收矩阵

| # | 断言 | 方法 |
|---|---|---|
| A1 | Rust 三闸绿 | `cargo fmt --check -p aerofold-ui && cargo clippy --all-targets -- -D warnings && cargo test`（五代理剥离+CARGO_TARGET_DIR 纪律） |
| A2 | TS 闸绿 | `cd client && npm run build`（Record 穷尽性=类型链完整性的机械保证） |
| A3 | 假数据清场扩面机检 | `grep -rnE "relay\.example\.cn|WIN-OFFICE-BJ|MacBook-Pro-M4|WIN-ARCHIVE-SZ|Lab-WS-01|延迟 28 ms|延迟 32 ms|v0\.5\.0|186 GB|38\.2 GB|412 GB|mirror-cache" client/src/screens client/src/App.tsx client/src/components --exclude=ReceiveScreen.tsx` 零命中（ReceiveScreen 浏览器静态壳白名单表含 WIN-OFFICE-BJ/Lab-WS-01——demo 明标域 §7 不动，另批清场，故排除） |
| A4 | 假面文件清场机检 | `ls client/src/screens` 无 InboxScreen/BrowserVariantScreen/CloudScreen；`grep -rn "cloud" client/src/state/store.ts` 零命中 |
| A5 | 新命令注册+测试 | `grep -n device_id_get client/src-tauri/src/lib.rs` 命中；`cargo test --lib device_id_get_core` 1 passed |
| A6 | 顶栏初值 | 代码面复查：PresenceIndicator 挂载即拉 presenceStatus（真机验证归 UR-04 双实例冒烟） |

## §6 风险与对策

- **R1 ViewId/EndId 删成员连锁**（Record 穷尽/END_DEFAULT_VIEW/nav 数组/imports/文件五处联动）→ D7：tsc 穷尽性检查=机械闸，A2 兜底；执行顺序建议 store 类型先行→App.tsx→删文件→build。
- **R2 cloud 三元分支 JSX 括号配对错**（`:564-596` 区域嵌套深）→ T5 步骤 2 给出确切删改面；build 闸兜底。
- **R3 PresenceIndicator/SideInfo 订阅泄漏**（disposed 竞态）→ 照既有 disposed 模式逐字（UR-02 双屏同法已过 review）。
- **R4 load_or_none 签名臆测** → T1 注明以 identity.rs 实际为准的改写许可（语义不变：缺/损 → None）。
- **R5 键盘导航 1-5 越界**（nav 数组缩短后数字键命中错位）→ `:502` `nav[Number(e.key)-1]` 越界即 undefined 不命中，天然安全；无动作。
- **R6 SettingsScreen 开关交互回归**（原 D-24 键盘面）→ T2 注明交互形态不变约束；Enter/Space 键盘面保留。

## §7 不做什么（边界）

- 不接 /diag/* 客户端链（CheckupScreen 占位即边界；诊断批另行规划）。
- 不接 /me 消费面（设备名/receiving_paused，TODO 已挂）。
- 不动 Onboarding（「稍后再说」不启 presence 的语义保留）。
- 不动 SendScreen/ReceiveScreen/Onboarding/demo 线（demo/demoRun 驱动的假面属 demo 明标域，本单元不扫）。
- 不做托盘闪烁（UR-04 域，TODO 已挂）。
- 不做设置页服务器地址编辑（写入面=身份档重建，属注册流，不在本单元）。

## §8 执行纪律

- worktree 串行（.caliber 派工）；coder 不 push、不 merge；G4/G6 显式路径 git add 完整清单：
  `client/src-tauri/src/commands.rs`、`client/src-tauri/src/lib.rs`、`client/src/lib/api/invoke.ts`（format.ts 本单元零改动故不列——shortId 仅新增消费方）、`client/src/components/ui/PresenceIndicator.tsx`、`client/src/components/ui/SideInfo.tsx`、`client/src/App.tsx`、`client/src/state/store.ts`、`client/src/screens/SettingsScreen.tsx`、`client/src/screens/ReceiverSettingsScreen.tsx`、`client/src/screens/TransferScreen.tsx`、`client/src/screens/CheckupScreen.tsx`、`client/src/screens/InboxScreen.tsx`（删）、`client/src/screens/BrowserVariantScreen.tsx`（删）、`client/src/screens/CloudScreen.tsx`（删）、`docs/TODO.md`、本 plan 文件。.campaign/.caliber 不进 git。
- 删文件用 `git rm`（显式路径）。
- G3：无 token/sid 面（device_id 短形展示，shortId 已然）。
- 提交信息 `feat(UR-03): …`；CI 面 = client-smoke。

## §9 回滚

单 commit 落 main 后 `git revert <sha>`（纯客户端面；含文件删除的 revert 自动恢复三文件）。
