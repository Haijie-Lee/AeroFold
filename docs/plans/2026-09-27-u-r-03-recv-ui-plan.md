# U-R-03 接收端 UI plan（caliber ML · aerofold-recv 单元 3/4）

- 日期：2026-09-27；分支 `2026-09-27-u-r-03-recv-ui`（基于 U-R-02 末笔 1d90e29）
- brief `.campaign/program/U-R-03-brief.md`；台账 `.caliber/exec/2026-09-27-u-r-03-recv-ui/progress.md`；门证据 `.campaign/evidence/recv/r03-recv-ui.md`

## §1 对齐快照

**目标重推**：接收端产品化 UI——①常驻托盘（Tauri tray-icon：关闭窗=隐藏驻留/托盘菜单显隐退出）；②确认弹窗四要素核对补全（FR-5.2：设备名/IP/文件清单含大小/总大小——U-R-02 弹窗已有，核对补缺）；③白名单管理（ReceiverSettingsScreen 实化：GET/POST/DELETE /api/v1/allowlist——server 面全在含分页）；④临时密钥轮换最小实现（FR-3.6a 倒计时自动轮换 ≤renew_ahead 120s 生成新钥+旧钥 grace / FR-3.6c 手动刷新立即失效 / FR-3.6d 倒计时环——**最小**=自动+手动+TTL 展示，5 槽位固定密钥管理（FR-3.13/C14）不属本单元）；⑤系统通知（FR-5.1 pair.request 通知+FR-5.5 完成通知+一键打开目录）；⑥接收目录选择（FR-5.3 默认 `%USERPROFILE%\Downloads\AeroFold`，dialog 选择+持久化）；⑦进度展示补全（FR-5.4 总+单文件——SessionCard 接收卡扩展）。不含：真链（U-R-04）/固定密钥槽位/审计日志 UI（后续批）/体检 UI（TODO 挂起）。

**道层**：server 契约面零改动（allowlist/keys 端点与分页契约逐字消费）；Tauri 插件最小钉版（tray/notification/dialog 三件，capabilities 最小权限）；UI 线静态屏实化不破 D-24（接收侧三屏从静态壳变真数据，发送侧不动）。失败形状 = 插件 feature 链拉 aws-lc/轮换时序打断进行中会话（FR-3.6b 暂停面）/通知在无窗口态丢失。

**五维复量**：影响面 = client/src-tauri（tray/插件接线+命令）+client/src（四屏实化）；风险 = 中（插件生态面首引）；维持 ML。

**前提**：①server allowlist/keys 面全在（allowlist.go/keys.go+集成测试）；②U-R-02 弹窗/recvProgress/SessionCard 接收卡在案；③Tauri 2 capabilities 现「零特权」——插件权限条目为必改面；④tauri-plugin-{notification,dialog} 版本对齐 tauri 2 主版本（T0 实测回填）；⑤pnpm build 形态同前。

## §2 GC（沿前单元）

GC-A 白名单：client/ 全域 + docs 治理面 + Cargo.lock；**禁碰**：server/、crates/、tools/、wire/、契约页、tauri.conf.json 主结构（capabilities 文件与 Cargo.toml features 属授权面）。
GC-B 验证闸：workspace 187/0 基线；src-tauri 三闸；前端三闸；白名单两段式（1d90e29）；aws-lc 含插件链；**UI 实化屏无既有测试面——验证=build+prettier+no-mock+Rust 侧单测（命令/轮换时序）**。
GC-C 插件纪律：三插件恰所需 feature；capabilities 权限条目最小集（notification default/dialog open+save）；版本实测回填注释。
GC-D commit：每任务一；T 末证据零 commit。

## §3 Review Focus

1. 轮换时序（FR-3.6b：待确认/进行中会话时自动轮换暂停——判定源=store 状态）；2. 通知到达面（托盘无窗口态 pair.request 通知不丢）；3. allowlist 契约对账（分页 cursor/指纹校验 400 面）；4. 目录持久化与 run_recv root 一致性（选择目录→设置→answer_start recv_root 链）；5. G4（密钥明文只在创建响应一次性回显，禁入日志/store 长驻）。

## §4 契约矩阵

- **C-1 Tauri 接线**（彩排 F3/F8/F11 回填）：Cargo.toml `tauri = { features += "tray-icon" }` + `tauri-plugin-notification = "2"` + `tauri-plugin-dialog = "2"`（实测回填）；**npm 面**：`npm install @tauri-apps/plugin-notification@2 @tauri-apps/plugin-dialog@2`（package.json/package-lock.json 在 client/ 白名单；node_modules npm 装、脚本 pnpm run——U-C-03 F11 判例）；lib.rs 注册两插件+托盘（`tauri::tray::TrayIconBuilder`+菜单显隐退出；CloseRequested `api.prevent_close()+hide()`）；capabilities/default.json permissions 恰五条：`notification:default`/`dialog:allow-open`/`core:window:allow-show`/`core:window:allow-set-focus`/`core:window:allow-unminimize`（单源——GC-C 同此口径，通知点击聚焦需 window 面，缺则全绿假死）。
- **C-2 密钥轮换器** `keyring.rs`（彩排 F1/F2/F6/F10/F12/F15 回填）：
  - **服务端面**（keys.go 实文）：GET `/api/v1/receive/keys`（仅 cursor/limit，**无 type 过滤**）→ `{keys:[{key_id,type,prefix,created_at,expires_at,state,rotated_from}],cursor}`——客户端过滤 `type=="temp" && state=="active"`（created_at DESC 首条即当前）；**轮换走 rotate 端点** `POST /keys/{id}/rotate` body `{immediate:bool}`（须 JSON body 空也发 `{}`）——自动轮换 `{immediate:false}`（旧钥入 grace 120s+rotated_from 血缘，FR-3.6a）；手动刷新 `{immediate:true}`（旧钥即刻 revoked，FR-3.6c）。
  - **暂停桥**（F2）：壳内 `AtomicBool` + 命令 `keyring_set_paused(paused:bool)`；TS 侧 App.tsx store 订阅（incomingRequest≠null 或 state=="transferring" 时 invoke true，否则 false）——FR-3.6b。
  - **可测 seam**（F12）：决策纯函数 `decide(now, current: Option<KeyState>, paused) -> Action{Rotate{immediate},Wait{ttl},Poll}`（tokio start_paused 单测）+ HTTP 腿经 commands.rs `test_http` 手卷应答器；`KeyRing::start(app,…) `薄壳（setup hook 启动——lib.rs setup；token 缺失 60s 退避重试）。
  - 明文缓存内存（G4：不入磁盘日志；复制命令取内存值——FR-3.3 一键复制）；`key-rotated` 事件（明文+到期时刻）；`key_rotate_now`/`key_copy_current` 命令；TTL 配置读 settings.key_ttl_minutes。
- **C-3 白名单管理**（彩排 F7 回填——**落点=ReceiveScreen 既有白名单卡**（骨架在 :459-545 六列表格），ReceiverSettingsScreen 不承接白名单）：rest.ts `getAllowlist(cursor?)/addAllowlist(sender,fingerprint)/removeAllowlist(sender)`（契约 §3.4 逐字；分页 {entries,cursor} 包络；指纹 64 位小写 hex 表单校验对齐 allowlist.go:32-42）；ReceiveScreen 白名单卡实化（列表真数据/录入表单/移除确认）；发送侧三屏零改动。
- **C-4 通知+打开目录**（彩排 F4/F9 回填）：TS 侧 JS API 发通知（事件源全在 TS）：pair.request → 通知「{设备名} 请求发送 {n} 个文件」+ onNotificationClicked → window.show()+setFocus()；session-done → 「接收完成」通知；**ReceiveScreen 临时密钥卡实化**（F4——listen key-rotated → 组件态（不入 store 长驻）→ 倒计时环+复制按钮（key_copy_current）+手动刷新（key_rotate_now））；**open_recv_dir 命令**（F9）：`std::process::Command::new("explorer")` + 路径=recv_dir（设置面内值，白名单校验=必须存在且目录），`#[cfg(windows)]` 守卫；SessionCard 完成卡「打开目录」按钮接它。
- **C-5 目录选择+settings 契约**（彩排 F5/F10 回填）：Settings 增 `recv_dir: Option<String>` + `key_ttl_minutes: Option<u32>`（均 `#[serde(default)]`；None=默认 `%USERPROFILE%\Downloads\AeroFold`/10min）；**去 Copy derive**（String 面）+涟漪：4 处单测构造+invoke.ts Settings 接口；**set_settings 改 load-modify-save**（保未知字段——防翻开关抹 recv_dir）；`get_recv_dir/set_recv_dir` 命令（get 惰性 create_dir_all 幂等）；ReceiverSettingsScreen：目录显示+「更改」（dialog open directory）+TTL 下拉（1-60min）；answer_start recv_root 优先级 settings.recv_dir > AEROFOLD_RECV_DIR env > 默认（env 降为调试面仍最高——**钉死序：env > settings > 默认**）。
- **C-6 进度补全**（彩排 F14 回填）：`RecvProgress.files: Record<number, {acked_in_file, total_in_file, verified}>`（字段名逐字对齐 recv_answer.rs 载荷）；RecvBridge 三改动点（file-progress 写 files+聚合、file-verified 置 verified、session-done 终态）；SessionCard 接收卡渲染每文件行+总进度。
- **C-7 非目标**：固定密钥 5 槽位/审计日志 UI/二维码（密钥复制走文本，二维码后续批）/体检 UI/真链（U-R-04）。

## §5 任务序列

- T0：C-1 插件接线（crate+npm+托盘+capabilities 五权限）；三插件链 aws-lc 核查；pnpm build 过（JS 包就位证）。
- T1：C-2 keyring（decide 纯函数+rotate 端点+暂停桥 AtomicBool+命令三件）——单测（start_paused：轮换窗/暂停面/手动/rotate immediate 两种 body 形态）。
- T2：C-3 白名单三封装+ReceiveScreen 白名单卡实化。
- T3：C-4 通知（JS API+点击聚焦）+ReceiveScreen 密钥卡实化（倒计时环/复制/手动刷新）+open_recv_dir 命令+SessionCard 打开目录按钮。
- T4：C-5 settings 契约（双字段+load-modify-save+去 Copy）+目录选择 UI+TTL 下拉+recv_root 优先级链；C-6 进度 files 面；弹窗四要素核对补缺。
- T5：登记批（TODO：槽位/二维码/审计/通知无窗态实测挂起；learnings）。
- T6：门证据+§6 全量（零 commit）。

## §6 验证总纲

workspace 187/0；src-tauri 三闸+新增单测；前端三闸；白名单两段式（1d90e29）；aws-lc（tauri 插件链入树后）；capabilities 最小性（无多余权限条目）。

## §7 风险

R-1 插件 feature 链拉 aws-lc（T0 tree 闸）；R-2 托盘 Windows 图标资源（icon 占位=现有 default icon 复用）；R-3 ~~轮换与 server TTL 语义~~（彩排 F6 销：rotate 端点+grace 服务端已有）；R-4 无窗口态通知+点击聚焦实测清单（隐藏窗态点击通知→窗口回前台——R-4 验证项；不可测环境则 TODO 登记）；R-5 发送侧零 diff 口径=SendScreen.tsx/App.tsx SendBridge 零文件改动+AwaitingConsentDialog 仅 realOpen 渲染分支改动（行级 diff 证据）+mockOpen 分支零逻辑变化。

## §8 skill 映射

T0（插件纪律）/T1（TDD 虚拟时钟+纯函数 seam）/T2-T4（契约对账+轻任务）/T5-T6（落盘）。

## §9 勘误

| # | 位置 | 原文 | 修正 | 来源 |
|---|---|---|---|---|
| §9-0 | 全文 15 处 | 彩排 15 发现（P1×5：F1 GET 无 type 过滤+选中 fixed 钥永不轮换；F2 暂停判定跨语言矛盾（Rust 读不到 TS store）；F3 npm JS 包面整体缺失；F4 ReceiveScreen 密钥卡实化任务漏（复制/倒计时全无既有实现）；F5 set_settings 全量覆写抹 recv_dir；P2×5：F6 绕过服务端 rotate 端点（grace 语义已有）；F7 白名单骨架在 ReceiveScreen 非 ReceiverSettingsScreen；F8 core:window 权限缺→点击通知假绿死；F9 打开目录机制悬空；F10 settings 字段契约+Copy 涟漪未钉；P3×5：F11 权限集两处不一致/F12 可测 seam/F13 零 diff 口径矛盾/F14 files 形态未收敛/F15 启动接线） | 15/15 回写：列表过滤 type==temp&&active/AtomicBool 暂停桥/npm 装包/T1 密钥卡实化入 C-4/load-modify-save/**rotate 端点 immediate 双态**/白名单落 ReceiveScreen/capabilities 五条单源/open_recv_dir 命令/双 Option 字段+去 Copy/决策纯函数 seam/零 diff 行级口径/files Record 形态/setup hook+60s 退避+惰性 mkdir | caliber:plan-reviewer 彩排（2026-09-27，agent_4cf1f8d9；verdict FIX-FIRST→修复后放行） |
