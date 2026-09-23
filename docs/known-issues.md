# Known Issues — 执行期登记（exec-forge §收尾产出；caliber 阶段 6 触发核查 / plan-forge 工序 1 选材消费）

> 条目来源：执行期审查（终审 / 审查门 / 评估 loop）裁定为「真实但不值得当轮排期」的发现。写入权限：编排者与审查席；其他角色只读。
> **重访触发必填**——禁写「以后再说」类空触发；无触发条件的条目不得入本表。
> 关闭 = 状态改 `closed` 并补关闭理由，**不删除原行**——处置留痕。

| ID | 日期 | 来源(plan/任务) | 发现 | 类别 | 重访触发 | 状态 |
|---|---|---|---|---|---|---|
| KI-001 | 2026-09-22 | 2026-09-21-ui-handoff-integration-plan / 终审 | `docs/AeroFold-需求规格与技术架构报告.html` 仍为 **v0.5**，而同目录 SRS 已升至 **v0.8**；`README.md` 导览行将「SRS **v0.8**」与「可视化报告 HTML」并排陈列，易被读作同版【2026-09-22 关闭】SRS 升 v0.9 后已重跑生成脚本，报告 HTML 与 SRS 同版（v0.9）。 | 其他 | 下次需要对外展示 SRS 时；或 M2 启动前整理 docs/ 基线时 | closed |
| KI-002 | 2026-09-22 | 2026-09-21-ui-handoff-integration-plan / 终审 | `docs/build_report.py:5` 的 `BASE = r"C:\Users\Administrator\WorkBuddy\2026-09-20-19-14-14"` 硬编码**已不存在的路径** → 报告生成脚本当前不可运行，故 KI-001 无法直接靠重跑脚本消解【2026-09-22 关闭】BASE 改为 os.path.dirname(os.path.abspath(__file__))，脚本可在仓库内运行。 | 其他 | 处置 KI-001 时（需先修 BASE 才能重生成报告） | closed |
| KI-003 | 2026-09-22 | 2026-09-22-srs-v09-registry-and-latency-plan / 阶段 5 独立审查 | `docs/designs/web-ui/index.html` 与 `hifi.html` 的 KPI 卡内引用 `NFR-3.4` 处仍写「判定延迟 ≤ 15 s」，而 SRS v0.9 已统一为 **≤ 45 s**。本轮**有意不回改**原件（sha256 是收编时点原物哈希，改则溯源清单失真），改为在该目录 `README.md` 追加**勘误指针**处置 | 其他 | 设计稿需要重新交付 / 再生成时；或 M2 启动前整理 docs 基线时 | open |
| KI-004 | 2026-09-22 | U-M1-02 终审 deferred（评估 #6） | `device_auth_challenges` 无生产回收，行随注册/挑战单调累积（数据膨胀）；低成本修法 = Consume 成功后同事务 DELETE + 过期行清扫 | 数据 | M5 压测/表膨胀治理批（与 auth_attempts/lockouts 膨胀同批处置） | open |
| KI-005 | 2026-09-22 | U-M1-02 计划强制（评估 #7） | NonceStore Issue/Consume 用 `context.Background()`，不随请求取消（nonce.go:57/:70；plan 锁定签名无 ctx） | 其他 | auth 包签名重开轮（审计/信封重构）时传入请求 ctx | open |
| KI-006 | 2026-09-22 | U-M1-02 计划强制（评估 #10） | `Config.Auditor` 收而不用——keys 审计实际在 Service 内同事务（F7），router.go 死装配字段 | 其他 | 下次 httpapi 装配轮：审计消费面仍缺则删字段【2026-09-23 刷新：U-M1-06 plan §4 Q8 裁定本单元无 httpapi 装配面不命中，触发顺延】 | open |
| KI-007 | 2026-09-22 | U-M1-02 执行引入（评估 #11） | rotate handler 响应回读直挖 `svc.DB` 绕过 Service 抽象（keys.go:207-213；读回本为不复刻 ttl 规则，零行为缺陷） | 分层 | keys Service 扩读面（新端点/批量读）时抽 GetByKeyID 收编 | open |
| KI-008 | 2026-09-22 | U-M1-02/U-M1-03 R4 复议维持（评估 #13） | challenge 401 与 token 验签前三分支 401 不 Record——IP 维限流计数盲区（devices.go:273/285/294），垃圾请求不计锁可无限打 DB | 限流 | M2 联调轮：三分支补 Record(false)+断言更新【2026-09-23 U-M1-07 收口刷新：会合/API 面并入自研方案（R15 方向 A），与中继改造合并排期】 | open |
| KI-009 | 2026-09-22 | U-M1-03（评估 #17） | TestNewInvalidAddr 触发 go-redis stderr 噪声（断言全 PASS，测试输出卫生） | 测试 | go-redis 升级或 redisc.New 增 logger 注入时静音 | open |
| KI-010 | 2026-09-22 | U-M1-03（评估 #20） | `session.Create` 空 keyID 写侧不归 NULL——空串被 FK 拒→500 非静默；生产两入口恒非空无触发路径（防御缺口） | 其他 | session.Create 新增调用方或 keyID 可空来源出现时先归 NULL | open |
| KI-011 | 2026-09-22 | U-M1-03 计划强制（评估 #21） | pair `recordSuccess` 先于 `Sessions.Create`（plan 校验序 8) 字面，两轮终审复核维持）——副作用 500 时 receiver/IP 桶计数虚高 | 限流 | pair 校验序重构/限流口径再裁定时把 Record 挪到副作用全成后 | open |
| KI-012 | 2026-09-22 | U-M1-04 终审 a（评估 #22） | files `CreateForSession`/`UpsertMetadata` 双 INSERT 体逐字重复（service.go:59-74/88-103；DRY，批 ≤9 无性能面） | 其他 | files 第三调用方出现或 files 表扩列时抽私有 insertBatch | open |
| KI-013 | 2026-09-22 | U-M1-04 终审 b（评估 #24） | sweeper 测试 goroutine 无 t.Cleanup 收口（泄漏但跨 fixture 无共享、ECS 12 轮证实休眠无害） | 测试 | sweeper 测试 fixture 重构（引入共享态/并行化）时补 | open |
| KI-014 | 2026-09-22 | U-M1-04 终审 c（评估 #25） | teardown `pool.Close` 先于迟到连接 cleanup 的 SASL 错误日志噪声（无断言影响） | 测试 | teardown 助手重构或 CI 日志降噪轮处理 | open |
| KI-015 | 2026-09-22 | U-M1-04 终审 d（评估 #28） | `measured_mbps` 无上界：≥10^6 撞 NUMERIC(8,2) → 500（安全失败无脏写；sessions.go:447 仅校验非负） | 契约 | M2 path/resume 契约负例集补全时加上界 400（badField=measured_mbps） | open |
| KI-016 | 2026-09-22 | U-M1-04 终审 Minor-②（评估 #31） | 累计超限 400 可遗留 ghost 过滤计数（CountGhostFiltered 按 §7-1 步序先于 Add；单批 400 零计数——两形态分离已注记 U-M1-04 plan §13，语义无害） | 埋点 | M2 埋点严格化（计数移 Add 之后）或指标对账时 | open |
| KI-017 | 2026-09-23 | U-M1-06 终审（评估 #2；澄清裁定承诺补登记） | 中继域名 203-0-113-10.sslip.io 非 PSL 域 → Let's Encrypt 全局共享 50-cert/7天 限额可撞墙；sslip.io 第三方 DNS 无 SLA（中断则中继 TLS 域名失效）；「生产期迁移自有域名」澄清裁定承诺登记于此 | 域名/证书 | M1 收口 REVISION 域名决策时；或 LE 续期 429/撞配额墙时；或真实公网客户端接入前 | open |
| KI-018 | 2026-09-23 | U-M1-06 终审（评估 #3；T4 执行期环境发现） | 本机（网络性质发现时未确认，原标「家宽」；用户 2026-09-23 口径=企业宽带，U-M1-07 T2 步 0 复核）到中继目标路径存在 TLS 干扰：TLS 1.2 握手被中途关闭 + rustls 长连接 established 前中流切断（openssl 1.3 放行；判别链 9 项 + 服务端 ERROR 时间戳逐秒吻合反证，证据 u06-relay-stun-deploy.md §10）；服务端与 SG 无责。自有客户端 rustls=TLS1.3 不受 1.2 掐断影响，但长连接稳定性存疑 | 网络环境 | **终态（2026-09-23 U-M1-07 三网实证）**：≥3 独立客户端网络（企业宽带/联通蜂窝/家用宽带 ISP）对 iroh 中继协议流行为级过滤（两种子形态：宽带系达后端死于 established 前、蜂窝系未达后端），普通 HTTPS 对照全通。用户已裁定 R15 方向 A（自研会合+QUIC 直连+Go WS 中继，progress 台账裁定行） | M2 自研会合落地后复测 iroh 直连面；过滤演化观察（隔期 30s 预检） | open |
| KI-018a | 2026-09-23 | U-M1-07 T1 预检（coder 归因链 + 编排者复核） | **KI-018 升级实录**：同日两次采样对比——上午（TUN 关闭基线）rustls 中继连接 2/2「握手过、中流死」；下午（TUN 重新生效叠加）TLS 握手层 0.08-0.10s 即死（curl --resolve 保 SNI 钉 IP ×3 + 裸 IP 同切，非 SNI 过滤）、ECS relay 日志零连接痕迹、且**中继目标经本机 Clash 代理路径同样死**（GeoIP,CN 直连规则从本机出口）。结论修正（同日编排者复核）：「握手层即死」系 TUN 叠加混淆——TUN 关闭后形态回到上午基线（openssl TLS1.3 握手过、服务端见 did-not-reach-established ERROR 10:04:28Z 对应 rustls 预检、/relay-v1 WS 升级请求亦能到达服务端）。**稳定形态 = TLS 层与 URL 路径均不键控（同 SNI healthz/WS 请求全通），键控中继协议流行为特征（TLS 记录尺寸/时序形态）**；rustls 中继建连全天 0/3。域名迁移（KI-017）预期非解药；A 端实测需换出口（蜂窝）；企业宽带出口中继可用性列入 KI-018 定量面 | 网络环境 | 【2026-09-23 触发已耗散】A 端出口切换已测（蜂窝仍死）；域名迁移同日脱钩（SNI/URL 均不键控）——本行转为采样过程档案，活触发见 KI-018 终态行 | closed |
