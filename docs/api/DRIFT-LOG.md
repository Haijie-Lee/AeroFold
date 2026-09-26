# AeroFold 契约漂移台账（DRIFT-LOG）

> 对象：`docs/api/contract-v1.md`（契约权威副本，出仓裁定见 `docs/adr/ADR-0002-contract-export.md`）。
> 用途：UI 线（aerofold-ui 程序，worktree `F:\workspaces\AeroFold-ui`）对契约**只读**——实现中发现契约缺失、含糊或与现实冲突时，**不直接改契约**，在此登记一行，由 M2 主线裁定后统一修订契约（走 campaign REVISION 模式，§0 变更流程）。
> 纪律：一行一漂移；处置状态 ∈ `open`（待主线裁定）/ `resolved`（已随契约 vX.Y 修订落地，注明修订锚点）/ `rejected`（裁定不采纳，注明理由指针）。

| 日期 | 发现线 | 契约锚点 | 漂移描述 | 处置状态 |
|---|---|---|---|---|
| 2026-09-24 | 主线（出仓时） | §3.6 / §4.2 | U-M2-03（会合面）在途：candidates 端点语义、WS 信令段（`connect.candidates` 入站半程、`connect.session_offer`）将扩展，出仓快照已带【在途扩展】标注 | resolved（2026-09-26 随契约 v1.1 修订落地，锚=§3.6/§4.2 头注定版指针 + §4.2 标题 31 事件修正） |
| 2026-09-25 | UI（U-UI-02 对账门） | contract-v1.md §4.2 | 叙述称「全量 30 事件」但事件表实列 31 行（多出 key.rotated 或叙述漏计）；以表格为准，mock 按 31 行对账 | resolved（2026-09-26 随契约 v1.1 修订落地，锚=§3.6/§4.2 头注定版指针 + §4.2 标题 31 事件修正） |
