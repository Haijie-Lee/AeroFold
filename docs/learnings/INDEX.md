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
