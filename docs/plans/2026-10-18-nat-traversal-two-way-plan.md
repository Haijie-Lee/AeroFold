# 2026-10-18 二级 NAT 穿透双方向优化 plan（ML，coding-forge 路径）

> 状态：**v3 执行版**（v1 制坯 + 自审 7 修 + 三席汇总裁定修复〔architect P1×2/P2×3/P3×2 + temporal 6+3 + 彩排 Phase1 22 点位 + Phase2 技能消费回写〕，2026-10-18；裁定记录见台账。
> 台账：`.caliber/exec/2026-10-18-nat-traversal-two-way/progress.md`（Ruling-1 方案选定/前提清单/对照表）。
> 真机拓扑（实测 2026-10-18）：PC=192.168.5.23（以太网主段）↔ 手机=192.168.31.20（红米 AX6E 二级 NAT 后，WAN 口在主段；**用户已开启路由器 UPnP**）。Windows 防火墙专用+公用双档均关闭（netsh 实测 2026-10-18）。手机设备 2d4553bd（Mi 10 Pro/MIUI），双端已装含观测面产物（T4 指纹：APK sha256=efa4eb798e0b6e392e0a8f31f0018666ccdf04671d03b263d88468e5cc2e3516 / 桌面 aerofold-ui.exe 22120448B/0.3.0）。

## 一、对齐快照（阶段 1 产物，五段）

**目标重推**：跨网段/二级 NAT 拓扑下打通局域网直传数据面——两方向产品化（①路由器端口映射候选生产者：UPnP/IGD→NAT-PMP/PCP 降级链；②打洞增强：失败 reason 细分+窗耗尽后对已知候选拨号 B+），定音实验先行（解剖 PUNCH 死点），双端重建后真机矩阵验证（含观测批遗留的 12 行补测）。

**道层条款**：无——轻量档未澄清（deep-probe 轻量档无道层产物；价值排序以用户指令为准：两方向都做、无需手工配网、失败回退中继兜底不可破）。

**开放决策点+方案选定记录**：Ruling-1（缺席默认可推翻）=甲案（定音先行+映射轨/增强轨并进），吸收借鉴⑤reason 闭集细分⑥NAT-PMP/PCP 降级探测⑦映射租约生命周期；否决⑧「strict 链无 GET 兜底」断言（事实错误，D-2 在案）⑨「Windows 入站流需 PC 首包打开」为关键路径（防火墙双档关闭实测）⑩PathController 数据面接线（挂起，触发器=UPnP 缺席环境收益需求或 relay 先行产品化需求）。QUIC 拨号角色开放点裁定=K4（guest 窗耗尽后 dial-known，host 保持 serve+pin，零服务端协议改动）。

**挂起项（带触发器）**：①PathController relay 先行+晋升接线——触发器=UPnP 缺席环境收益需求出现或 A 形态产品化需求立项；②同公网 srflx+hairpin+端口预测路线——触发器=portmap 与 B+ 双双实证无效且用户接受 <25% 历史成功率；③IPv6 GUA 逃逸（cgnat research 首选押注）——触发器=双端有 GUA 且 CPE 放行实测通过（机会项，本批不做）；④映射租约 renew——触发器=会话时长可超 3600s 租约时。

**前提清单（本方案假设为真）**：
1. 红米 AX6E 的 UPnP/IGD 真实响应 AddPortMapping（T1 发 3 证实前为假设；不成立=映射腿自动缺席，不阻批，B+ 独立覆盖）；
2. 手机→主网段出站 UDP 可达（T1 发 1 判——最大未知；不成立则 B+ 无效、由映射腿覆盖）；
3. 映射候选可骑现有 lan/ipv4_srflx 候选类型上报（server/internal/candidates/net.go 的 filter 对 lan 放行 RFC1918——代码实读 2026-10-18）；
4. IGD/NAT-PMP/PCP 探测预算 ≤2s 且不阻塞会话建立（异步机会式）；
5. 定音实验可无产品改动执行（PC 侧 pktmon/tshark + 手机侧 adb/探针）；
6. G4：探测/抓包/映射全程零票证、密钥、身份明文入日志、证据、git。

## 二、Global Constraints

- **GC1 契约闭集**：K1-K7（见契约矩阵）定死；签名/键名/值域/优先级改动=plan 修订级，禁执行者即改。
- **GC2 G4**：ticket/token/密钥/身份明文不入日志、指标、证据、git；抓包与探针产物只留网络层五元组与协议帧摘要。
- **GC3 服务端协议面零改动**：candidates wire 形、filter 规则、会合 REST/WS 均不动（映射候选复用既有类型）；违=停报。
- **GC4 机会式缺席**：IGD/NAT-PMP/PCP 探测失败、映射失败=该候选源缺席+warn 一行，不升级连接失败；回退中继兜底语义不变（FR-8.8 数据面边界，FPX/控制面复用照旧）。
- **GC5 单源**：reason 细分值在 punch.rs/strict_direct.rs 单点定义；K4 帧 reason 键与 K10 diag 消费同一字符串，禁双写。
- **GC6 判据先行**：T1 定音判据、T6 矩阵判据先于任何实验/传输动作落盘（沿观测批 GC6 判例）。
- **GC7 单 commit 单任务**：代码任务每任务恰一个 commit，`T<N>: ` 前缀；fix-round 修复 commit 不计（引擎 fix-loop 语义）；纯操作/调研任务（T0/T1/T5/T6）零 commit 为合法形态。
- **GC8 flake≠回归**：环境抖动（如 strict selfloop 偶发腿败）按判例归因，禁当回归修；两次独立复现才升级。
- **GC9 磁盘纪律**：构建前 `df -h /f` ≥10G；复用既有 target 树（client/src-tauri/target、仓根 target、.gotmp/rust-target），禁新建第四棵。
- **GC10 串行派发**：写工作树的任务一律串行派发（proof-batch 教训四）；只读审查可并行。

## 三、Review Focus（≤5；最可能伤真实用户者在前）

1. **B+ dial-known 连接放大面**：guest 窗耗尽后对多候选拨号可能造成连接堆积/半开悬留（真实用户=内存与端口占用）——T3 验证锚含拨号预算与并发上限断言。
2. **映射 stale 候选**：映射失败/过期/删除后残留候选被 race 浪费或误连（真实用户=建连延迟劣化）——T2 验证锚含 acquire 失败与 drop 删除语义断言。
3. **reason 值域扩破坏既有消费方**：e2e/前端/diag 对 reason 字符串的匹配点（真实用户=诊断信息错乱）——T3 验证锚含全消费面 grep 计数。
4. **IGD 探测阻塞会话**：预算外等待（真实用户=建连卡顿）——T2 验证锚含 acquire 超时路径测试。
5. **定音归因错误把 T2/T3 带偏**：死点表象≠根因（真实用户=整批白做）——T1 归因表三源交叉（抓包+双侧计数+FPX 状态），T2/T3 brief 携 T1 结论为输入。

## 四、契约矩阵

| # | 契约 | 形状（逐字） | 生产 | 消费 |
|---|---|---|---|---|
| K1 | 端口映射生产者 | `pub struct PortmapLease { pub mapped: std::net::SocketAddr, pub lease_secs: u32 }`（Drop 时 best-effort 发删除，失败仅 warn）；`pub async fn acquire_portmap(local_port: u16, budget: std::time::Duration) -> Option<PortmapLease>`（内部降级链 IGD→NAT-PMP→PCP→None，全部失败返 None + warn 一行）；**acquire 结果必落一行诊断**（K10 同通道：`[portmap] mapped=<addr> lease=<s>` 或 `[portmap] absent reason=<igd_timeout\|natpmp_fail\|pcp_fail\|no_gateway>`） | T2 `client/src-tauri/core/src/portmap.rs` | T2 `strict_direct.rs::generate_candidates`、T4 测试、T6 判读 |
| K2 | 映射候选上报 | 映射地址以候选条目复用既有类型上报：mapped IP ∈ RFC1918 → `type=lan`；否则 → `type=ipv4_srflx`；priority=120（现值锚：lan=100、srflx=110、D-3 降值 105，见 `strict_direct.rs::generate_candidates` 注释）；wire 形不变（server filter 零改动） | T2 | T2 race、T6 真机判读 |
| K3 | punch 失败 reason 细分 | reason 值域扩（K4 帧七键闭集不变，只扩 reason 取值）：`no_peers`（候选/兜底全空）、`zero_observed`（race 窗尽零观测源）、`partial_dial_failed`（Partial 观测到但 dial/handshake 失败）、既有 `direct_unavailable_relay`（prefer 回退臂）保留。**载体契约**：reason 经 `strict_direct.rs` 的错误结构新字段携带（如 `StrictError { code, detail, reason_slot: Option<&'static str> }`——现形以 strict_direct.rs `err`/`err_after_fpx` 构造器实文为准改造），帧发射桥 `client/src-tauri/core/src/send_engine.rs`（prefer 回退臂 reason 装配处）与 `client/src-tauri/core/src/recv_answer.rs`（同形镜像处）改读该字段；值单点定义于 strict_direct.rs，GC5 以此为准 | T3 strict_direct.rs+send_engine.rs+recv_answer.rs | 帧、diag、T6 判读、e2e |
| K4 | 观测拨号增强（B+） | guest 在 race 窗耗尽且 peers 非空时，除 observed 源外对**已知候选** dial（顺序=portmap 候选→lan→srflx，同类型内按地址序去重后取前 2；并发上限=同时 2 个 dial；**dial-known 总窗=HANDSHAKE_WINDOW 单窗（实值 5s，`aerofold_transport_quic::controller::HANDSHAKE_WINDOW`，实测 2026-10-18）**——总窗内一次放完/截断，禁多波次拖过 host serve 窗）。**Timeout 支语义（architect P1-1）**：guest Timeout（含零观测）后进 dial-known 者，FPX 读超时/对端缺席出口一律 `err`（fallback_eligible=true，保留 GC4 回退兜底），禁用 `err_after_fpx`（fallback_eligible=false）——host 对称条款（Timeout 亦进 FPX+serve）留 T1 归因后复核，缺席默认=guest 侧语义；host 保持 serve+FPX pin（`crates/aerofold-transport-quic/src/conn.rs` server 分支 pin 语义沿现状）；不新增服务端角色提示 | T3 | T3/T4/T6 |
| K5 | 映射租约生命周期 | acquire 时机=run_strict 候选生成的 **async 上下文内 `await`**（generate_candidates 若为同步函数则 acquire 由其 async 调用方先行 await 后传入结果——禁 block_on 嵌套）；budget 恒 2s（设计值）；删除机制=显式 `release()`（async，会话收尾调用）优先，进程异常退出靠 **Drop 内 `tokio::spawn` fire-and-forget 发 DeletePortMapping**（无 runtime 时跳过，仅 warn）；renew 本批不做（挂起④） | T2 | T4 测试 |
| K6 | 定音产物 | `.caliber/exec/2026-10-18-nat-traversal-two-way/verify/t1-punch-autopsy.md`（判据先行节+归因表）+ `verify/t1-evidence/`（抓包/探针原文） | T1 | T2/T3 brief、T6 |
| K8 | diag 消费格式 | 沿观测批 K10 行格式（`[path] path=… outcome=… punch_ms=… fpx_ms=… timeouts=… reason=…` 与 `[session]` 锚行、K1 新增 `[portmap]` 行同通道）——**K10 在本 plan 语境=观测批 `.caliber/exec/2026-10-18-lan-path-observability/realnet-verify.md` 所载 diag 契约**，reason 字段值即 K3 值域 | T3（沿用） | T6 判读 |
| K9 | e2e 终报键集 | 沿观测批 K11 四键（`path`/`punch_ms`/`fpx_ms`/`punch_timeouts`）+既有键集不变——**K11 在本 plan 语境=观测批 e2e JSON 契约** | T4（沿用） | T4 自验 |
| K7 | 回环仿真腿 | 三新腿型入既有回环 harness：①mock IGD 应答器（SSDP+SOAP 最小面）②单向丢包仿真（A→B 丢、B→A 通）③候选缺席腿（peers 空走 GET 兜底后仍空）；e2e 终报 JSON 键集不变（K11 四键+既有键） | T4 | T4 自验、CI |
| K4-r1（Ruling-7 补条款，2026-10-18 T3 fix round 1；**Ruling-8 修订，2026-10-18 fix round 2，起因=N1 probe-success 幽灵回放**：互镜后回放致 run_recv 首读 [FPX][HELLO]→AFFP1 头 len≈1.09GB→FrameTooLarge） | FPX 探针字节消费安全 | **仅未完成控制交换的消费字节（decode 前失败出口：部分读超时/EOF/not-fpx）**以字节回放载体交还数据流（`PrefixedConn` 语义：AsyncRead 先吐前缀再透传），禁回退后裸读残流；**FPX 互镜完成后消费已入账（39B 控制面流量，双方流位均在 post-FPX 边界），禁回放**——原起因=prefer 互阻拓扑帧失步回归（审查门 F1：host 窗尽即回退写 HELLO，guest 探针吞 39B 前缀→回退→run_recv 帧失步） | T3 `strict_direct.rs::PrefixedConn`+`Decision::RelayReplay` | T3 引擎 SendConn/RecvConn 回退装配、对偶双测 `probe_replay_prefix_byte_equality`（decode 前出口必回放）+`probe_success_fpx_no_ghost_replay`（互镜后出口禁回放）、T4 |

## 五、任务块

### T0 锚点重验挡门（锚密集 plan ≥15 处，按自查清单强制）

画像: 性质=操作; 难度=机械; 领域词=[锚点,grep,重验]
步骤（锚分两类，检查时点不同——temporal F4/彩排 ①-1 双命中裁定）：
1. **现锚**（批首即须 PASS，逐锚 `grep -c` 期望=1 除非另注）：`HANDSHAKE_WINDOW`（strict_direct.rs import ≥1，实读 controller.rs 定义值记报告）、`generate_candidates`（strict_direct.rs ≥1）、`fetch_candidates`（≥1）、`RaceOutcome`（crates/aerofold-transport-quic/src/punch.rs ≥1）、`direct_unavailable_relay`（strict_direct.rs ≥1）、`merge_unique`（strict_direct.rs ≥1）、`PUNCH_MAGIC`（punch.rs ≥1）、`err_after_fpx`（strict_direct.rs ≥1）。
2. **写后锚**（T0 时点标 N/A@T0，由对应任务验证期望覆盖，禁在 T0 grep 判停）：`acquire_portmap`/`PortmapLease`（T2 后 ≥2）、K3 三值 `no_peers`/`zero_observed`/`partial_dial_failed`（T3 后各 ≥1）、`priority=120` 注释（T2 后 ≥1）。
3. 现锚任一不符=停回 plan 修锚，禁带病推进。
Interfaces：Consumes=本 plan 全文；Produces=`.caliber/exec/2026-10-18-nat-traversal-two-way/t0-anchor-check.md`（逐锚命令+值，写后锚行标 N/A@T0）。
验证期望：`grep -c "^|" t0-anchor-check.md` → ≥13（8 现锚+4 写后锚+表头 ≥）；现锚全 PASS；`git status --short` 输出为空（零代码改动）。

### T1 定音实验——PUNCH 死点解剖 + IGD 实测

画像: 性质=调研/操作; 难度=判断; 领域词=[抓包,pktmon,IGD,UDP,归因,真机]
步骤（GC6：步骤 1 判据先落盘，写完才许实验动作）：
1. 判据先行：verify/t1-punch-autopsy.md 开头写死归因表判据——五类死点互斥判定：`no_peers`（候选未到）/`one_way_blocked`（手机→PC 或 PC→手机单向断，以 AFP1 包是否到达分向）/`both_blocked`/`fpx_layer`（race 有观测但 FPX decode/exchange 败）/`confirm_protocol`（包双向到但确认不成）。
2. 发 1（单向通道·手机→PC）：启动双端 prefer_direct 会话（操作沿 `.caliber/exec/2026-10-18-lan-path-observability/realnet-verify.md` 步 0-2 同法），PC 侧抓包——**抓全适配器 UDP、按载荷魔数过滤**（PUNCH magic=`AFP1`，十六进制 `41465031`，锚 `punch.rs` `PUNCH_MAGIC`；不依赖端口暴露——punch socket 为临时口且未入 diag）。工具链序：`pktmon start --capture --comp <以太网适配器名，ipconfig 对号>`（**须管理员/elevated shell**；无权限或缺席 → tshark/Wireshark `udp contains 41:46:50:31`〔冒号形，architect P3-2〕；两者皆缺=报停一行「工具面缺失/权限不足」，不装新软件）。判读有无来自 192.168.5.x（红米 WAN 口）源的 AFP1 载荷。**发 1/发 2 同会话同步采集**（temporal 备案：一次会话 PC 抓包+手机侧计数并采，省真机窗防会话漂移）。落 pcap 摘要+五元组入 t1-evidence/。
3. 发 2（单向通道·PC→手机）：手机侧 `adb shell` 取 diag/logcat 中 punch 计数与对端源；若无现成计数，临时对照=同会话前后 `adb shell cat /proc/net/snmp` Udp 行差值，取字段 `InErrors`/`RcvbufErrors`/`NoPorts` 三项（彩排 ②-2：多字段需钉名；丢弃推断=InErrors/NoPorts 增量与会话时间窗对号）。判读 PC 源 PUNCH 是否到达手机。
4. 发 3（IGD 实测）：先测红米 WAN 侧可达性——PC 跑 `.gotmp/igd-probe.py`（自写 ≤80 行：UDP `socket.socket(AF_INET,SOCK_DGRAM)` bind 任意口后 `sendto` unicast SSDP M-SEARCH 至红米 WAN IP:1900，`settimeout(2)` 收响应；请求头=`M-SEARCH * HTTP/1.1`+`HOST: 239.255.255.250:1900`+`ST: urn:schemas-upnp-org:device:InternetGatewayDevice:1`+`MAN: "ssdp:discover"`+`MX: 2`）。WAN 侧无响应 → 手机侧 unicast 同法：`MSYS_NO_PATHCONV=1 adb shell "printf 'M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nST: urn:schemas-upnp-org:device:InternetGatewayDevice:1\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\n\r\n' | nc -u -w2 192.168.31.10 1900"`（toybox nc；nc 缺席=记录「手机侧探针工具面缺失」判定）。两路均无响应=记录「IGD 可用性待 T2 内嵌探针判」，不阻批（前提 1 的诚实降级）。落响应原文（XML 描述文档 URL/GetExternalIPAddress 输出）入 t1-evidence/。
5. 发 4（FPX 层状态）：复现**观测批 T5** 症状（`.caliber/exec/2026-10-18-lan-path-observability/` 证据所载 `fpx decode failed`/`fpx exchange timeout`——注意本 plan 的 T5=重建部署任务，跨批编号撞名，引用一律带批前缀〔temporal F1/彩排 ①-3 双命中〕），从 diag 时序判 FPX 失败发生在 race 观测前/后。
6. 归因表三源交叉落盘：抓包证据×双侧计数×FPX 状态 → 单一死点归因 + 建议修正指向（供 T2/T3 brief）。
Interfaces：Consumes=realnet-verify.md 步 0 操作法、PUNCH_MAGIC；Produces=K6 产物 + 归因一行（进 T2/T3 brief）。
验证期望：`test -f .caliber/exec/2026-10-18-nat-traversal-two-way/verify/t1-punch-autopsy.md` → 存在；`grep -c "^|" t1-punch-autopsy.md` → ≥6（判据表+归因表行）；归因行恰一行且取值 ∈ 五类闭集；**前提 1 判定行**恰一行（AddPortMapping 实测成/不成/待 T2 判）；**R3 判定行**恰一行（归因=fpx_layer 时写「停报+登记 KI/新批」处置，非 fpx_layer 时写「R3 未触发」）〔temporal F3〕；证据目录文件数 ≥2。

### T2 映射轨——portmap 候选生产者（K1/K2/K5）

画像: 性质=新增; 难度=集成; 领域词=[SSDP,IGD,SOAP,NAT-PMP,PCP,async,候选]
步骤：
1. 选型判断（≤1h，记录进 commit message）：手卷 SSDP+SOAP 最小面（默认，依据=仓内 STUN 手卷先例 `aerofold-checkup/src/stun.rs` + 依赖面最小）vs `igd`/`rupnp` crate（若 tokio 兼容+维护活跃+许可证 Apache-2.0/MIT 即可替换手卷；判断写进报告）。
2. 实现 `client/src-tauri/core/src/portmap.rs`：SSDP M-SEARCH（组播 239.255.255.250:1900；**Rust 形态=`UdpSocket::bind`+`send_to`/`recv_from` 未连接形，禁 `connect` 形**——u-m2-04 教训一的 Rust 等价：connected UDP 被 OS 源过滤吞异源回包）→ 取设备描述 XML → 解析 controlURL（XML 头提取，禁正则贪婪）→ `AddPortMapping` SOAP POST（**SOAP 走 HTTP/TCP 至 controlURL**〔彩排 ①-2〕；映射传输协议字段=17/UDP 语义，internal port=local_port，lease=3600s）→ 回 `PortmapLease`；降级链 NAT-PMP（UDP 5351 到默认网关：opcode=1 即 UDP 映射〔彩排 ②-3 钉值；**T2-fix 勘误 2026-10-18（审查发现1/RFC 6886 §3.2 一手核验）**：原文「opcode=1（REQUEST）+protocol 字段=17」中「（REQUEST）」与「protocol 字段=17」为文误——NAT-PMP 无 protocol 字段（系 PCP MAP 形混入），opcode 语义权威=1-Map UDP/2-Map TCP；彩排②-3 钉值原样放行=plan 逐字文本未独立审的实证〕）→ PCP（UDP 5351，MAP opcode，protocol=17）→ None。全程预算 K1（budget=2s，K5 钉值）。
3. 接线 `generate_candidates`：acquire_portmap(punch socket 本地口) 成功 → 按 K2 合入候选（去重复用 `merge_unique`）；失败 → 跳过+warn 一行。
4. 测试（mock IGD 应答器**归属明说**〔彩排 ②-8〕：本任务先写最小 in-module mock 于 portmap.rs 测试模块，T4 任务将其迁入 aerofold-ui-lib testutil 单源并由 T4 二次消费——迁移即单源化，禁两份长期并存）：acquire 成功路径（断言 mapped SocketAddr 与 SOAP 请求 internal 端口一致）、降级链路径（IGD 超时→NAT-PMP 成功）、全败返 None+零 panic、预算超时路径（mock 不响应，断言 acquire 返回 None 且耗时 ≤ budget+500ms）、**drop_delete 路径**（mock 断言收到 DeletePortMapping——architect P3-1 具名测试）〔测试名 `portmap_drop_delete` 入绿名单〕。
Interfaces：Consumes=punch socket 本地口（`strict_direct.rs` race 起跑点 `local_addr`）、K1/K2/K5；Produces=portmap.rs + generate_candidates 接线。
验证期望：`cd client/src-tauri && cargo test -p aerofold-core` → 全绿且新增测试名逐个在 `test ... ok` 绿名单中出现（列明：`portmap_acquire_success`、`portmap_fallback_natpmp`、`portmap_all_fail_none`、`portmap_budget_timeout`、`portmap_drop_delete`——防零命中假绿，proof-batch 教训五）；`cargo fmt --check -p aerofold-ui -p aerofold-core && cargo clippy --all-targets -- -D warnings` 双 exit 0（`-p` 双包=仓内闸惯例，runbook final-verify.md 锚——fmt `--all` 会爬根 workspace 吞 crates 既往债〔彩排 ①-5 释疑〕）；`grep -c "acquire_portmap" client/src-tauri/core/src/strict_direct.rs` → ≥1。

### T3 增强轨——reason 细分（K3）+ 观测拨号 B+（K4）

画像: 性质=新增; 难度=判断; 领域词=[punch,QUIC,dial,reason,strict_direct]
步骤：
1. reason 细分（K3）：`strict_direct.rs` 三出口单点改 reason——候选全空（含 D-2 GET 兜底后仍空）→ `no_peers`；race 窗尽零观测 → `zero_observed`；Partial 观测后 dial/handshake 败 → `partial_dial_failed`。K4 帧与 K10 diag 消费同串（GC5）；既有 `direct_unavailable_relay` 回退臂不动。
2. 消费面清点：`grep -rn "window elapsed without observed source\|no viable peer candidates\|direct_unavailable_relay" client/src-tauri --include="*.rs"`（改前计数入报告——模式含 `direct_unavailable_relay`〔architect P2-1〕：strict_direct_loop.rs 双桥「恰一帧 relay/direct_unavailable_relay」断言若被细分 reason 波及必先于此发现；旧串真实名=`punch race: window elapsed without observed source`〔architect P2-2 实证〕，模式用后缀形防漏）→ 命中处（测试/文档）同步改锚，禁遗留旧串引用。
3. B+ 实现（K4）：`strict_direct.rs` 观测拨号段扩展——guest 在 race 窗耗尽且 peers 非空时，按 portmap→lan→srflx 顺序对已知候选 dial（并发上限 2，单 dial 超时=HANDSHAKE_WINDOW 现值）；先完成 QUIC 握手者即用，余者 drop（quinn 连接 Drop=已发 CONNECTION_CLOSE，须持连宽限读——2026-10-04 learnings）；host 侧 serve+pin 语义零改动。
4. 测试：dial-known 成功腿（回环单向丢包仿真下 guest 拨 known 候选成链）、并发上限断言（≤2 in-flight dial）、失败腿 reason=`partial_dial_failed`。
Interfaces：Consumes=K3/K4/K6（T1 归因为设计输入——T1 判 fpx_layer 即停报不进本任务〔temporal F3〕）、RaceOutcome 现出口（punch.rs 枚举）、HANDSHAKE_WINDOW；Produces=reason 三值（含载体字段）+dial-known 路径+帧桥改读（send_engine.rs prefer 回退臂 reason 装配处/recv_answer.rs 同形镜像处〔architect P1-2〕）。
验证期望：`cargo test -p aerofold-core` 全绿且新测试名入绿名单（`dial_known_oneway_loss`、`dial_known_concurrency_cap`、`reason_no_peers`、`reason_zero_observed`、`reason_partial_dial_failed`）；`grep -c "no_peers\|zero_observed\|partial_dial_failed" client/src-tauri/core/src/strict_direct.rs` → 各 ≥1（分三次跑）；旧串 `grep -rn "no viable peer candidates after drain+wait" client/src-tauri/core/src crates --include="*.rs" | wc -l` → 0 行（基线=1，实测 2026-10-18 strict_direct.rs:486 err 串；T3 改 reason 后该串必消失——若测试引用旧串同步改锚后仍 >0 =FAIL）；fmt/clippy 双 exit 0。

### T4 回环 harness 三仿真腿（K7）

画像: 性质=新增; 难度=集成; 领域词=[测试,回环,mock,仿真,e2e]
步骤：
1. mock IGD 应答器**迁移单源化**：将 T2 的 in-module mock 从 `client/src-tauri/core/src/portmap.rs` 测试模块迁入 `aerofold-ui-lib testutil`（复用既有单源先例），T2 测试改引之——**迁移完成判据=portmap.rs 内无 mock 副本、testutil 内恰一份**（彩排 ②-8/temporal 备案）。SSDP M-SEARCH 应答+描述 XML+AddPortMapping/DeletePortMapping SOAP 应答。
2. 单向丢包仿真：回环 harness 加方向性 drop 面（A→B 丢弃注入），跑 T3 dial-known 腿验证。
3. 候选缺席腿：peers 空+GET 兜底空 → reason=`no_peers` 断言。
4. e2e 复跑：`cargo run --example e2e loop` 两模式（**=relay 模式/strict 模式两腿**，观测批 T3 同名〔彩排 ②-7 钉名〕）终报 JSON 键集不回归（K9 口径对照行入报告）。
Interfaces：Consumes=K3/K4/K7；Produces=测试资产+e2e 证据。
验证期望：`cargo test --test strict_direct_loop` 全绿且新腿名入绿名单（`oneway_loss_dial_known`、`no_peers_get_fallback_empty`）；e2e stdout 末行含 `"path"` 与 `"punch_timeouts"` 两键（值+命令成对入报告）；fmt/clippy exit 0。

### T5 双端重建部署（操作）

画像: 性质=操作; 难度=机械; 领域词=[构建,部署,Android,tauri,指纹]
步骤：
1. 桌面：`cd client && npm run tauri build`（产物 aerofold-ui.exe；`df -h /f` ≥10G 先行，GC9）；安装+启动。
2. Android：构建+安装（命令逐步=`docs/runbooks/android-build-deploy.md`〔该件含 tauri android universal APK 出包链，NDK 28.1 锚〕；`MSYS_NO_PATHCONV=1` 前缀 adb〔an02 事实 12〕；universal APK 双 ABI）。
3. 版本断言：两端指纹记录（exe 尺寸/mtime、APK sha256、versionCode/lastUpdateTime）供 T6 步 0。
Interfaces：Consumes=T2-T4 产物、观测批 T4 指纹法（`.caliber/exec/2026-10-18-lan-path-observability/task-4-report.md`，跨批引用带前缀）；Produces=部署指纹表（task 报告内）。diag 路径锚（彩排 ④-2；**2026-10-19 执行期勘误〔Ruling-9〕**：两端外层均为**目录**内含同名文件，grep/读取须走内层全路径）：桌面=`%LOCALAPPDATA%/com.aerofold.app/aerofold-debug.log/aerofold-debug.log`（外层为目录）；Android=`/data/data/com.aerofold.app/aerofold-debug.log/aerofold-debug.log`（app_data_dir 数据根下外层为目录，an02 事实 5；T5 坑②实证）。
验证期望：桌面 exe 存在且尺寸 >0（`stat -c %s` 值入报告）；`adb shell dumpsys package com.aerofold.app | grep versionCode` 输出入报告；两端启动后判据=diag 文件 mtime 更新且 `grep -c "\[ws\]" <diag>` ≥1（启动即产 [ws] 行，无会话亦成立）。

### T6 真机验证矩阵（含观测批 12 行补测，TODO 消化）

画像: 性质=操作; 难度=判断; 领域词=[真机,验证矩阵,抓包,mbps]
步骤（GC6 判据先行；操作法沿 realnet-verify.md 步 0）：
1. 判据落盘 `.caliber/exec/2026-10-18-nat-traversal-two-way/verify/t6-matrix.md`：矩阵=2 档（实验档 prefer_direct=true∧strict_direct=false / 对照档 false∧false）×2 方向×3 轮=12 行；fixture=16MiB 随机文件（PowerShell 生成命令=`powershell -c "$b=New-Object byte[] 16777216;(New-Object Random).NextBytes($b);[IO.File]::WriteAllBytes('<工作区>\.gotmpixture-16m.bin',$b)"`+`certutil -hashfile` 记 SHA256）；过线=任一方向 path=direct（outcome=confirmed|partial）且实验档 mbps ≥2×对照档同方向；**记录列 11 列内联**（彩排 ③-4）：`轮次|档位|方向|path|outcome|punch_ms|fpx_ms|punch_timeouts|mbps|duration|取证指针`；**UPnP 在场复查行**（temporal 备案）：矩阵开跑前对红米 WAN IP 复发一发 SSDP 探测（T1 发 3 同法），响应在场性入 t6-matrix.md 头部——矩阵中途响应消失=环境漂移标记行（区分「路线无效」与「路由器 UPnP 被关」）。
2. 每轮前设置断言（彩排 ①-4 具体化：**双读=① Tauri invoke `get_settings` 回读（手机侧 CDP `window.__TAURI_INTERNALS__.invoke`、桌面侧 GUI 驱动或 settings 文件对照）+ ② settings 落盘文件实读**——桌面 `%APPDATA%` 下 settings.json、手机 app 数据根 `aerofold/settings.json`（以 commands.rs 落盘锚为准）；两读一致才开跑）；同档连跑成块；证据 4 通道命名沿 `r<N>-<exp|ctl>-<pc2ph|ph2pc>-<desktop|phone>.png/.txt`。
3. 映射生效断言：实验档每轮读 diag `[portmap]` 行（K1 诊断行），mapped=<addr> 时以 `nc -u` 或抓包证实该地址可直达（一发探测即可）；`[portmap] absent` 时该轮按「映射腿缺席」口径判读（B+ 独立性不因此失效）。
4. 三态如实：任一行失败/回退如实入「非直连观察」节；禁补测替换（GC6/观测批判例）。
Interfaces：Consumes=K2/K3/K4、T5 指纹、realnet-verify.md 操作法；Produces=t6-matrix.md+证据目录。
验证期望：`grep -c "^|" t6-matrix.md` → ≥14（12 数据行+表头）；过线判定行恰一行（过/不过都写）；版本断言两行 PASS/FAIL 各有值+命令；**挂起②触发评估行恰一行**（temporal F5：不过线时评估「portmap 与 B+ 双双无效」是否成立——两腿各自有效性各一行证据，成立才写「挂起②触发候选（用户 <25% 决策点）」，不成立写「挂起②未触发+原因」）。

## 六、执行编排预分配表

coding-forge 路径免产（plan-drafting 六道之六：代码主导+git）。dispatch 边界按 caliber §动态组合 2b 现决；真机/视觉面任务（T1/T5/T6）执行席=caliber:coder（用户裁定：executor 无视觉能力）。**同形簇席位推导记录**（temporal F6）：T2-T4 同属 aerofold-core 新增/集成簇——席位统一=caliber:coder 连续派发（串行，GC10）；不合并任务（GC7 单 commit+各自验证门+T4 消费 T2/T3 腿产物），仅记录推导。

## 七、编织裁定节

信号: UI 信号 = 未命中（本 plan 无页面/组件/视觉还原实现动词；前端消费面仅 reason 串透传 diag，不涉 docs/designs/ 对拍）。无其他信号命中。

## 八、风险登记

| # | 触发条件 | 爆炸半径 | 可逆性 | 处置 |
|---|---|---|---|---|
| R1 | AX6E IGD 不响应/固件阉割 | 映射腿缺席 | 可逆（无残留） | 接受：B+ 独立覆盖；T1 发 3 记录判定 |
| R2 | 手机→PC 出站也被断（Redmi/MIUI 层） | B+ 无效 | 环境级 | portmap 腿覆盖；IGD 也死=真机矩阵如实记环境阻断+环境工位（沿观测批 Ruling-12 判例） |
| R3 | T1 归因指向 FPX 层产品 bug（decode failed 根因） | 超出本 plan 两方向范围 | 可逆 | 停报+登记 KI/新批，禁硬塞进 T2/T3 |
| R4 | dial-known 连接堆积 | 端口/内存占用 | 可逆 | K4 并发上限 2+超时；T3 断言钉住 |
| R5 | 进程 crash 后映射残留 | 路由器映射表脏 | 可逆（租约 1h 自清） | Drop best-effort delete；接受 TTL 自清 |
| R6 | 真机矩阵再不满 12 行 | 达标结论悬置 | — | GC6 判据先行+环境断言先行；缺口如实（观测批判例） |
| R7 | T1 定音结论翻转两方向设计 | T2/T3 返工 | 可逆（git） | T2/T3 brief 携 T1 归因为输入；翻转=复量升级裁定（铁律 6） |

## 九、技能消费裁定节（占位——工序 4 彩排后回写）

| 任务 | 建议 | 裁定 | 理由 |
|---|---|---|---|
| T1 | systematic-debugging（死点归因四阶段） | 采用（预绑定） | 归因表五类互斥判定与其复现→取证→单假设→归因同构；仅 Phase1-3 |
| T2 | research（协议/租约一手核实）+ tavily-search（crate 维护/许可证实时查） | 采用（预绑定） | 选型判断举证形态匹配；两者分工不重叠 |
| T3/T4 | code-review（diff 双轴审查） | 调整：审查席照 2b 链=caliber:code-reviewer（agent 席） | 彩排建议的 code-review skill 与引擎自带审查门职责重叠——审查门机制由 coding-forge 承载，skill 正文不注入；终审统一收口 |
| T5 | android-emulator:android-dev（安装/启动/断言/logcat） | 采用（预绑定，构建不接管） | 工具面覆盖取证通道；构建沿 runbook 防冲突 |
| T6 | verification-before-completion（Gate Function）+ android-dev（手机取证） | 采用（预绑定） | 三态宣称/禁补测替换正对 Gate Function；取证通道同上 |
| T1 | show-me | 弃用 | 彩排弃用表：正文自限会话解释非交付物，T1 产物=落盘归因表 |
| 全部 | homelab-vlan-segmentation / homelab-network-setup | 弃用 | 彩排弃用表：本批用既有真机拓扑，无搭建/规划动作 |

## 十、执行期勘误登记

（空——执行期勘误逐条追加于此，带日期与出处。）
