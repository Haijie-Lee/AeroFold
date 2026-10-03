# 全工程深度审计发现汇总（复核版）

日期：2026-10-01 ｜ 方法：三路 complex-purpose 审计（UI / 服务端+中继 / 客户端+crates）→ 三路 code-reviewer 逐条独立复核（CONFIRMED 才留存）｜ 本文件 = program `sec-ui-hardening` 的 context。

复核战果：客户端批 11 条 → 10 留 1 驳；服务端批 16 条 → 14 留 2 PARTIAL；UI 批 22 条 → 21 留 1 PARTIAL。驳回与降级均在条内注明。

---

## 一、安全面 · 服务端+中继（复核留存）

### High

| 编号 | 发现 | 锚点 | 修法方向 |
|---|---|---|---|
| SEC-S1 | compose 内置 JWT 签名种子与 pepper 默认值随仓公开，启动只对空值 fail-fast、不检测默认值；生产 .env 是否覆盖仓库不可证（UNCERTAIN 子条件=需现场核实） | server/compose.yaml:22-24；server/cmd/server/main.go:221-238 | 启动期检测默认值拒启；现场核实并轮换 |
| SEC-S2 | register 免鉴权+零限流（challenge/token 都收 limiter 唯独 register 不收）；`ON CONFLICT (public_key) DO UPDATE SET revoked_at = NULL`——被吊销设备重注册即复活，吊销失效 | server/internal/httpapi/devices.go:100,130-132,363；router.go:119 | register 加 IP 限流；吊销态不随免鉴权 register 重置 |
| SEC-S3 | decodeJSON 全局无 body 上限（全仓仅 idempotency 三端点 1MiB、tus PATCH 64MiB 有）；register 等免鉴权端点可被超长 JSON 打内存 | server/internal/httpapi/devices.go:72-78 | decodeJSON 统一 MaxBytesReader，超限 413 |

### Medium

| 编号 | 发现 | 锚点 | 修法方向 |
|---|---|---|---|
| SEC-S4 | shaper Max=0 时速率随会话时长无界爬坡；授予泵同步放大；配额为客户端自报可绕过；breaker 默认关 | relay/shaper.go:20,177-184；relay/hub.go:443-448；httpapi/relayusage.go:77-82；cmd/m2relay/main.go:156 | 出厂非零封顶+breaker 默认开+per-sid 权威计量（挂起项提级） |
| SEC-S5 | /pair 无并发/速率闸；pairWaits 无 per-sid waiter 上限；consumeAttach 计数点在停靠后——一票可放大停靠占用 | cmd/m2relay/main.go:573-598；relay/hub.go:309-349,516 | per-IP/per-sid 并发上限+pairWaits 队列上限 |
| SEC-S6 | TOMBSTONE 半程重挂腿再断连：teardown 早退不置 dead→同 role 重挂得 4005、僵尸腿可骗双腿判据入 RELAYED（复核降 Low-Medium：窗口 ≤ResumeGrace 60s 有界，非永久卡死） | relay/hub.go:345-347,375-377,601-605,769-815 | teardown 对 TOMBSTONE 置 dead+清 slot+触发 GC 检查+回归用例 |
| SEC-S7 | Noise_XX 握手负载恒空、静态密钥每连接随机、无端外身份锚；fp claim 入票但全服务端零消费——盗票者/恶意中继可主动 MITM 无任何检测手段（「设计了没接线」） | crates/aerofold-transport-relay/src/connect.rs:161-258；server/internal/relayticket/relayticket.go:43；relay/hub.go:294-302 | fp/指纹接入握手（设计先行）；trust model 文档修正「防被动不防主动」；消费 TODO 行 24 FPX 注记 |
| SEC-S8 | 两 http.Server 缺 Read/Write/Idle 超时（server 仅 ReadHeaderTimeout、m2relay 零超时）；8080 绑 0.0.0.0 依赖仓库不可见的 compose.override 收口 | cmd/server/main.go:347-351；cmd/m2relay/main.go:691；server/compose.yaml:40 | 补超时；override 入库或启动断言监听面 |
| SEC-S9 | 根 .env 存在活跃阿里云 AK/SK 明文（gitignored；值长 24/30 非空）——**既有裁定：TODO 行 8（2026-09-23）用户裁定「工程环境，不轮换」**，处置尊重裁定，可选=移出仓根/临时 STS | .env | 维持裁定+文档化风险 |

### Low（小项清扫批）

L-1 ticket 经 URL query 传递，开 access log 即泄票（当前 Caddyfile 无 log 指令，条件性）｜L-2 CREDIT 帧带内明文 8B 不受 Noise 保护｜L-3 XFF 首跳信任（helpers.go:18-24、m2relay/main.go:744-752）｜L-4 tus PATCH offset TOCTOU（影响仅自报账面）｜L-5 幂等键「TTL 窗内无 per-client 上限」（复核收窄表述）｜L-7 relayticket 错误文本含完整 sid（现实泄露出口≈0，登记防回归）｜L-8 guest 票 bearer 语义（随 SEC-S7 一并解决）。

复核零发现维度（服务端）：SQL 注入（全参数化）、路径穿越（服务端不落用户字节）、日志机密纪律（ticket/token 零入日志、sid 全 %.8s——实际全做到）、JWT 算法混淆（双面白名单）、会话归属（partyOr404 全链）、状态机并发（条件 UPDATE）、STUN 放大（≈1.6×+令牌桶）、供应链（无大坑版本）、信用执法（无双花面）。

## 二、安全面 · 客户端+crates（复核留存）

| 编号 | 发现 | 锚点 | 严重度（复核后） |
|---|---|---|---|
| SEC-C1 | **文件名盘符穿越**：validate_name 仅拒 `/` `\` NUL，放行 `:`；rustc 探针实证 `join("C:evil.txt")` 整替基路径→恶意发送方经 HELLO name 把文件写出接收目录（单组件驱动器相对路径，落点=各盘 CWD，rename 覆盖语义+内容全控）。同族：保留设备名（CON/PRN/NUL…）、尾随点/空格、recv.db/f0.part 冲突覆盖 | crates/aerofold-wire/src/transfer.rs:224-236；crates/aerofold-recv/src/partfile.rs:87-91；crates/aerofold-recv/src/session.rs:321-326,356 | **High（必修）** |
| SEC-C2 | CSP null（tauri.conf.json:16）——前端纯本地资产实际可利用性低 | client/src-tauri/tauri.conf.json:16 | Low（复核降级） |
| SEC-C3 | release 包启用 devtools（Cargo.toml:20，注释自认应移除） | client/src-tauri/Cargo.toml:20 | Low（复核降级） |
| SEC-C4 | identity.json 明文+fs::write 直写无 tmp+rename+refresh 无锁 load-modify-save——断电/并发可撕裂→强制重注册→对端关系失联 | client/src-tauri/src/identity.rs:106-125；rest.rs:321-354 | Medium |
| SEC-C5 | Low 五件：diag_trace 零脱敏通道（commands.rs:1494-1506）；URL 拼接无白名单（commands.rs:171,554,595,613,659,1332）；Mutex poison→panic 面（send_engine.rs:218 等+relay conn.rs poll 域）；recv 无磁盘预算校验（transfer.rs:299 上限 2^53-1，可造稀疏 .part）；env 注入通道生产保留（维持现状+文档注明即可） | 见左 | Low |

**已驳回不录**：审计 M4「strict 直连 FPX 裸 UDP 交换无认证 MITM」——复核驳回：FPX 帧走 Noise_XX E2E 中继控制信道（strict_direct.rs:363-374 的 relay.write_all），裸 UDP 攻击者拿不到 pinned fp。残余=Noise 静态键连接级临时生成无设备身份绑定（恶意中继本身可双向终结），并入 SEC-S7。

## 三、UI 面（复核留存 21 条 + 1 PARTIAL）

### P0
- **UI-1**：awaiting_consent 生产死端——AwaitingConsentDialog 开窗源带 `import.meta.env.DEV` 闸（:97-101，头注自认生产不可达），而 ws.ts:349-361 below_floor 仍推入 awaiting_consent；该态下 SessionCard 取消钮要求 transferring（:208），生产无任何操作入口。修法需后端 confirm 端点（feature 性质）。

### P1
- **UI-2** 设置三开关写失败 `.catch(() => {})` 静默（SettingsScreen.tsx:53,57,61）——strict_direct 是安全策略，静默失真危险
- **UI-3** sendCancel/answerCancel 无 catch，reject 静默（SessionCard.tsx:104,164）
- **UI-4** 危险操作零二次确认：取消传输（SessionCard.tsx:208-218）、全部清空（SendScreen.tsx:423-430）、立即刷新废钥（ReceiveScreen.tsx:1014-1016）单击即执行；全库无确认弹窗组件
- **UI-5**（PARTIAL 修正）WS 断线页头不可见：无全局断线横幅；页头 PresenceIndicator 走 Rust 侧独立 presence 连接（假健康态，ws.ts:8-10 头注自认）。复核修正：两处分支均置 receiverOnline=false，非「只 console.error」
- **UI-6** 槽位表只读、满 5 把后 KEY_SLOT_LIMIT_REACHED 无撤销出口死锁（ReceiveScreen.tsx:1239-1243,1287；invoke.ts 无 revoke/delete 命令）

### P2（13 项）
UI-7 null 态伪装业务真值（ReceiveScreen.tsx:1426「未暂停」/SettingsScreen.tsx:110「未连接」）｜UI-8 sessionReject 失败照常关窗（AwaitingConsentDialog.tsx:140-147）｜UI-9 dragOver 无效反馈（borderColor 覆盖同色，SendScreen.tsx:440 vs app.css:277-278）｜UI-10 状态枚举英文直渲×4（InboxScreen:325,425、ReceiverHistory:187、SenderHistory:243）+错误码裸奔｜UI-11 每次启动弹首次引导（App.tsx:555 无持久化）｜UI-12 窗口无 minWidth（tauri.conf.json）｜UI-13 间距 token 零消费+80-135 处内联 px｜UI-14 Onboarding 自绘 mask 无焦点陷阱/Esc（Onboarding.tsx:93-98）｜UI-15 无 prefers-reduced-motion（app.css 全文零命中）｜UI-16 af-brow 死 CSS（app.css:720-749 零引用）｜UI-17 体检屏占位+按钮置灰（耦 TODO 行 29/30）｜UI-18 Onboarding 陈旧文案（:138 镜像缓存已删/:182「允许发送」开关不存在）｜UI-19 switch 无 aria-label×9｜UI-20 密钥输入框无 label（SendScreen.tsx:555-562）｜UI-21 临时密钥自动刷新开关缺失（设计稿承诺）｜UI-22 part 残留清理面无数据源（耦 TODO 行 38）

### P3（5 项）
fmtSize 四份拷贝+MB 小数位不一致｜「上线后自动提醒我」死 checkbox（SendScreen.tsx:157,689-691）｜SessionCard 全量订阅逐事件重渲染（大文件 2.5 万事件压力）｜长文件名/sessionId 无截断｜FR 编号上侧栏（App.tsx:66-68,77）。列表虚拟化暂缓（千条内无感）。

复核肯定项：token 纪律（tsx 零硬编码 hex、96 处字号全走 token）、异步四态覆盖 11/14、WS 假健康头注诚实、轮询面 6 处定时器全有界、响应式断点链完整。

## 四、TODO 存量 17 open 分类

- **阻塞外部（不在本程序）**：行 41 push 通道（用户侧网络）、行 54 CI 三闸首跑（随 push 恢复）、行 33 通知点击 API（插件无桌面事件）、行 34 托盘运行时实测（需真机，归 UC-03 物理合并场）
- **触发式观察行（不入程序）**：行 17 QUIC 多流（吞吐不达 NFR 时）、行 19 版本复核（下次根表变更）、行 26 rusqlite 基线（CI 劣化时）、行 44 /history 过滤（数据量变大时）、行 31 punch flake（第三次目击即修）
- **本程序消费**：行 24 FPX 信任注记→SEC-S7；行 29/30 体检批→CHK-01 sketch；行 38 abandoned 清理→M3-01 sketch（UI-22 同耦）；行 5 file_id 查表→M3-01 sketch；行 32 mock_http→M3-01 sketch；行 20 cache_root→M3-01 sketch；行 36 控制帧优先→M3-01 sketch

## 五、跨批耦合与裁定事项

1. **用户护栏裁定**：「B 档 merge 后物理验收清账前不开新 feature 程序」——本程序主体为修复性质；UI-1 接线与 UI-6 密钥管理含 feature 性质（新端点/新操作面），列为 sketch 待裁定。
2. **SEC-03 含现场核实**：ssh ECS 查 /opt/aerofold/server/.env 是否覆盖默认值（既有 runbook 通道）。
3. **数据面铁律**：SEC-04/05 触 server/internal/relay/（hub.go/shaper.go）、SEC-01 触 crates/——charter 须逐单元显式授权触碰面。
4. 体检批 CHK-01 消费 UI-17+TODO 29/30；M3-01 消费 TODO 5/20/32/36/38+UI-22。
