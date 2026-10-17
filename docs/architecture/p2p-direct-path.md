# P2P 直连路径（QUIC 打洞 fast-path）——域真相单页

> 唯一真源 = docs/plans/2026-09-25-u-m2-05-quic-punch-plan.md §契约矩阵（本页为执行版浓缩，冲突以 plan 为准）。[MODIFIED 2026-09-26 U-M2-08 T5：常量表增 path_score 择优评分]

## 目标

中继先行（数据面立即可用，零回归由构造保证），后台对候选集并行 UDP 打洞；打通则在同一 socket 上建 QUIC 连接（ALPN=`aerofold/1`，E2E=自签证书+SPKI 指纹钉扎），经停顿点冻结晋升换路；未打通或劣化则无损回落中继。一句话：**直连能通就快，通不了就和中继现在一样**。

## 状态机六态

序列：`RelayActive → Racing → QuicVerifying → Frozen → QuicActive → FallingBack`

| 态 | 语义 |
|---|---|
| RelayActive | 中继承载应用数据面（初始态；FPX 在此态交换） |
| Racing | 后台 UDP 竞速（PUNCH/PUNCH_ACK，窗口 3s），中继继续服务不中断 |
| QuicVerifying | QUIC 握手+pin 验进行中（裹 HANDSHAKE_WINDOW=5s），超时转 FallingBack |
| Frozen | 冻结晋升：host 停写→发 FREEZE(last_seq)→guest drain-to-count+比对→ACK→双方原子换 active |
| QuicActive | QUIC 承载应用数据面（stream 0=数据流，stream 1=控制流）；中继句柄**保留不路由**（standby——R6 回退需活句柄，T3 勘误②） |
| FallingBack | QUIC 死/晋升弃→回中继（relay 已死走调用方 reattach 语义，controller 只发事件不持重试循环） |

## 常量表（契约矩阵逐字）

| 常量 | 值 | 口径 |
|---|---|---|
| PUNCH_WINDOW | 3s | SRS §4.1.3 阶段2 预算 |
| HANDSHAKE_WINDOW | 5s | |
| FPX_DEADLINE | 5s | 未齐→RelayOnly("fpx")，punch 不启动 |
| FREEZE_ACK_TIMEOUT | 2s | 弃晋升阈值（防半死对端挂死） |
| QUIC_KEEP_ALIVE | 12s | FR-8.17 双阈值模式落点；12s=stage1 借鉴值（SRS 探测周期为 15s，此处非其数值，gate-F1） |
| QUIC_IDLE_TIMEOUT | 30s | FR-8.17 判死阈值（SRS 30s 判死窗口逐字） |
| path_score | `score = throughput_mbps × (1 − if relay { relay_penalty } else { 0 }) × (200 / (200 + rtt_ms))` | relay_penalty=0.35（SRS :576 锚，常量单点=score.rs `RELAY_PENALTY`）；rtt 因子半衰 200ms（200ms→0.5，单调递减有界）。实码 `crates/aerofold-transport-quic/src/score.rs::path_score`；controller 决策点经决策日志留痕消费（`decision_log()`），实时采样面挂阶段3 [ADDED 2026-09-26 U-M2-08] |

## 线格式（端间 E2E 字节，不经服务端；全部大端 BE）

### PUNCH（29B）

魔数 `AFP1`(4B) 在最前，其后 tag(16B)、role(1B u8)、nonce(8B u64BE)。tag=SHA256(b"aerofold-punch-v1" || sid)[0..16]；role：0=host，1=guest。

### PUNCH_ACK（37B）

PUNCH 同序（魔数+tag+role+nonce）后接 echo(8B u64BE)——nonce 回显即双向确认（防半通挂死）；向**源地址**回 ACK（prflx 学习）。

### FPX（39B）

magic `"AFFP1"`(5B) + u16BE payload_len(=32) + fp(32B)。走既有 Noise-E2E 中继字节流头部，端间各发各收恰一帧；时序=**先写本端 39B（写入即缓冲不阻塞）、再读对端 39B**（禁先读后写——双端对称先读=互等死锁）。

### FREEZE（9B）

1B type（FREEZE=0x01 / FREEZE_ACK=0x02）+ u64BE count（count=stream 0 应用字节自计数）。走 QUIC 控制流 stream 1；host 恒为发起方、guest 只 ACK（无发起竞态）；guest 收 FREEZE 后若自计 bytes_in < count 先等 stream 0 读齐至 count 再比对（跨流无顺序保证，读齐总窗受 FREEZE_ACK_TIMEOUT 约束）。[MODIFIED 2026-09-26 U-M2-08] 对称冻结（KI-019）：guest drain 完成后同样冻结自写并连发 FREEZE_ACK(echo)+FREEZE(guest_seq)——双向语义复用、帧格式不变（零新帧型）；host 对称 drain-to-count（bytes_in 追平 guest_seq）后回 FREEZE_ACK(echo=guest_seq)，双方换路点字节序连续、中继缓冲零滞留。

## 信任模型

双端 ephemeral 自签证书（rcgen ECDSA P-256），对端 end-entity cert DER 的 SHA-256 指纹经 FPX（既有 Noise-E2E 中继信道）交换后作 pin 钉扎——信任锚=票对/sid 信道，与 Noise_XX 的隐式密钥认证严格等价（指纹经认证信道传递），QUIC 握手 pin 验证只比指纹、不验链不验名。

[ADDED 2026-10-17 局域网直传优化批 T7] strict/prefer 分支注记：strict 模式 FPX 经 relay 控制信道（U-C-04 裁定 D-C2a）复用不违「禁中继兜底」数据面语义（控制面≠数据面）；prefer 模式直连失败回退后走 relay 数据面（C8 降级叙事，`direct_unavailable_relay`）；B 单向建链路径（Partial）的信任基线=观察源三重校验（tag+role 全帧一致[Ruling-14]+跨 ≥2 轮稳定）+ host accept 面 remote_address 绑定观察源集 + FPX pin（客户端钉服务端）。实施锚：`punch.rs` 观察采集 / `strict_direct.rs` host accept 臂 / `conn.rs` 工厂注释。

## 范围与挂起（触发器）

| 项 | 触发器 |
|---|---|
| FPX 前缀消费偏移对面（应用数据面帧序衔接） | U-M2-08 数据面接入（R2 配对面） |
| 阶段3 择优评分（score=f(吞吐,RTT,relay_penalty)） | U-M2-07 三网矩阵 |
| 阶段4 持续校正（FR-8.6 动态切换；NFR-2.10 每 5s 采样，gate-P3①）与回切（FR-10.6 低占空比重探） | 传输层（offset 续传）落地单元；或直连劣化实测出现 |
| QoS 端口轮换 30-45s | QoS 限速实测命中（会话时长<限速判定窗；或「映射>1min」限速证据到位） |
| TCP 打洞 P3 | UDP 出站被拦截实测出现（企业/校园场景数据） |
| nat_type 门控 punch | 短窗失败率实测>30% |
| IPv6 专项（候选含 v6 照发，C6 机会性） | 双端 v6 可入站实测 |
| QUIC 0-RTT / 多 stream | 传输层提出多流需求 |
| m2relay 实链全整合（quicprobe 走真实 rendezvous 取候选） | U-M2-08 真链路集成 |
| 公网 punch/STUN 补证 | SG 3478/3479/udp 放行（连续第三单元；已向用户提示） |
| 真实 NAT 互打（双网双机） | 第二台可协调设备/网络可用 |
