# Known Issues — 执行期登记（exec-forge §收尾产出；caliber 阶段 6 触发核查 / plan-forge 工序 1 选材消费）

> 条目来源：执行期审查（终审 / 审查门 / 评估 loop）裁定为「真实但不值得当轮排期」的发现。写入权限：编排者与审查席；其他角色只读。
> **重访触发必填**——禁写「以后再说」类空触发；无触发条件的条目不得入本表。
> 关闭 = 状态改 `closed` 并补关闭理由，**不删除原行**——处置留痕。

| ID | 日期 | 来源(plan/任务) | 发现 | 类别 | 重访触发 | 状态 |
|---|---|---|---|---|---|---|
| KI-001 | 2026-09-22 | 2026-09-21-ui-handoff-integration-plan / 终审 | `docs/AeroFold-需求规格与技术架构报告.html` 仍为 **v0.5**，而同目录 SRS 已升至 **v0.8**；`README.md` 导览行将「SRS **v0.8**」与「可视化报告 HTML」并排陈列，易被读作同版【2026-09-22 关闭】SRS 升 v0.9 后已重跑生成脚本，报告 HTML 与 SRS 同版（v0.9）。 | 其他 | 下次需要对外展示 SRS 时；或 M2 启动前整理 docs/ 基线时 | closed |
| KI-002 | 2026-09-22 | 2026-09-21-ui-handoff-integration-plan / 终审 | `docs/build_report.py:5` 的 `BASE = r"C:\Users\Administrator\WorkBuddy\2026-09-20-19-14-14"` 硬编码**已不存在的路径** → 报告生成脚本当前不可运行，故 KI-001 无法直接靠重跑脚本消解【2026-09-22 关闭】BASE 改为 os.path.dirname(os.path.abspath(__file__))，脚本可在仓库内运行。 | 其他 | 处置 KI-001 时（需先修 BASE 才能重生成报告） | closed |
| KI-003 | 2026-09-22 | 2026-09-22-srs-v09-registry-and-latency-plan / 阶段 5 独立审查 | `docs/designs/web-ui/index.html` 与 `hifi.html` 的 KPI 卡内引用 `NFR-3.4` 处仍写「判定延迟 ≤ 15 s」，而 SRS v0.9 已统一为 **≤ 45 s**。本轮**有意不回改**原件（sha256 是收编时点原物哈希，改则溯源清单失真），改为在该目录 `README.md` 追加**勘误指针**处置 | 其他 | 设计稿需要重新交付 / 再生成时；或 M2 启动前整理 docs 基线时 | open |
