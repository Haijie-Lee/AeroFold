# CONTEXT.md — AeroFold 领域词汇表与铁律

> 用途：术语 / 角色 / 缩写 / 铁律存疑时查这里。本文件由 caliber 插件 SessionStart hook 每会话自动注入（加载时机契约见 docs/README.md §1）。
> 维护：新术语随 docs/README.md §9 四层路由落档时顺手补一行；铁律只写「是什么」，why 一律链接到 docs/ 对应文档。
> 真值纪律：本表若与代码冲突，以代码为准并原地修正本表。
> 建立：2026-09-21 by caliber:update-docs

## 1. 角色表

| ID | 角色 | 说明 |
|---|---|---|
| 0 | 发送端 Sender | 拖拽文件发起投递的一方；须先见接收端在线才可发送/重发/续传（C3） |
| 1 | 接收端 Receiver | 生成密钥、登记白名单、决定是否接收的一方；断点续传权威状态持有者（C3） |
| 2 | 信令服务 Signaling | WebSocket 候选地址交换与打洞协调 |
| 3 | 在线状态服务 Presence | 心跳维系实时可达性，是发起发送的前置条件 |
| 4 | 配对与密钥服务 | Argon2id 密钥校验 · 白名单 · 密钥轮换 |
| 5 | STUN 服务 | 反射地址与 NAT 类型探测（自建——公共 STUN 在本机全部不可达） |
| 6 | 中继服务 Relay | 兜底路径：无状态加密报文转发，不落盘 |

## 2. 术语表

> SRS = [docs/AeroFold-需求规格与技术架构方案.md](docs/AeroFold-需求规格与技术架构方案.md)（需求规格与技术架构 v1.4）

| 术语 | 含义 | 权威文档 |
|---|---|---|
| AeroFold | 跨局域网大文件直传工具；P2P 直连优先、中继兜底、服务端零存储 | SRS §1.1 |
| 会话 Session | 一次「发送端→接收端」的传输上下文，承载 1..9 个文件 | SRS §0.2 |
| 分片 Chunk | 文件切分后的传输单元，断点续传的最小粒度 | SRS §0.2 |
| P2P 直连 Direct Path | 数据不经云端服务器、直接在两端之间传输的路径 | SRS §0.2 |
| 打洞 Hole Punching | 双方同时向对方公网映射地址发包，使各自 NAT 生成表项放行对向流量 | SRS §0.2 |
| STUN | 探测自身公网映射地址（反射地址）的协议，打洞前置步骤 | SRS §0.2 |
| 对称型 NAT / EDM NAT | 同一内网端点访问不同目的地被映射为不同公网端口的 NAT，打洞需端口预测 | SRS §0.2 |
| 候选地址 Candidate | 一端的可达地址集合（局域网/IPv6/STUN 反射/中继），按优先级排序 | SRS §0.2 |
| 连接建立阶梯 | 候选路径并行竞速集合（局域网→IPv4 打洞→TCP 打洞→IPv6 机会性→中继） | SRS §0.2 |
| 链路择优 Path Selection | 建链后基于实测吞吐与延迟在可用路径间选择，支持运行中动态切换 | SRS §0.2 |
| 中继 Relay | 数据经云端服务器转发的兜底路径（非直连） | SRS §0.2 |
| 流式中继 Streaming Relay | 服务端不落盘、收到即转发的唯一中继形态 | SRS §0.2 |
| 在线状态 Presence | 客户端与云端长连接维系的实时可达性标记，发起发送的前置条件 | SRS §0.2 |
| 发送端白名单 Allowlist | 接收端登记的、可用固定密钥免确认投递的发送端公钥指纹集合 | SRS §0.2 |
| 写穿透确认 Write-through Ack | 接收端分片写入完成后回传的应用层回执，断点续传凭证来源 | SRS §0.2 |
| 回退速率验收 Relay Speed Acceptance | 降级至中继后须先实测速率并与保底阈值比对，达标才进入正式传输 | SRS §0.2 / C8 |
| 保底速率 Floor Rate | 判定回退路径「是否可用」的速率下限；低于该值不静默开始传输 | SRS §0.2 |
| 回切 Failback | 中继运行期间周期重探直连，直连恢复且实测更快则无损切回 | SRS §0.2 |
| 严格直连模式 Strict P2P | 用户可选策略：禁止中继兜底，仅允许直连路径 | SRS §0.2 |
| 链路体检 Link Health Check | 发起传输前的三层递进探测，产出体检报告与选路先验（TTL 30 min） | SRS FR-9 |
| Layer A / B / C | 体检三层：A 本机网络画像（<1 s）/ B 候选路径连通性（3–10 s）/ C 双向带宽实测（每向 10–35 s） | SRS FR-9.3–9.6 |
| 快速档 / 深度档 | 体检档位：快速档 = A+B+单向 10 s 轻量探针（默认）；深度档 = +双向 30 s 全速探针 | SRS FR-9.13 |
| 固定密钥 / 临时密钥 | 接收端两种授权：固定密钥（免确认，须叠加白名单）/ 临时密钥（需确认，接收端生成可轮换） | SRS §0.3、C1/C2 |
| iroh | 历史 P2P 引擎（M0 选型 v1.2.0），R15 方向 A 裁定后弃用——现传输面=自研 QUIC 打洞（transport-quic）+Go WS 中继（m2relay） | SRS §0.4 R15、docs/architecture/p2p-direct-path.md |
| Tauri 2 | 桌面端壳（Rust + Tauri 2 已确认；BLAKE3 吞吐 2043 vs 1372 MB/s） | poc/（PoC 实测基准原物） |
| BLAKE3 | 选定哈希算法，技术栈决策的吞吐基准 | poc/rust-poc/Cargo.toml |
| C1–C23 | 已冻结的需求决策项（不再作为待定项） | SRS §0.4 |
| Q1–Q20 | 需求澄清问题清单，**全部已确认并回填**（Q18→C10、Q19→C11、Q10→C15、Q15→C7、Q3/Q4/Q5/Q6/Q9/Q12→C17–C22） | SRS §3.4 / §0.4 |
| FR / NFR | 功能需求 / 非功能需求编号（NFR-2.x 承载验收阈值） | SRS §3 |
| D 项 / R 项 | 待决策事项（§10）/ 风险项（§9） | SRS §9、§10 |
| M0–M5 | 实施计划里程碑（M0 立项与详细设计 … M5 传输与路径优化） | SRS §8 |
| AC | 验收标准：36 条注册表 + 36 个骨架脚本 + run_all.py | acceptance/ |
| 决策门② | 国内 NAT 打洞成功率实测——已收口（LAN 批关账，跨 NAT 打洞类排除裁定不变） | docs/TODO.md（2026-09-29 LAN 行） |
| 设计基线 | AeroFold Web UI 设计资产（原型 / 语义 token / 前端交接说明 / 状态机数据契约） | docs/designs/web-ui/README.md |

## 3. 铁律

<!-- 每条一行，只写「是什么」+ 链接；示例格式：
1. mesh 帧格式改动必须双端同发——见 docs/architecture/mesh-wire.md
-->

1. 新 TLS 消费点（tungstenite/reqwest 等）必须先 `install_pq_provider()`——公网入口键控 ClientHello PQ 形态，rustls 默认 ring 形态必被切——见 docs/architecture/tls-pq.md
2. 产品发送链装配必须走 `product_send_config()`（ack_timeout=90s）——默认 10s 在中继限速交付下结构性触发整块重传——见 client/src-tauri/src/send_engine.rs
3. 接收端 ACK 前置 = .part fsync + SQLite commit 双落——单边落即回 ACK 会破坏断点续传一致性——见 crates/aerofold-recv/src/partfile.rs
