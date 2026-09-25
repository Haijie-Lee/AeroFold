# 2026-09-25 U-M2-06 CI 取证与 plan SQL 模板四陷阱（skip≠证据第四战）

场景：纯 Go 单元（U-M2-06 限速计量配额+成本熔断），本地 docker 不可用→集成测试全程 skip→CI 真库首跑（run 36131328971）一次炸出三类问题。四条教训均有实证，适用任何「本地无集成环境」的单元。

## 陷阱 1 — plan 矩阵 SQL 模板 bug 逃过三轮纸面审查（42702/42703）

契约矩阵的月账 upsert 模板 `DO UPDATE SET bytes_used = bytes_used + EXCLUDED.bytes` 双错：`EXCLUDED.bytes` 引用不存在的列（表列名是 `bytes_used`，42703）；裸 `bytes_used = bytes_used` 在 DO UPDATE 语境歧义（42702）。矩阵是「逐字拷贝源」——模板错=执行者逐字拷进生产。三轮双声部审查+fresh 闸口（64 项发现）全部漏网，根因=纸面审查对 SQL 无真库实证能力。
**正确姿势**：①SQL 模板用表别名限定消歧义：`INSERT INTO t AS dru ... DO UPDATE SET col = dru.col + EXCLUDED.col`；②迁移类交付在 T0 完成后立即 CI workflow_dispatch 一次（真库 smoke 早跑），把 SQL 毒文件的爆炸点从 T5 提前到 T0——否则返工链=T1-T5 全部等待；③矩阵中未经真库验证的 SQL 标注「T0 后立即 CI smoke」。

## 陷阱 2 — 验证锚引用既有文本=恒真假绿

T0 验证用 `grep -c "rate_hint" wire-contract-relay.md ≥2`——该文件基线已有 5 处 rate_hint，修订前就 ≥2（恒真）；`grep -c "note" session_offer.json` 基线 1 处同理。写漏修订照样全绿。
**正确姿势**：验证锚 token 必须是**本次修订新引入**的串（如 "U-M2-08"），且 plan 标注基线值（实证基线 0）证明锚有判别力。本次已在 R2-A4 修法+落修双确认。

## 陷阱 3 — golangci-lint 门禁本地盲区（unused 包级 var）

`go vet`/`go build` 不查未使用的包级 var，CI test job 的 golangci-lint 查（`var relayAcceptProbeSeconds is unused`）。「无消费点的占位配置位」（D20 占位）这种合法设计会被门禁拦。
**正确姿势**：占位 var 加 `//nolint:unused // <设计理由>`；plan 验证矩阵若仓库有 golangci-lint 门禁，本地补 `golangci-lint run`（无则 CI 取证登记）。

## 陷阱 4 — skip 集成面的证据唯一通道=CI，且要在 T5 之前

本地 `docker: command not found` 实证（T1/T2/T4 三次探查一致）→16 个集成具名测试全程 skip。plan §3 钉「skip≠证据，CI 取证」救了证据链诚实性，但 CI 取证排在 T5 后意味着 SQL/依赖类错误返工横跨全部下游任务。
**正确姿势**：本地无集成环境的单元，第一次 push 分支后就跑一次 workflow_dispatch（哪怕 T1 刚完）——早炸早修；证据文件的 CI 行留 `<<CI-RUN-ID>>` 占位+回填纪律（本单元回填 10 处）。

## 关联纪律

- 台账：.caliber/exec/2026-09-25-u-m2-06-limits-metering/progress.md（阶段 4 收口块）；plan §8 执行期勘误三条同源登记。
- 前序：2026-09-22-ecs-deploy-chain-pitfalls.md 陷阱 3（Bash 长脚本截断）同会话再次规避（>4KB 脚本一律 Write 落盘）。
