# TODO — 跨里程碑排期项（coding-forge 评估 loop「TODO」档落盘；plan-forge 工序 1 选材消费）

| 日期 | 条目 | 触发条件 | 状态 |
|---|---|---|---|
| 2026-09-22 | resume-state `file_id` M1 纯转发不查表（来源 U-M1-04 plan §4 + §12 M9）：M2 收紧为查 files 表校验归属 + 契约负例 | M2 断点续传/resume 语义单元 plan 设计时 | open |
| 2026-09-22 | connecting 态会话无超时桶（Sweep 仅 pending/transferring/paused 三桶，滞留 connecting 会话候选缓存不 Drop，≤48 条/会话；来源 U-M1-04 plan §13 Minor-①）【2026-09-26 关闭】U-C-01 T2 落地 Sweep 第四桶 connecting→failed（ConnectingSweepTimeout=60s）+sweeper 候选缓存 Drop 覆盖第四桶——滞留与候选不 Drop 两危害均消除；证据=U-C-01（CI 36233281738 integration 真 PG/Redis 绿） | — | closed |
| 2026-09-22 | Idempotency-Key 机制三端点统补（契约 :81 强制 /pair、/sessions/{id}/candidates、/diag/checks；前序 pair/candidates 均未实现，单独补 diag 是伪一致性——U-M1-05 plan §11 A5）【2026-09-26 关闭】U-C-01 T3 三端点执法上线（SET NX EX 86400 原子门+快照重放/同 key 异体或在途 409 IDEMPOTENCY_CONFLICT），契约 §2.4 实施状态同步翻正（v1.2）；证据=U-C-01（CI 36233281738 integration 真 PG/Redis 绿） | — | closed |
| 2026-09-23 | 用户提供 RAM AccessKey（已录 .env，gitignored；来源 U-M1-06 部署协作 + 终审评估 #8）禁用/轮换确认——部署已完成且 Key 曾出现于会话记录，建议用户在阿里云控制台禁用并换新【2026-09-23 关闭】用户裁定：工程环境，不轮换 | — | closed |
| 2026-09-25 | ECS 安全组 3478/3479/udp 放行（用户侧操作）——连续四单元依赖其降级口径（U-M2-04/05/06/07），U-M2-07 收口报告已升格为里程碑级残余：真 NAT punch 补证+公网 STUN classify 补证被阻塞【2026-09-26 关闭】用户授权后经 RAM key 自助放行（aliyun CLI 3.5.1，sg-2zeiu0s4geyhvin7kq95 两条 AuthorizeSecurityGroup 成功留痕）；stunprobe 公网实证：双口映射观测通（3478/3479 均得反射地址），classify=NAT2/stable/non_port_dependent/parity_preserved——公网 STUN classify 补证落地；真 NAT punch 补证移交 aerofold-recv U-R-04 e2e 单元 | — | closed |
| 2026-09-25 | diag checks 契约补 peer_device_id 必填（POST /diag/checks 实测 400 VALIDATION_FAILED 无该字段即拒——contract-v1.md §3.9 请求体未载，来源 U-M2-07 T2 hairpin-r3 实测）【2026-09-26 关闭】U-M2-08 已落契（REVISION changelog 2026-09-26 行 + §3.9 请求体注），本次 U-C-01 T5 盘点补关闭标注；证据=contract-v1.md v1.2 现行 §3.9 文本 | — | closed |
| 2026-09-25 | TestWSInboundDeviceOnlineTouchG1 flaky（CI main run 36162180282 红：ok/device.online delta=0 want 1——ws presence notify delivered to 0 subscribers 时序；同码分支 run 36155808659 与 main 重跑 36162482535 均绿；server/ 零改动佐证） | 下次 CI 集成测试再红时（修法候选：delta 断言改最终一致轮询或测试隔离） | open |
| 2026-09-26 | TestStartSTUNDegradedBinding flaky（U-C-01 分支 run 36236500021 test job 红：恰 2.00s——降级绑定等待窗时序敏感；同树前两 run 36234986245/36235357939 均绿、红的触发 commit 0dd1f1f 仅触 client 文件零相关；本地 go test -race cmd/server 两轮绿） | 下次再红时（修法候选：等待窗放宽到纯调度延迟量级或改轮询断言，同 2026-09-25 G1 判例） | open |
| 2026-09-26 | client format:check 全仓红=两既有文件（client/src/lib/api/ws.ts、client/src/components/ui/AwaitingConsentDialog.tsx，U-C-01 T9 实测登记，非本单元产）【2026-09-26 关闭】U-C-03 T5 prettier --write+.prettierignore（108 文件 --check 绿） | — | closed |
| 2026-09-26 | 公网 /api/* Caddy 路由部署收口（Caddyfile 部署态无 /api/* 公网路由=U-M2-07/08 既定顺延；公网控制面判据以 ssh 隧道替代——U-M2-08 D-25 口径）与 SG 3478/3479/udp 催办同批【2026-09-26 关闭】Caddy 部分落地：/api/* → server:8080（REST+WS），commit cf15998 + CI 36223133022 绿（冒烟断言翻正），ECS caddy 热部署后公网四验全过（/api/v1/health=200+capabilities、catch-all=404、/healthz 中继=200、/api/v1/ws 升级=101）；部署坑位=tar 覆盖换 inode 致 bind-mount 失效须 force-recreate。SG 放行仍 open，见 2026-09-25 行 | — | closed |
| 2026-09-26 | 客户端 relay-usage 上报重试策略未定（通知语义客户端不重试=R8 延期决策；真客户端接入批需定重试/退避）【2026-09-26 关闭】U-C-03 C-5 定案轻退避：run_send 终态后壳内 POST /api/v1/sessions/{id}/relay-usage（reporter=host），非 2xx/网络错退避 1s/4s/16s 共 ≤3 次重试；bytes=Ok→report.bytes_confirmed/Err→壳层累计表当前值，bytes==0 跳过，取消不上报，仍败 emit send-event usage-report-failed 不上抛；证据指针=.campaign/evidence/client/c03-sender-realwiring.md | — | closed |
| 2026-09-26 | 工具资产登记：tools/relaypair（C-D 拨号件：--rest-session 上报 id 修正面）+tools/quicprobe relay-candidates/--freeze-window-guest-write 两扩展（U-M2-08 T3/T6）——m7-judge 兼容 relaypair 末行 JSON 需 NOTE：close_code 失败行可为 "NONE"（D-21） | 下轮验收复用时顺手 | open |
| 2026-09-26 | QUIC 多流并行挂起（R-7） | 实测吞吐不达 NFR 或 recv 程序收编时 | open |
| 2026-09-26 | frame_io 共用提取挂起【2026-09-26 关闭】U-R-01 T0 收编为新 crate crates/aerofold-frameio（FrameError 型重构+send 32+9 原样绿） | — | closed |
| 2026-09-26 | blake3/crc/fs2 实测回填版本号若与钉版漂移需复核 | 下一次根表变更 | open |
| 2026-09-26 | cache_root 生命周期治理挂起（C-13：容量上限/LRU/过期清扫——abandoned 与 SourceLost/CacheLowSpace/StateCorrupt 例外路径镜像残留无引擎内清理路径；归属=壳层）【2026-09-26 U-C-03 报备：接线批已到未做实现，触发改写顺延】 | U-C-03 已接线，实现面归接收端程序/壳层后续批 | open |
| 2026-09-26 | 全仓 rustfmt style_edition 漂移（T3 实证：aerofold-wire lib.rs 131 行/aerofold-report 169 行 rustfmt --check diff，toolchain 1.98.1 规则变迁所致既往面，GC5 fmt 闸已收窄为新代码面） | toolchain 对齐批/下一次 rust crate 大改——届时整仓重排单批落地 | open |
| 2026-09-26 | controller_consumed_prefix_reported flake 观察行（U-C-02 收尾全 workspace 首跑红：transport-quic controller.rs Promoted 断言失败于并发负载；隔离 3/3 绿+全量复跑绿+Cargo.lock vs main 纯增量零既有包变动佐证与本单元无关；GC8 分诊=flake 第 1 次，两次独立复现才升级处置）；【2026-09-27 第三次目击】U-R-03 T4 全量跑一次红/隔离复跑绿——按该行原约定升格为待修，触发=下次触碰 transport-quic 或 CI 引入前必须修（锁单测串行或修时序） | 下次全 workspace 跑再红时（第二次复现即按 flake 升级：锁单测串行或修时序依赖） | open-escalated |
| 2026-09-26 | 严格模式 FPX 信道信任模型注记：FPX 经 relay 控制信道交换（U-C-04 裁定 D-C2a）与架构页 p2p-direct-path.md 信任模型节一致性已核——信道=Noise-E2E 中继信道，strict 复用控制面不违「禁中继兜底」数据面语义 | p2p-direct-path.md 修订或安全复审时批补注 strict 分支 | open |
| 2026-09-26 | punch.rs while_let_loop workspace clippy 存量债 1 条（75b9bb1 前已存在，transport-quic 非触碰面——U-C-04 实证） | 下次 crates 批 | open |
| 2026-09-26 | rusqlite bundled 编译 16.05s 基线（libsqlite3-sys cc） | CI 时长劣化或 toolchain 变更时复核 | open |
| 2026-09-26 | WAL+synchronous=FULL 的 8MiB 分片级 commit 吞吐实测未做 | 待入口封锁解除后跑 `e2e selfloop --mode relay --size-mib 64` 取 mbps（现状：源 IP 被阿里云入口防护拉黑冷却中；memory pair 回环基准 29.2Mbps 非本行口径） | open |
| 2026-09-28 | 客户端 PQ-TLS 判定实验（rustls+aws-lc-rs/X25519MLKEM768 能否过阿里云入口形态过滤——KI-018b 终局归因的对策验证）+ 工单结果回收（用户已提交） | 源 IP 冷却后（或工单解除后）先跑 `openssl -groups X25519` 对照坐实 PQ 假说，再决定客户端 TLS 栈动作 | open |
| 2026-09-27 | Layer B 探针发起侧未实现（接收侧 probe_responder 已落 punch 帧回显+计数；发起侧逐候选探测 reachable/rtt_ms/punch_time_ms 与 FR-9.5「40B×N」量级对齐——来源 U-R-02 T2/C-3 doc 钉） | 链路体检批（Layer A/C 同批） | open |
| 2026-09-27 | Layer A 本机画像/Layer C 双向带宽实测/体检报告 UI/档位/冷却期实现挂起（FR-9.1-9.14 全量面——来源 U-R-02 本面未触及） | U-R-03 UI 批或独立体检批裁定 | open |
| 2026-09-27 | transport-quic 真 UDP punch 测试 workspace 并行负载 flake（第二次目击即升格：U-R-02 T4 coder 报告一次 + U-R-02 收尾闸一次，均为 transport-quic lib punch 系测试在 workspace 并行时偶发红；隔离 3/3 绿+全量复跑绿；与 2026-09-26 controller_consumed_prefix_reported 行同型但不同测试） | 第三次目击即修（锁单测串行或修真 UDP 时序依赖）；CI 若引入 Rust job 则 -p 1 预防同款 | open |
| 2026-09-27 | strict_direct_loop/answer_interop 双回环的 mock REST 应答器形态重复（两测试各持一份 `mod mock_http` 手卷 HTTP/1.1 应答器——来源 U-R-02 T4 测试面实证） | 下次测试基建批提取共用 | open |
| 2026-09-27 | 通知点击聚焦无桌面 API 面（@tauri-apps/plugin-notification 2.5.0 桌面无 onNotificationClicked——T3 实文核对；点击聚焦诉求挂起） | 插件版本升级提供桌面 click 事件或改 Rust 侧通知实现 | open |
| 2026-09-27 | 托盘/关窗隐藏/通知发送的运行时行为实测未做（T0-T4 全编译级验证，运行时清单=托盘菜单三键/关窗隐藏/通知弹出/密钥倒计时环滚动） | U-R-04 真链档人工联调顺带或用户日常使用首报 | open |
