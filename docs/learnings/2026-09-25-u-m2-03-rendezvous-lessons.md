# U-M2-03 会合面：CI 盲区 / compose.override 锁步 / stub 盲区终审第二战

> 2026-09-25，U-M2-03 执行与终审期实证。上游：U-M2-02 集成假绿三连（2026-09-24-relay-integration-false-greens.md）的延伸与补充。

## 1. 分支级 CI 盲区：CI 只挂 main，分支假绿 + main 带病无人知

CI 触发=push(仅 main)+PR+workflow_dispatch。单元分支不触发 CI → 分支永远「绿」（从未跑过），main 合并后才首跑——U-M2-02 合入的 2 处 errcheck 让 main 自 09-24 14:08 起 CI 红，两日内无人知晓（无分支红可对比，合并时也未查 main run）。
实证：U-M2-03 workflow_dispatch 首跑（run 36051097989）即红：errcheck 8 处（2 处 main 存量）+ SA1021 2 处 + 漏网 1 处，三轮修绿（6cd5f46/7c9b277/729c62c）。
纪律：单元分支推 origin 后**立即 workflow_dispatch 跑一遍**再提 gate；合并前查 main 最近 run 颜色。

## 2. compose.override 锁步：git 外 !override 文件静默吞 compose.yaml 变更

ECS 本地保留件 compose.override.yaml（U-M2-02 硬化产物，不入 git）用 `!override` 标签整体替换 server.ports——后续往 git 内 compose.yaml 加新端口，up -d 后容器内监听但宿主不发布，且无任何报错。
实证：U-M2-03 T6 ② STUN 3478/3479 容器内在听、宿主 ss 无口；override 锁步补两行 udp 后才发布成功（原件备份 /opt/aerofold/backup-m2c/）。
纪律：改 compose.yaml 的 ports/env 结构性字段时，**必须同时核对目标机 override**，锁步修改并备份。

## 3. stub 规避型缺陷：单测全绿 ≠ 计数语义正确，终审第二战

WS 入站单测用 stub handler 不触真实记账闭包 → ok 计数双击（每成功帧 +2、坏内容 ok+bad 双标）在单测与 ECS 功能验收里全不可见——指标面验收判据（前 20 ok/恰 5 slow）却被未实跑的 integration 断言正确钉住。
实证：终审 P1-1（a3d6855 修复，变异验证：注回旧实现该断言必红）；P1-2 强制 integration 真跑后断言通过。
纪律：U-M2-02「集成用例必须真跑」的延伸——**核销锚不得引用未实跑用例**；涉及计数/指标语义的测试不许 stub 掉记账路径。

## 4. added>0 转发门槛：语义收紧的残余口径

candidates 重报转发门槛从 M1 kept>0 收紧为 added>0（Store 去重后确有新增才推送，plan 验收「去重恰一次推送」字面要求）。终审裁定可接受，但残余口径必须登记：首轮推送丢失（对端瞬断）后，Trickle 重报不再触发重推，恢复依赖既有 GET /sessions/{id}/candidates 拉取兜底。
实证：evidence §6 #7；终审专项 1 逐场景核过（晚到/重报/双通道竞态均符合 §3.2）。
