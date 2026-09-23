# learnings 索引（AeroFold）

> 一行一文件；新 learning 落档即追加（docs/README.md §9）。建立：2026-09-21 by caliber:init-docs

| 日期 | 文件 | 何时需要 |
|---|---|---|
| 2026-09-21 | [2026-09-21-ui-handoff-ingestion-postmortem.md](2026-09-21-ui-handoff-ingestion-postmortem.md) | 收编外部交付物到 docs 体系时；再走 caliber L 级流水线前；写含 `grep` 断言的 plan 时 |
| 2026-09-22 | [2026-09-22-plan-dictated-text-propagation.md](2026-09-22-plan-dictated-text-propagation.md) | 写/审任何「逐字替换」型 plan 时（尤其含 `grep -c` 断言期望值、或让执行者粘贴整段文本）；派遣独立审查者前 |
| 2026-09-22 | [2026-09-22-ecs-deploy-chain-pitfalls.md](2026-09-22-ecs-deploy-chain-pitfalls.md) | ECS 重部署轮（rsync 同步/解压归位）；写含前导斜杠的 grep 模式；分发 >4KB 脚本 |
| 2026-09-23 | [2026-09-23-domestic-tls-interference-diagnosis.md](2026-09-23-domestic-tls-interference-diagnosis.md) | 境内「ping 通/TCP 通/TLS 挂死」类可达性诊断；Win10 curl TLS 失败要下服务端结论前；中继/长连接部署的取证位设计 |
| 2026-09-23 | [WS 中继保活死判与库语义陷阱](2026-09-23-ws-relay-keepalive-death-judgment.md) | 写饱和自推链路的保活/死判；用 coder/websocket v1.8.15 测吞吐；判据依赖容器日志；多宿主出口判身份 |
