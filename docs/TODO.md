# TODO — 跨里程碑排期项（coding-forge 评估 loop「TODO」档落盘；plan-forge 工序 1 选材消费）

| 日期 | 条目 | 触发条件 | 状态 |
|---|---|---|---|
| 2026-09-22 | resume-state `file_id` M1 纯转发不查表（来源 U-M1-04 plan §4 + §12 M9）：M2 收紧为查 files 表校验归属 + 契约负例 | M2 断点续传/resume 语义单元 plan 设计时 | open |
| 2026-09-22 | connecting 态会话无超时桶（Sweep 仅 pending/transferring/paused 三桶，滞留 connecting 会话候选缓存不 Drop，≤48 条/会话；来源 U-M1-04 plan §13 Minor-①） | M2 会话超时表层设计（SRS 裁决归属）时 | open |
| 2026-09-22 | Idempotency-Key 机制三端点统补（契约 :81 强制 /pair、/sessions/{id}/candidates、/diag/checks；前序 pair/candidates 均未实现，单独补 diag 是伪一致性——U-M1-05 plan §11 A5） | M2 客户端联调或契约 REVISION 轮 | open |
| 2026-09-23 | 用户提供 RAM AccessKey（已录 .env，gitignored；来源 U-M1-06 部署协作 + 终审评估 #8）禁用/轮换确认——部署已完成且 Key 曾出现于会话记录，建议用户在阿里云控制台禁用并换新【2026-09-23 关闭】用户裁定：工程环境，不轮换 | — | closed |
| 2026-09-25 | ECS 安全组 3478/3479/udp 放行（用户侧操作）——连续四单元依赖其降级口径（U-M2-04/05/06/07），U-M2-07 收口报告已升格为里程碑级残余：真 NAT punch 补证+公网 STUN classify 补证被阻塞【2026-09-26 关闭】用户授权后经 RAM key 自助放行（aliyun CLI 3.5.1，sg-2zeiu0s4geyhvin7kq95 两条 AuthorizeSecurityGroup 成功留痕）；stunprobe 公网实证：双口映射观测通（3478/3479 均得反射地址），classify=NAT2/stable/non_port_dependent/parity_preserved——公网 STUN classify 补证落地；真 NAT punch 补证移交 aerofold-recv U-R-04 e2e 单元 | — | closed |
| 2026-09-25 | diag checks 契约补 peer_device_id 必填（POST /diag/checks 实测 400 VALIDATION_FAILED 无该字段即拒——contract-v1.md §3.9 请求体未载，来源 U-M2-07 T2 hairpin-r3 实测） | 契约 REVISION 轮或 U-M2-08 联调前 | open |
| 2026-09-25 | TestWSInboundDeviceOnlineTouchG1 flaky（CI main run 36162180282 红：ok/device.online delta=0 want 1——ws presence notify delivered to 0 subscribers 时序；同码分支 run 36155808659 与 main 重跑 36162482535 均绿；server/ 零改动佐证） | 下次 CI 集成测试再红时（修法候选：delta 断言改最终一致轮询或测试隔离） | open |
| 2026-09-26 | 公网 /api/* Caddy 路由部署收口（Caddyfile 部署态无 /api/* 公网路由=U-M2-07/08 既定顺延；公网控制面判据以 ssh 隧道替代——U-M2-08 D-25 口径）与 SG 3478/3479/udp 催办同批【2026-09-26 关闭】Caddy 部分落地：/api/* → server:8080（REST+WS），commit cf15998 + CI 36223133022 绿（冒烟断言翻正），ECS caddy 热部署后公网四验全过（/api/v1/health=200+capabilities、catch-all=404、/healthz 中继=200、/api/v1/ws 升级=101）；部署坑位=tar 覆盖换 inode 致 bind-mount 失效须 force-recreate。SG 放行仍 open，见 2026-09-25 行 | — | closed |
| 2026-09-26 | 客户端 relay-usage 上报重试策略未定（通知语义客户端不重试=R8 延期决策；真客户端接入批需定重试/退避） | 生产客户端接入批 | open |
| 2026-09-26 | 工具资产登记：tools/relaypair（C-D 拨号件：--rest-session 上报 id 修正面）+tools/quicprobe relay-candidates/--freeze-window-guest-write 两扩展（U-M2-08 T3/T6）——m7-judge 兼容 relaypair 末行 JSON 需 NOTE：close_code 失败行可为 "NONE"（D-21） | 下轮验收复用时顺手 | open |
