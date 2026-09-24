# 2026-09-24 CGNAT 下「路由器绑定域名」与直连路径全景调研

> 任务来源：用户提问「接收端（GCNAT/CGNAT 网络）通过路由器绑定一个域名，能否做到类似打洞（发送端直接发送到接收端）的效果」，往「真直连」目标做方案调研。
> 证据纪律：定量断言四要素（来源/日期/测量条件/口径）；证据强度三档〔规范〕〔官方〕〔轶闻〕；结论与证据分离。
> 术语注：用户口中的「GCNAT」= CGNAT（Carrier-Grade NAT，运营商级 NAT，NAT444），下文统一写 CGNAT。

## §0 TL;DR 判定表

| 路径 | 能否「发送端直发接收端」 | 关键前提 | 证据强度 |
|---|---|---|---|
| ①DDNS 纯域名解析更新 | **否** | —（只解决命名，不解决可达性） | 〔规范〕 |
| ②路由器端口映射（UPnP/NAT-PMP/PCP/DMZ） | **否**（CGNAT 下） | 仅作用于自家 CPE 一层；CGN 层另有 PCP 通道（见 2.3） | 〔规范〕 |
| ③路由器内置「内网穿透型」绑域名（花生壳等） | **否**——本质是中继 | 能用=数据经第三方转发，等于回到 M2 自建中继路线 | 〔官方〕厂商自述流量路径 |
| IPv6 直连 | **条件成立时是**（首选押注） | 双端全局 v6 地址 + CPE 防火墙放行（默认拒绝，需例外） | 〔规范〕+〔官方〕；国内部署面〔官方〕 |
| 公网 IPv4 + DDNS + 端口映射 | **是** | 运营商给公网 IP（电信/联通可申请、地区差异大；移动难） | 政策面〔轶闻〕，时效风险 |
| PCP 向 CGN 请求入站映射 | **条件成立时是**（本调研新发现） | ISP 的 CGN 实现并放行 PCP（规范要求 SHOULD，现实开放度未测） | 〔规范〕存在性 + 现实待实测 |
| 反向拨号（receiver 主动外连） | **条件成立时是** | 任一侧入站可达（公网 IP / v6）即可；双侧 CGN 时失效 | 〔规范〕模式（FTP active/ICE role） |
| 同 CGN 池两用户互访 | **条件成立时是** | 一级 CGN 支持 hairpin，或 CGN 层映射为 EIM 才谈打洞 | 〔规范〕RFC 5128 §5.4 |
| 对称 NAT 端口预测/birthday attack | **大概率否** | 负载下失效；CGN 规范自带反猜测设计（REQ-15） | 〔规范〕 |
| Teredo / 6to4 隧道 | **否** | Windows 默认禁用 / anycast 变体已废止 | 〔规范〕+二手〔轶闻〕 |

**一句话**：域名绑定≠可达性；CGNAT 的死结是「没有独立的入站映射」，与打洞失败同根因。真直连的活路是 IPv6、公网 IPv4、反向拨号（拓扑不对称时）和「同池/CGN-PCP」两条待实测暗线。

## §1 「路由器绑定域名」三机制逐个判定（用户问题的直接回答）

1. **DDNS 纯解析更新**：DDNS = DNS 记录动态更新（RFC 2136 DNS UPDATE 机制族），只回答「这个名字指向哪个地址」。它不创建、不维持任何 NAT 映射。CGNAT 下域名最终解析到的地址要么是运营商共享出口、要么是 `100.64.0.0/10` 共享地址空间地址（RFC 6598：「not globally routable address space and can be used by multiple pieces of equipment」），全球互联网无法主动送达。**判定：无效。**
2. **路由器端口映射**（UPnP IGD / NAT-PMP RFC 6886 / PCP RFC 6887 / DMZ）：作用域=请求到达的那台 NAT。家庭 CPE 上的映射只能打穿家内一层 NAT；上游 CGN 不在 UPnP/NAT-PMP 的作用域内。**判定：CGNAT 下无效**——但 PCP 是例外协议（设计上可跨到 CGN，见 2.3）。
3. **「内网穿透型」绑域名**（花生壳/向日葵/蒲公英/frp 类）：贝锐（花生壳厂商）官网自述：「花生壳通过在客户端与云端服务器之间建立加密隧道，将外部请求通过**中继方式转发**到内网设备，即使没有公网IP也能访问」；并自述「DDNS 是地址同步，穿透是连接建立」（sunlogin.oray.com/news/48012.html，2026-09-24 访问）。基础设施侧自述「全国范围内部署数千台转发服务器」。**判定：能用，但数据经第三方转发=中继，不构成直连**——与 AeroFold 现行 M2 自建中继是同一形态，只是别人家的中继。

## §2 真直连路径详述

### 2.1 IPv6 直连（首选押注）

- 机制：CGNAT 卡的只是 IPv4 入站映射；IPv6 每台设备有全局单播地址（GUA，`2000::/3`），入站可达性只隔一层 CPE 防火墙——这层是用户可控制的（自家设备）。
- CPE 防火墙默认行为〔规范〕：RFC 6092 §2.3「transport layer traffic is not forwarded into the interior network ... unless it has been solicited explicitly」——**默认拒绝未经请求的入站**，但明文提供放行机制：管理员配置例外（§2.3「configured exceptions set by the network administrator」）、REC-48 动态放行协议（「SHOULD implement a protocol to permit applications to solicit inbound traffic without advance knowledge of the addresses of exterior nodes」，候选项列举 NAT-PMP/UPnP-IGD/STUN）、REC-49「transparent mode」（转发所有 unsolicited 流的易选配置项）。
- 国内部署面〔官方〕：中央网信办 2025-08 通报（cac.gov.cn 2025-08-01，数据截至 2025-06，国家 IPv6 发展监测平台）：IPv6 活跃用户 8.34 亿、占网民 75.29%；全国 IPv6 流量占比 31.12%，其中**固定网络 28.32%**、移动网络 66.00%。三部门《2025 年深入推进 IPv6 规模部署和应用工作要点》（gov.cn/cac.gov.cn 2025-05-20）目标：2025 年末活跃用户 8.5 亿、固定网络流量占比 27%。**口径警示**：「活跃用户/流量占比」≠「每台设备有可入站 GUA」，CPE 入站放行是逐户配置问题，须实测。
- iroh 侧〔官方〕：docs.iroh.computer FAQ——「Iroh binds two UDP ports, one for IPv4 and one for IPv6」，直连走 UDP、与 relay 的会合走 TCP 443（HTTPS 升 WebSocket）；docs.rs/iroh——经 home relay 建链后立即尝试 hole punch 升级直连。iroh 原生支持 v6 候选，与 U-M1-04 已实现的 ipv6 候选/幽灵过滤衔接。
- 风险：境内路径对长 TLS 流存在「放行握手、中流切断」型干扰（本项目 u07 实证，见 §5），该干扰是否波及 v6 路径未知，需实测。

### 2.2 公网 IPv4 + DDNS + 端口映射（「绑域名」唯一成立的情形）

- 成立条件：接收端拿到**真公网 IPv4**后，DDNS（域名指向动态公网 IP）+ CPE 端口映射才真正打通入站——此时「绑定域名」方案完全成立且是标准做法。
- 现实政策〔轶闻，全部时效风险〕：电信/联通家宽可通过客服工单/投诉申请动态公网（案例：湖北电信投诉两次成功——smzdm.com 2025-12 讨论区；联通 APP 工单教程 2026-04——bilibili；案例口径互相矛盾：有跟帖称广东加钱可给、另有跟帖称广州联通移动加钱也不给），地区差异大；移动宽带历史口径「宁可拆机也不给公网」（microcai.org 2019，**时效风险高**）。固定/静态公网=商宽专线产品，不在家宽范围。**无任何一手官方资费/政策页被本次调研捕获**，申请可行性需按接收端实际地区 2026 实测（打客服工单即可测）。

### 2.3 PCP 向 CGN 请求入站映射（本调研新发现，值得进实验清单）

- 规范事实链〔规范〕：
  - RFC 6888（CGN 共同需求）REQ-9：「**A CGN MUST implement a protocol giving subscribers explicit control over NAT mappings. That protocol SHOULD be the Port Control Protocol**」——运营商级 NAT 按规范必须给用户映射控制通道，首选 PCP。
  - RFC 6887（PCP）§1：「PCP is designed to be implemented in the context of Carrier-Grade NATs (CGNs) and small NATs」；「PCP allows hosts to operate servers ... including **when behind a CGN operated by their Internet service provider**」；MAP opcode 可创建**显式动态入站映射**（§3 Mapping Types）。
  - RFC 6887 §3/§8.1：嵌套 NAT 下「A PCP server in a NAT gateway that is itself a client of another NAT gateway (nested NAT) may itself act as a PCP client to the upstream NAT」——即家用 CPE 可代用户向 CGN 发 PCP 请求（CPE 需支持嵌套转发，多数家用固件未必做）。
  - 判型便利：PCP 响应码 `ADDRESS_MISMATCH`（§7.4）用于探测「PCP client 与受控 NAT 之间存在意外 NAT」——可反向当 CGN 探测器用。
- 判定：**「CGNAT=绝无入站」在规范层面不成立**——存在标准的映射控制通道。但现实开放度是关键未知：国内运营商 CGN 是否实现/放行 PCP 对最终用户，本次调研**未找到任何一手或轶闻证据**（空白）。无论结果如何都是一条低成本可证伪实验（§6 L2），且结果双赢：通=拿到真直连通道；不通=决策门② 阴性证据入档。

### 2.4 反向拨号（reverse connection）

- 原理：可达性不对称时，**谁可达谁监听，不可达方主动外连**。数据语义仍是发送端推送给接收端，仅传输层建链方向反转。经典同款：FTP active 模式（RFC 959，数据连接由服务端回拨客户端）；WebRTC ICE 的 controlling/controlled 角色决定拨测方向（RFC 8445）。〔规范·未逐字核对〕
- 适用面：发送端有公网 IP/v6 而接收端 CGNAT 时（或反向），是零新增基础设施的真直连。
- 边界：双侧都不可入站时失效，仍需打洞或中继兜底。
- 对 AeroFold 的架构影响小：`path_type` 五枚举（lan/ipv4_punch/tcp_punch/ipv6/relay）描述的是**数据路径**，反向拨号在语义上仍是 lan/ipv4_punch/ipv6 之一；需要的只是候选交换里加「拨号角色提示」（谁 listen 谁 dial）——可挂 U-M1-04 契约扩展（REVISION 线）。

### 2.5 同 CGN 池互访 / hairpin（决策门② 的正路）

- 规范判定句〔规范〕RFC 5128 §5.4：「hosts behind the same first-level NAT but different second-level NATs do not have a way to communicate ... unless the first-level NAT also supports hairpinning」——同一台 CGN 下的两户用户能否互访，取决于 CGN hairpin 支持；映射行为为 EIM（RFC 4787 REQ-1）时打洞在 CGN 层才成立。
- 设备支持率（历史样本）：RFC 5128 §4 hairpinning「less than 25% of the devices passed the tests」——**四要素：来源 RFC 5128 §4 / 日期 2007（测量约 2004-05）/ 条件 当年消费级 NAT 设备样本 / 口径 设备级通过率，与国内 CGN 现状异质，仅作先验**。
- 意义：同城同运营商两户（E1b 志愿者场景）互探，正好把「同池可行性」变成可测命题（§6 L4）。

### 2.6 端口预测 / birthday attack（反面结论）

- Ford et al.（USENIX ATC 2005，peer-to-peer across NATs 原始论文）：端口预测「the predicted port number might already be in use ... another client behind the same NAT might initiate an unrelated session at the wrong time」，结论「it does not represent a robust long-term solution」〔规范类论文/原文摘自 usenix.org PDF〕。
- RFC 5128 §3.5：预测技巧「much less likely to work when either NAT involved is under load」；双层 NAT「little chance of working if either client is behind two or more levels of NAT」；§5.2 对称（EDM）NAT 上「TCP/UDP hole punching will not work across these NAT devices」。
- 反制设计：RFC 6888 REQ-15「A CGN's port allocation scheme ... SHOULD make it hard for attackers to guess port numbers」——**CGN 规范本身要求端口不可猜测**，端口预测在 CGN 面前是与规范设计对抗。
- 打洞历史成功率口径警示：RFC 5128 §4 引 P2P-NAT/NAT-CHECK 测量「UDP hole punching works widely on more than 80% of the NAT devices」「TCP ... just over 60%」（TCP-CHARACT 复杂技术「up to 88%」）——**四要素：来源 RFC 5128 §4 / 日期 2007（测量约 2004-05）/ 条件 当年欧美消费级 NAT 样本 / 口径 设备级非会话级、非国内 CGN 现状**。不得外推为国内成功率。
- 有社区帖声称端口预测论文可达 97%（libp2p 论坛）〔轶闻〕，未见原始测量条件，不采信为依据。

## §3 类直连替代（明确不是直连）

- **自建 iroh-relay（现行 M2 主线）**：iroh 官方定位即「hole punch 失败则回落 relay」（github.com/n0-computer/iroh：「if necessary, iroh tries to hole-punch. Should this fail, it can fall back to ... relay servers」）；iroh-relay crate 自述「This is the code we run in production for the public relays, and you can, too」〔官方〕——自建中继是官方支持的一等形态。生产遥测传闻「打洞 ~90% 成功、~95% 流量走直连」（Pinggy 博客 2025 转述）〔轶闻，口径不全〕。
- **Tailscale/DERP 栈**：官方博客（tailscale.com/blog/how-nat-traversal-works、nat-traversal-improvements-pt-1）自述「every connection technically begins via DERP, then upgrades to a direct link if possible」〔官方〕——业界成熟栈同样采用「中继先行 + 打洞升级」架构，与 AeroFold 阶梯同构；对称 NAT 下落 DERP 中继。
- **coturn/TURN（RFC 5766）**：协议定义即中继转发〔规范·未逐字核对〕，用于兜底不用于直连。
- 带宽成本/延迟量级：本次调研无一手计费数据（云商计费页变动快，需求时现查），不入结论。

## §4 已证否 / 低性价比清单

| 项 | 为什么不行 | 证据 |
|---|---|---|
| Teredo（2001::/32） | Windows 10 1803+ 默认禁用；设计定位是「IPv6 of last resort」，数据常经公共 relay 转发 | RFC 4380（定位）〔规范〕；Windows 默认禁用〔轶闻：Wikipedia/oneuptime 2026-03，微软官方文档未直接核对〕 |
| anycast 6to4 / PMT | 已被 RFC 7526 正式废止（「severe practical problems」）；unicast 6to4（2002::/16）**未被正式废止**但主机「MUST also be disabled by default」 | RFC 7526 §3/§4/§5〔规范〕（勘误记录：本调研立项时预设「6to4 全废」，原文只废 anycast 变体，以原文为准） |
| UPnP/NAT-PMP 对 CGNAT | 作用域=自家 CPE，请求到不了运营商层 | RFC 6886/6887 作用域〔规范〕；例外=PCP 嵌套转发（2.3） |
| 双层 NAT TCP 打洞 | 内层对称 NAT + 多级 NAT 下端口预测「little chance」 | RFC 5128 §3.5〔规范〕 |
| 幽灵地址当候选 | Teredo/6to4/ULA/链路本地地址均非全局可达候选，上报即浪费 | 上述 + U-M1-04 Q6 已实现过滤（项目内证据） |

## §5 与 AeroFold 的映射

1. **连接阶梯（lan→ipv4_punch→tcp_punch→ipv6→relay）**：调研支持把 ipv6 从「机会性」升为「v4 打洞同级甚至优先」——CGNAT 面前 v4 打洞胜率低（§2.6），而 v6 不需要打洞只需要 CPE 放行。不改 SRS 阶梯语义的前提下，可在 U-M1-04 候选 priority 与 FR-8.13 探测的择优先验上落实。
2. **反向拨号**：`path_type` 语义无需新增值，只需候选交换带 dial 角色提示（REVISION 提案线索）。
3. **PCP 探测位**：归 Layer A/B 体检（U-M0-06 B 层挂起重访项正好容纳）；探测结果直接喂决策门②。
4. **决策门② 收口形态修正**：按 u07-m1-revisit.md（阴性结果在档），跨网打洞从未被直接证否——被掐死的是会合/中继通道（路径干扰中流切断），打洞成功率**未能采样**。本调研补出决策门② 的完整可测矩阵：E1b 同池互探（L4）+ E5 IPv6 可入站（L3）+ PCP 通道（L2）+ 端口预测定量（L6，低优先）。
5. **域名选型风险**：境内路径疑似对 IP 形态域名（sslip.io 类）键控干扰（u06/u07 + KI-017/KI-018）——即便走公网 IPv4+DDNS，生产域名应避开 IP 形态。

## §6 可证伪实验清单（litmus）

| # | 实验 | 目的 | 步骤要点 | 判据（证实/证否） |
|---|---|---|---|---|
| L1 | CGN 判型 | 确认接收端 NAT 拓扑 | 查 CPE WAN 地址是否 100.64.0.0/10/RFC1918；自建 STUN 多次观测映射端口稳定性 | WAN=100.64/10 → CGN 实锤；映射端口跨目的地址不变=EIM（打洞有戏），变=EDM（打洞死） |
| L2 | PCP 通道探测 | 检验 2.3 新发现 | PCP MAP 向默认网关（及探测其是否嵌套转发至 CGN）发请求，记录响应码 | SUCCESS+外部可连=CGN 级直连通道打通（重大利好）；NOT_AUTHORIZED/超时=通道不存在，阴性入档决策门② |
| L3 | IPv6 双端可入站 | 验证首选路径 | 双端取 GUA，一端 listen、对端直拨 v6 地址+端口；CPE 默认/例外/透明模式三档各测 | v6 直连建立且吞吐≥中继 → 进阶梯首选；默认档被拦 → 记录「需配置放行」为产品引导项 |
| L4 | 同池互访（E1b） | 决策门② 同池分支 | 同城同运营商两户互拨对方 STUN 反射地址（含同时拨=打洞语义） | 通=同池 hairpin/互访成立；不通=同池分支证否 |
| L5 | 反向拨号 | 拓扑不对称直连 | 一侧公网 IP/v6 监听，CGN 侧主动 dial，走完整传输 | 建链成功且应用层语义（发送端推流）不变 → 沉淀为阶梯拨号角色提示 |
| L6 | 端口预测定量（低优先） | 决策门② 定量补样 | 对称 NAT 双端端口预测尝试 N 次，分空闲/负载两组 | 成功率与负载相关性入档；预期阴性（§2.6），阴性也值钱 |

## §7 证据台账

| # | 来源 | 日期 | 类型 | 支撑结论 |
|---|---|---|---|---|
| S1 | RFC 6598（Shared Address Space 100.64.0.0/10） | 2012 | 〔规范〕 | §1-DDNS 无效（地址不可全球路由） |
| S2 | RFC 6888（CGN 共同需求）REQ-4/7/9/15 | 2012 | 〔规范〕 | §2.3 PCP 通道存在性；§2.6 反猜测设计 |
| S3 | RFC 4787（NAT 行为需求）REQ-1/8/9 | 2007 | 〔规范〕 | EIM/EDM 分类；hairpin=REQ-9（勘误：常见二手写 REQ-8）；过滤组合判打洞 |
| S4 | RFC 5128（P2P 穿 NAT 现状）§3.5/§5.2/§5.4/§4 | 2007（测量 ~2004-05） | 〔规范〕 | 打洞成功率历史值（>80%/60%/88%，口径警示）；对称 NAT 打洞死；同池 hairpin 判定句；hairpin <25% |
| S5 | RFC 6887（PCP）§1/§2.1/§3/§7.4 | 2013 | 〔规范〕 | CGN 部署场景、显式入站映射、嵌套转发、ADDRESS_MISMATCH 判型 |
| S6 | RFC 6092（IPv6 CPE 防火墙）§2.3/§3.3.1/§3.4 | 2011 | 〔规范〕 | v6 默认拒入站 + REC-48 动态放行 + REC-49 透明模式 |
| S7 | RFC 7526 | 2015 | 〔规范〕 | anycast 6to4/PMT 废止；unicast 2002::/16 未废但默认禁用（勘误本调研预设） |
| S8 | Ford et al., USENIX ATC 2005（P2P across NATs） | 2005 | 〔规范类论文〕 | 端口预测脆弱性与「非长期方案」结论 |
| S9 | RFC 959 / RFC 8445 / RFC 5766 | 1981/2018/2010 | 〔规范·未逐字核对〕 | 反向拨号模式类比（FTP active/ICE 角色）；TURN=中继 |
| S10 | 中央网信办：我国 2025 年 IPv6 呈现良好发展势头 | 2025-08-01（数据截至 2025-06） | 〔官方〕 | 活跃用户 8.34 亿/75.29%；固定网络流量占比 28.32% |
| S11 | 三部门《2025 年深入推进 IPv6 规模部署和应用工作要点》 | 2025-05-20 | 〔官方〕 | 2025 年末 8.5 亿/27%/70% 目标 |
| S12 | 贝锐官网：DDNS 与内网穿透教程 | 2026-09-24 访问 | 〔官方（厂商自述）〕 | §1-3 穿透=云端服务器中继转发（非直连） |
| S13 | n0-computer/iroh README + docs.iroh.computer FAQ + docs.rs/iroh | 2026-09-24 访问 | 〔官方〕 | relay+打洞升级架构；v4/v6 双 UDP 绑定；自建 iroh-relay 官方支持 |
| S14 | Tailscale 官方博客两篇（how-nat-traversal-works / improvements-pt-1） | 2020/2024 | 〔官方〕 | 「DERP 先行+直连升级」业界同构形态 |
| S15 | smzdm/bilibili/microcai/CSDN 等公网 IP 申请案例 | 2019–2026-04 | 〔轶闻〕 | 2.2 政策口径（地区差异大、移动难）；100.64/100.72 判 CGN 的实用判据 |
| S16 | Pinggy 博客（iroh/Tailscale 解读）、libp2p 论坛、Wikipedia/oneuptime（Teredo） | 2025–2026 | 〔轶闻〕 | iroh ~90%/95% 转述（口径不全）；97% 端口预测声称（不采信）；Teredo Windows 默认禁用 |
| S17 | 项目内：.campaign/evidence/m1/u07-m1-revisit.md、docs/plans/2026-09-22-u-m1-04-…、docs/learnings/2026-09-23-domestic-tls-interference-diagnosis.md | 2026-09 | 项目内证据 | §5 映射：打洞未被直接证否（阴性=会合通道不可用）；双口径埋点已建；路径干扰风险 |

**遗留空白**（诚实登记）：①国内运营商 CGN 的 PCP 放行现状——零证据，待 L2 实测；②运营商公网 IP 官方政策/资费——无一手页面；③境内 v6 长流是否被路径干扰波及——未测；④iroh 生产打洞成功率——仅轶闻转述。
