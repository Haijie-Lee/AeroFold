# learnings 索引（AeroFold）

> 一行一文件；新 learning 落档即追加（docs/README.md §9）。建立：2026-09-21 by caliber:init-docs

| 日期 | 文件 | 何时需要 |
|---|---|---|
| 2026-09-21 | [2026-09-21-ui-handoff-ingestion-postmortem.md](2026-09-21-ui-handoff-ingestion-postmortem.md) | 收编外部交付物到 docs 体系时；再走 caliber L 级流水线前；写含 `grep` 断言的 plan 时 |
| 2026-09-22 | [2026-09-22-plan-dictated-text-propagation.md](2026-09-22-plan-dictated-text-propagation.md) | 写/审任何「逐字替换」型 plan 时（尤其含 `grep -c` 断言期望值、或让执行者粘贴整段文本）；派遣独立审查者前 |
| 2026-09-22 | [2026-09-22-ecs-deploy-chain-pitfalls.md](2026-09-22-ecs-deploy-chain-pitfalls.md) | ECS 重部署轮（rsync 同步/解压归位）；写含前导斜杠的 grep 模式；分发 >4KB 脚本 |
| 2026-09-23 | [2026-09-23-domestic-tls-interference-diagnosis.md](2026-09-23-domestic-tls-interference-diagnosis.md) | 境内「ping 通/TCP 通/TLS 挂死」类可达性诊断；Win10 curl TLS 失败要下服务端结论前；中继/长连接部署的取证位设计 |
| 2026-09-23 | [WS 中继保活死判与库语义陷阱](2026-09-23-ws-relay-keepalive-death-judgment.md) | 写饱和自推链路的保活/死判；用 coder/websocket v1.8.15 测吞吐；判据依赖容器日志；多宿主出口判身份 |
| 2026-09-24 | [2026-09-24-cgnat-domain-direct-path-research.md](2026-09-24-cgnat-domain-direct-path-research.md) | 评估 CGNAT/域名绑定/DDNS/IPv6/公网 IP/PCP/反向拨号等直连可行性（决策门② 收口、直连路径选型、E 系列实验设计）前 |
| 2026-09-24 | [2026-09-24-relay-integration-false-greens.md](2026-09-24-relay-integration-false-greens.md) | 给带真库/真网络语义的集成层写测试与验收时；部署验收判「通过」前；评审「测试全绿所以没问题」时；rustls/tungstenite 集成前 |
| 2026-09-24 | [2026-09-24-campaign-srs-milestone-mismatch-ui-gap.md](2026-09-24-campaign-srs-milestone-mismatch-ui-gap.md) | M2 中继面收口后下一程序立项排期时；按「M0–M5」编号对表 campaign 与 SRS §8 做进度推断前 |
| 2026-09-25 | [u-m2-03-rendezvous-lessons.md](2026-09-25-u-m2-03-rendezvous-lessons.md) | 分支推后跑 workflow_dispatch CI 的时机；改 compose.yaml 端口须核对目标机 override 锁步；核销锚不得引用未实跑用例（stub 规避型计数缺陷）；added>0 残余口径 |
| 2026-09-25 | [2026-09-25-u-m2-04-udp-env-traps-and-anchor-drift.md](2026-09-25-u-m2-04-udp-env-traps-and-anchor-drift.md) | 写 UDP 打洞/STUN 探针/等异源回包代码时；容器内自测双口 STUN 时；编排 plan 任务产物落盘路径时（gate 锚对齐）；引 RFC 5780 属性定义前 |
| 2026-09-25 | [2026-09-25-u-m2-05-quic-punch-lessons.md](2026-09-25-u-m2-05-quic-punch-lessons.md) | 用 quinn 0.11 做 accept_bi/open_bi 流交换时；设计 UDP 竞速/请求-应答协议（确认方退出时序）时；cargo 报 SSL connect error 而 curl 正常时（火绒杀 shim） |
2026-09-25 | 2026-09-25-u-m2-06-ci-evidence-and-plan-sql-template.md | 本地无集成环境的单元跑 CI 取证前（SQL 模板/假绿锚/lint 门禁/skip 证据链四陷阱——真库 smoke 早跑纪律）
2026-09-25 | 2026-09-25-u-m2-07-acceptance-unit-env-gaps.md | 验收型单元开工前（部署态拓扑+工具面能力矩阵实证/判分器反漏判/子代理平台故障接管纪律）
| 2026-09-25 | [2026-09-25-ui-slice-frontend-stack-pitfalls.md](2026-09-25-ui-slice-frontend-stack-pitfalls.md) | 写 client/ 前端脚手架或钉 TS/ESLint/Vite 版本时；Tailwind v4 给自定义类配状态变体时；ZCode/campaign 编排会话中途重启暂停与恢复时；批量脚本结构编辑 client/ 源文件前（CRLF/缩进不整齐/insert 索引三雷）；CSS 注释引用 token 字面量时（`*/` 提前闭合致规则静默失效）；负断言扫禁串残留时（注释自伤） |
| 2026-09-25 | [2026-09-25-integration-evidence-traps.md](2026-09-25-integration-evidence-traps.md) | 浏览器/WebView 连 Go websocket 服务时；内存态 mock 重启后的客户端身份处理；给 WebView 交互录证（OS 合成输入失效）；编排者后台服务与执行者验证的进程生命周期交叉时 |
| 2026-09-25 | [2026-09-25-ui-fidelity-gap-methodology.md](2026-09-25-ui-fidelity-gap-methodology.md) | 按视觉稿做保真还原实现前；设计 token 交接审计时；Tailwind preflight 接手写 CSS 设计稿（控件行高渗漏）；评审「像但不舒服」的 UI 时；窄视口响应式验收与表格卡片溢出兜底（溢出三层链、@media 全局块对拍） |
| 2026-09-26 | [2026-09-26-u-m2-08-coding-forge-plan-text-defects.md](2026-09-26-u-m2-08-coding-forge-plan-text-defects.md) | 写含拓扑等同括注（「A 即 B」）或计数判据的 plan 前；逐字锁 API 形态前；验收 judge 断言 relay 上报字节数前；同步 trait 桥接 async 加超时预算时（block_in_place 语义）；判据写「diff main 应为空」前 |
| 2026-09-26 | [2026-09-26-u-c-01-verify-surface-and-fingerprint-traps.md](2026-09-26-u-c-01-verify-surface-and-fingerprint-traps.md) | 写/评审共享库 CI 集成测试（包级并行/守护协程泄漏/time.Now() 基座）时；「TLS 挂死」归因（openssl vs rustls 指纹差分）时；壳/核可测性切分的覆盖分工设计（胶水层无人区）时；git push 报 TLS 错后决定重试前 |
| 2026-09-26 | [2026-09-26-u-c-03-shell-wiring-traps.md](2026-09-26-u-c-03-shell-wiring-traps.md) | 给独立 workspace 的壳接根 workspace crates path 依赖时（workspace=true 继承两前提）；`Box<dyn Trait>` 传 `Unpin` 泛型约束面碰 E0277 时（trait 设计「具体类型出口」）；双形态（真服务端+client-mock）项目写 WS 鉴权帧构造前（对照 server 源码硬纪律） |
| 2026-09-26 | [2026-09-26-u-c-04-strict-direct-lessons.md](2026-09-26-u-c-04-strict-direct-lessons.md) | 写/裁「禁中继兜底」类禁令（FR-8.8 家族）的语义边界（控制面 vs 数据面）前；设计严格/降级模式并存的信道复用时；评估「真网才证得了」测试面并设计回环全环资产（mock REST+prebound punch+memory relay+移植对端）时 |
| 2026-09-26 | [2026-09-26-u-r-01-recv-dual-lessons.md](2026-09-26-u-r-01-recv-dual-lessons.md) | 为成对引擎（send/recv、client/server）设计验收测试面时（双实现+同源向量+互喂=最强对账形态）；设计文件+DB 双介质写穿透/落盘序协议前；评审「synchronous=FULL 只是调优项」「失步不可能」类断言前；.part+位图崩溃恢复语义推理时 |
| 2026-09-27 | [2026-09-27-u-r-02-recv-answer-lessons.md](2026-09-27-u-r-02-recv-answer-lessons.md) | 按「offer/弹窗/accept」类事件顺序设计产品触发链前（顺序须以 server 源码重推）；写涉及「WS 事件集+server push 时序」的设计前；设计/评审模块级 OnceLock/全局单例路由类引擎的可测性时（双实例并发互证）；strict_direct_loop/answer_interop 型双回环测试拆并、共享 mock 提取时 |
| 2026-09-27 | [2026-09-27-u-r-03-tauri-plugin-facts.md](2026-09-27-u-r-03-tauri-plugin-facts.md) | 给 Tauri 2 壳接官方插件（crate/npm/capabilities 三面接线）或评审「build 绿=接线成」类结论时；Tauri 插件批次只做了编译级验证、要登记运行时实测项时；为客户端设计「组合既有端点」类写操作方案前（先清点 server 既有语义） |
| 2026-09-28 | [2026-09-28-e2e-blocked-env-attribution.md](2026-09-28-e2e-blocked-env-attribution.md) | TLS 类阻断归因（指纹/IP/SNI/服务器四分）前——最小探针组五发定音；借道代理验证国内目标前（GeoIP,CN 直连陷阱）；把远程设备网络位置写进 plan 前（macmini 同 LAN 反例）；远程机器缺工具链要停手时（用户级 rustup 先例+rsproxy 双镜像） |
| 2026-09-28 | [2026-09-28-proof-batch-lessons.md](2026-09-28-proof-batch-lessons.md) | 给 TCP 可靠流中继/传输定确认超时参数前（语义=交付时延上界非丢包窗+控制帧 FIFO 堵塞面）；给 Tauri 项目配首个 Linux CI 前（GUI 系统库前置）；rustls 多 provider feature 并存加 TLS 消费点前（显式 provider 纪律）；并行派发写工作树的 agent 前（串行纪律）；写测试探针/CI 判绿逻辑前（零命中假绿陷阱+绿名单解析法） |
| 2026-09-28 | [2026-09-28-ui-real-core-batch-lessons.md](2026-09-28-ui-real-core-batch-lessons.md) | 写本地 SKIP 的集成测试期望前（按谓词逐当事方推演非叙事直觉）；CI 红修复预推前（闸链逐层本地全跑——修一层露一层）；plan 含逐字代码块时（助手名/签名实读源文件核实，「以编译为准」兜底句掩盖无出口的编译死路）；编排收口命令串时（gate PASS 是 merge 前置禁并行）；写 Tauri 托盘/句柄常驻线程前（Drop 语义追到平台层）；面对多屏假数据债时（nav 级定性总表+Record 穷尽性机械闸） |
| 2026-09-28 | bundle-first-real-acceptance-lessons.md | 打包交付后首次真人验收连环爆复盘：五轮热修共性根因四条（真人验收门缺失/点修不扫面/短命测试身份/注释当防线）与流程补丁清单——打包类交付前必读 |
| 2026-10-01 | [2026-10-01-symptom-path-anchoring.md](2026-10-01-symptom-path-anchoring.md) | 写/审「用户看到 X 没有 Y」类症状修复 plan 的选材时（症状文案逐字=路径指纹先定链；双形态代码沿 isTauri 生产分支追；契约消费点须含展示函数）；执行中复量纠偏下新归因前；判「任务级 format:check 收窄」是否合法前 |
| 2026-10-01 | [2026-10-01-macos-local-network-orphan-gating.md](2026-10-01-macos-local-network-orphan-gating.md) | macOS 15 上经 ssh/脚本无人值守跑需访问 LAN 的进程前（孤儿化=本地网络隐私 EHOSTUNREACH，公网/入向/loopback 不免）；排查「公网通、LAN 独挂、进程级 sendto EHOSTUNREACH」怪障时；代理 TUN/假 IP 审计三件套；MSYS fifo 语义差异；e2e SESSION_ID/RECEIVE_KEY 实际格式 |
| 2026-10-04 | [2026-10-04-close-race-family-and-misleading-failure.md](2026-10-04-close-race-family-and-misleading-failure.md) | 修任何连接/会话收尾类 bug 时（先枚举全腿型——relay/strict-QUIC 收尾语义不同源）；用户报「某端失败但数据其实到了」类幻影失败时（server 权威账三端对账先行）；设计失败 UI 错误呈现时（错误码=诊断第一证据）；用 e2e 复现 GUI 问题前（模式参数与用户 settings 实况对齐）；用 quinn 做 graceful 收尾时（Connection drop=CONNECTION_CLOSE 丢未读 stream 数据，须持连宽限） |
| 2026-10-09 | [2026-10-09-an02-tauri-android-facts.md](2026-10-09-an02-tauri-android-facts.md) | 碰 Tauri 2 Android 构建/出包前（universal APK、CLI 自选 NDK 绕钉版、cfg(desktop) 门控）；设计移动端文件读写功能前（content:// vs fs 路径断裂、app_data_dir=数据根、adb push 须 MediaStore 广播）；搭 Android UI 自动化前（uiautomator+CDP+物理 tap 三通道分工、__TAURI_INTERNALS__）；Git Bash 调 adb/python 带设备路径时（MSYS_NO_PATHCONV）；排查移动端长连拍振时（KI-047） |
| 2026-10-16 | [2026-10-16-server-delivery-package-lessons.md](2026-10-16-server-delivery-package-lessons.md) | 升版交付打包（v0.4.0+）前；无 Docker Hub 环境验证 docker 交付件时（dev-pc 三层事实+OCI save/load 格式校验锚）；写含 DATABASE_URL/DSN 的模板或文档时（base64 密码坑）；客户内网/无域名部署排 iroh-relay 证书错时（Caddy 内签布局实证）；离线交付整栈冒烟设计时 |
