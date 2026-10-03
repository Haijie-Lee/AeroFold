# usage — AeroFold 使用手册

> 何时读：装好之后日常怎么用。安装/升级/卸载/自启/服务器地址注入的唯一真源 = docs/runbooks/bundle-ops.md，本文不重复。
> 事实出处：client/src-tauri/src/commands.rs（目录链 env 实名）、client/src/lib/checkup.ts（档位成本文案）、docs/runbooks/dual-instance.md §1/§5（隔离三件套与诊断日志）、docs/known-issues.md（已知边界）；2026-10-03 实读。

## 1. 两个角色

- **发送端**：选文件发给已配对的设备；可常驻可即用。
- **接收端**：常驻待命（建议开开机自启），收到传输自动开始；可手动暂停接收（待命页暂停卡）。

## 2. 首次启动（每机一次）

启动 → 引导页「下一步」→「连接」注册设备。身份密钥落本机应用数据目录（Windows `%APPDATA%/com.aerofold.app/aerofold/`；macOS `~/Library/Application Support/com.aerofold.app/aerofold/`）；卸载不清数据则重装保留身份。

## 3. 配对

两台设备先建立信任：发送方发起配对 → 对方确认后出现在彼此列表。配对凭设备公钥（注册时本机生成）；密钥轮换/撤销入口在设置页。免确认投递由接收端白名单控制（固定密钥场景）。

## 4. 发送与接收

- **发送**：发送页拖入或选择文件（可多选）→ 选对方 → 开始；传输中显示进度/速度/预计剩余。
- **接收**：待命页显示在线状态；来件自动接收，落接收目录（默认 `%USERPROFILE%/Downloads/AeroFold`，设置页可改；也可用环境变量 AEROFOLD_RECV_DIR 预设）。
- **收件箱**：未完成的传输以「继续」恢复断点续传；过往收发在历史双屏查。
- **暂停**：任一端可暂停，暂停后可从断点继续。

## 5. 链路体检（可选）

发送前可跑「链路体检」评估网络：快速档约 10 秒（单向上行满速探测，计量网络下预计消耗流量至多数十 MB）；深度档约 100 秒（双向满速 + 中继环回对照，消耗流量可达数百 MB，计量网络注意）。体检需要对方在线且会话数据支撑；结果为空/降级是诚实报告，不是故障。

## 6. 设置项速览

- 接收目录 / 暂停接收 / 开机自启 / 严格直连模式（禁中继兜底，直连失败即失败）/ 自动续传。
- 服务器地址默认内置；换自己的服务器 → docs/runbooks/server-self-host.md。

## 7. 已知边界（诚实清单）

- 崩溃/断网中断的传输：续传只覆盖主动暂停场景；崩溃场景的恢复入口当前不浮出（KI-038，档与数据完好，可重发）。
- 体检报告的候选路径面需要真实配对会话支撑；无关联会话时体检入口数据可能为空。
- 传输失败时失败卡显示错误码——诊断第一证据；完整日志：`%LOCALAPPDATA%/com.aerofold.app/aerofold-debug.log/aerofold-debug.log`（嵌套目录为已知小 bug，多实例共享按时间戳分窗）。

## 8. 同机双开（开发/演示）

同机两个实例互发：docs/runbooks/dual-instance.md——身份必须逐实例隔离（AEROFOLD_IDENTITY_DIR / AEROFOLD_RECV_DIR / WEBVIEW2_USER_DATA_FOLDER 三件套 env），settings.json 全局共享翻面即生效。
