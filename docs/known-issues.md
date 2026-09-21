# Known Issues — 执行期登记（exec-forge §收尾产出；caliber 阶段 6 触发核查 / plan-forge 工序 1 选材消费）

> 条目来源：执行期审查（终审 / 审查门 / 评估 loop）裁定为「真实但不值得当轮排期」的发现。写入权限：编排者与审查席；其他角色只读。
> **重访触发必填**——禁写「以后再说」类空触发；无触发条件的条目不得入本表。
> 关闭 = 状态改 `closed` 并补关闭理由，**不删除原行**——处置留痕。

| ID | 日期 | 来源(plan/任务) | 发现 | 类别 | 重访触发 | 状态 |
|---|---|---|---|---|---|---|
| KI-001 | 2026-09-22 | 2026-09-21-ui-handoff-integration-plan / 终审 | `docs/AeroFold-需求规格与技术架构报告.html` 仍为 **v0.5**，而同目录 SRS 已升至 **v0.8**；`README.md` 导览行将「SRS **v0.8**」与「可视化报告 HTML」并排陈列，易被读作同版 | 其他 | 下次需要对外展示 SRS 时；或 M2 启动前整理 docs/ 基线时 | open |
| KI-002 | 2026-09-22 | 2026-09-21-ui-handoff-integration-plan / 终审 | `docs/build_report.py:5` 的 `BASE = r"C:\Users\Administrator\WorkBuddy\2026-09-20-19-14-14"` 硬编码**已不存在的路径** → 报告生成脚本当前不可运行，故 KI-001 无法直接靠重跑脚本消解 | 其他 | 处置 KI-001 时（需先修 BASE 才能重生成报告） | open |
