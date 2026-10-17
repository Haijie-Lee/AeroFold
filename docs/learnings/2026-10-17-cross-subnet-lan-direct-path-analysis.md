# 2026-10-17 跨网段/二级 NAT 局域网直连路径分析

> 来源：用户提问「手机与电脑处于同一物理局域网但不同网段（电脑与 WiFi 路由器同网段 192.168.1.x，手机在路由器下级 NAT 的 192.168.2.x），为什么传输仍走服务器中继，能否优化为局域网直传」。本次为只读代码分析，未改码。
> 纪律：代码事实标 `[代码]`，网络拓扑推断标 `[拓扑]`；证据只引 file:line；不含 token/密钥/身份明文。
> 结论先行：当前产品默认根本没有直连腿（`strict_direct=false` = 纯中继）；严格直连是另一条独立路径，且手机端没有开关。即使双端强制 strict，二级 NAT 拓扑仍会被「候选缺手机外部地址 + 同公网 srflx 依赖 hairpin + 双向 ACK 单向可达」卡死。最小可行优化是 B（单向可达即建链）+ D（前置补丁），置信度约 65%。

## ① 拓扑前提

```
Internet
  │
WiFi 路由器（WAN=公网 IP，LAN=192.168.1.1/24）
  ├─ 电脑 192.168.1.x
  └─ 二级 NAT 路由器（WAN=192.168.1.y，LAN=192.168.2.1/24）
        └─ 手机 192.168.2.z
```

- 两个设备在同一物理局域网/同一 L2 路径上，但 IPv4 子网不同；广播域不跨二级路由器，mDNS/广播发现不会到达对端。**本产品没有 mDNS/广播发现**（未见发现逻辑；multicast 仅见于网卡枚举过滤/服务端校验，如 `crates/aerofold-checkup/src/ifaces.rs:42,77,114,234`）[代码]。
- 「理论上算局域网」只在“单播可达”意义下部分成立：
  - 手机 → 电脑 `192.168.1.x`：手机把包交给默认网关 `192.168.2.1`，二级路由器做源 NAT 后发到上游 LAN，电脑能看到源地址 `192.168.1.y:port`。**通常是通的** [拓扑]。
  - 电脑 → 手机 `192.168.2.z`：电脑按默认路由把包交给 WiFi 路由器；WiFi 路由器没有 `192.168.2.0/24` 的路由（二级 NAT 隐藏了该子网），包被丢弃或发往 WAN。**通常不通** [拓扑]。
- 当前代码里的 “LAN 直连”并不是局域网自动发现，而是**客户端自报一条路由出口 IP**（`lan` candidate）经服务器转发；详见 ②。

## ② 机制真相

### 2.1 默认路径：纯中继是预期行为

- `Settings` 的 `strict_direct` 默认 `false`（`client/src-tauri/core/src/settings.rs:71`；字段语义见 `:33-36`）[代码]。
- `send_engine::start_send` 在 `strict=false` 时只调 `connect_first_available(relay_urls, ticket)`，产物 `SendConn::Relay` 直接进 `run_send`（`client/src-tauri/core/src/send_engine.rs:488-496`）[代码]。
- `recv_answer::answer_start` 同样：非 strict 分支只连 relay（`client/src-tauri/core/src/recv_answer.rs:457-464`）[代码]。
- `connect_first_available` 只拨 `relay_urls`，不生成候选、不探测 STUN、不启动 punch（`client/src-tauri/core/src/send_engine.rs:634-685`；接收端同形复制在 `client/src-tauri/core/src/recv_answer.rs:327-349`）[代码]。
- `strict_direct::decide_connect` 在 `strict=false` 时直接返回 `Decision::Relay(relay)`，零探测/零上报（`client/src-tauri/core/src/strict_direct.rs:286-288`）[代码]。

**结论：同一局域网仍走中继，首先不是 NAT 打洞失败，而是默认路径没有直连尝试。** 这与 plan 的“默认（非严格）路径 = U-C-03 relay 链逐字零变更”一致（`docs/plans/2026-09-26-u-c-04-strict-direct-plan.md:8`）[代码/文档]。README 的“直连不可达自动降级、传输中周期重探直连并无损切回”（`README.md:8`）在当前产品数据面代码中未见；动态切换/回切是 U-C-04 的 C-7 非目标（`docs/plans/2026-09-26-u-c-04-strict-direct-plan.md:36`）[代码/文档]。

### 2.2 严格直连七步

`strict=true` 时，`run_strict` 执行（`client/src-tauri/core/src/strict_direct.rs:307-423`）[代码]：

1. 复用已有 relay 连接作**控制信道**；FPX 指纹交换也走它（`client/src-tauri/core/src/strict_direct.rs:371-382`）。strict 不是“无服务器”模式。
2. `UdpSocket::bind("0.0.0.0:0")`，生成本端候选：
   - `lan`：`lan_ip_via_connect()` 用 throwaway UDP connect 到首个 STUN 目标（或 8.8.8.8）取路由出口 IP，只取一个本机 IP，端口 = punch socket 实绑口（`client/src-tauri/core/src/strict_direct.rs:454-488`）。
   - `ipv4_srflx`：对 `stun_servers` 逐个发 Binding 请求，解析 XOR-MAPPED-ADDRESS（`client/src-tauri/core/src/strict_direct.rs:489-520`）。
3. `POST /api/v1/sessions/{id}/candidates`，带 `Idempotency-Key`（`client/src-tauri/core/src/strict_direct.rs:589-622`）。
4. 从 WS `connect.candidates` 入 pending/mpsc，drain 后过滤：`type=relay` 一律剔除、只保留 IPv4、只保留 `lan`/`ipv4_srflx`、去重（`client/src-tauri/core/src/strict_direct.rs:646-664`）。peers 为空时窗口内继续等增量，超时 `punch_timeout`（`:328-355`）。
5. `race` 3 s：每轮对全部 peer 各发 8 包（100 ms 间隔，轮间隔 500 ms）；收到 PUNCH 向**源地址**回 ACK；收到 echo 命中本端 nonce 的 ACK 即确认；确认后 300 ms 宽限继续回 ACK（`crates/aerofold-transport-quic/src/punch.rs:191-330`）。
6. FPX 39B 指纹经 relay 控制信道交换（`client/src-tauri/core/src/strict_direct.rs:364-382`）。
7. 在 race 赢下的同一 socket 上建 QUIC：host=发送端=server，guest=接收端=client；成功后 drop relay（`client/src-tauri/core/src/strict_direct.rs:384-422`）。

失败只有三码且**不回退数据面中继**：`udp_blocked` / `nat_symmetric_bilateral` / `punch_timeout`（`client/src-tauri/core/src/strict_direct.rs:160-165`）；FR-8.8/FR-10.9 语义见 `docs/AeroFold-需求规格与技术架构报告.html:1142-1143` 与 `:1352-1353`。

### 2.3 候选来源表

| 来源 | 是否存在 | 证据 |
|---|---|---|
| 本机路由出口 IP（单条 `lan`） | 有 | `client/src-tauri/core/src/strict_direct.rs:454-488` |
| 公网 STUN 反射地址（`ipv4_srflx`） | 有 | `client/src-tauri/core/src/strict_direct.rs:489-520` |
| 对端候选经 server REST/WS 交换 | 有 | `server/internal/httpapi/candidates.go:204-296`；`client/src/lib/api/ws.ts:305-311` |
| mDNS / 广播 / SSDP / Bonjour | **代码中未见** | 全仓检索未见发现逻辑 |
| 服务端观测源地址后注入候选 | **代码中未见** | `reportCandidates` 不把 `clientIP` 写入候选，只用于限流 |
| IPv6 候选生成 | **代码中未见** | `generate_candidates` 只产 lan/srflx；`filter_peers` 还主动剔 ipv6（`strict_direct.rs:646-664`） |
| TCP 打洞 | **代码中未见** | 只有 UDP `race`；`tcp_punch` 仅作为路径标签/服务端枚举存在 |
| 手动候选配置 | **代码中未见** | 设置里只有服务器地址，没有候选/端口配置 |

### 2.4 服务端角色

- offer 只下发 `relay_urls` 与 `stun_servers`，唯一来源 = `AEROFOLD_PUBLIC_ORIGIN`；STUN 默认 3478/3479 双口（`server/internal/relayoffer/service.go:57-79`、`server/compose.yaml:35`、`:42`）。客户端默认基址是公网 `https://203-0-113-10.sslip.io`（`client/src-tauri/core/src/commands.rs:1394`）。
- 候选由客户端自报；服务端做 shape/上限/幽灵过滤、存储，并在有新增时经 WS 推给对端（`server/internal/httpapi/candidates.go:204-296`、`:288-295`）。GET `/candidates` 可拉全量（`:377-388`），但生产 strict 链只消费 WS 推送，没有 GET 兜底。
- 过滤规则：`lan` 允许 RFC1918 私网；`ipv4_srflx`/`relay` 要求非私网/非环回/非链路本地（`server/internal/candidates/net.go:47-67`）。
- STUN 只把 UDP 源地址/端口编码进 XOR-MAPPED-ADDRESS 返回给请求者（`server/internal/stunobs/handler.go:24-37`），不把该地址告知对端。
- `m2relay` 是 WebSocket 双腿配对中继（`server/cmd/m2relay/main.go:1-12`、`server/internal/relay/hub.go:1-12`）；默认路径的数据面就是它。
- `PathController`（relay-first + 后台打洞 + 冻结晋升）已在 `crates/aerofold-transport-quic/src/controller.rs:1-25` 实现，但产品数据面**未接线**：全仓只在本 crate 测试与 `tools/quicprobe` 使用，`send_engine`/`recv_answer` 只引了它的 `PUNCH_WINDOW` 常量（`client/src-tauri/core/src/send_engine.rs:31`、`client/src-tauri/core/src/recv_answer.rs:31`）[代码]。

## ③ 跨网段失效链

> 环 0-6 按“先发生什么”排序；`[代码]` 为实读，`[拓扑]` 为二级 NAT/路由推断，需按 ⑤ 抓包实证。

### 环 0：默认无直连腿（最可能的主因）

- `strict_direct` 默认 `false`（`client/src-tauri/core/src/settings.rs:71`）；非严格分支只连 relay（`client/src-tauri/core/src/send_engine.rs:488-496`）。**同局域网不会触发任何发现/直连** [代码]。
- 因此即使 WiFi 路由器允许 PC↔手机单播，产品仍走服务器中继；这是当前实现的预期行为。

### 环 1：手机端没有 strict 开关

- 移动设置页明确：桌面“连接与路径”开关组（strictDirect/autostart）不迁移（`client/src/screens/MobileSettingsScreen.tsx:19-26`）；移动“更多”只到 `m-settings`（`client/src/screens/MobileMoreScreen.tsx:22-24`），而 `m-settings` 映射到 `MobileSettingsScreen`（`client/src/App.tsx:104-112`）[代码]。
- 收发两侧在各自设备读本地 `strict_direct`：发送 `client/src/App.tsx:271`，接收 `client/src/components/session/AwaitingConsentDialog.tsx:204` [代码]。
- 真弹窗只有“拒绝/接受”两条；接收弹窗里的“严格直连”按钮只在 `mockOpen` 演示态出现，点击走 `/__mock/consent`（`client/src/components/session/AwaitingConsentDialog.tsx:384-405`、`client/src/lib/api/rest.ts:324-331`）[代码]。
- 后果：PC 开 strict、手机不开时，PC 连接 relay 作控制信道并上报候选，但手机不生成/不上报候选；PC 在 `punch_window` 内等不到 peers → `punch_timeout`（`client/src-tauri/core/src/strict_direct.rs:328-355`）[代码]。

### 环 2：候选缺手机外部地址

- 手机生成 `lan=192.168.2.z`（`client/src-tauri/core/src/strict_direct.rs:454-488`）。PC 发往 `192.168.2.0/24` 的包按默认路由交给 WiFi 路由器；按本拓扑，WiFi 路由器没有到该子网的路由，包不通 [拓扑]。
- 手机在二级 NAT 后的外部地址是 `192.168.1.y:port`（二级路由 WAN 侧）。手机自己不知道它；服务端只看到 WiFi 路由器的公网 IP，也看不到它；服务端又只转发客户端自报条目（`server/internal/httpapi/candidates.go:204-296`），所以候选列表里没有这个地址 [代码 + 拓扑]。
- 唯一能知道它的是 PC：手机发 PUNCH 到 PC 的 `192.168.1.x` 时，PC 看到源地址就是 `192.168.1.y:port`。但 `punch.rs` 只用这个源地址回 ACK / 作为 `confirmed_addr`，**不会把它当新的 PUNCH 目标或候选回打**（`crates/aerofold-transport-quic/src/punch.rs:249-285`）[代码]。
- 反方向（手机 → PC 的 `192.168.1.x`）通常可通：二级路由对 LAN→上游 LAN 的包做源 NAT，PC 回包到二级路由 WAN 地址，二级路由按映射转回手机 [拓扑]。

### 环 3：同公网 srflx 依赖 hairpin

- STUN 是公网服务器（`server/internal/relayoffer/service.go:57-79`）；PC 与手机都从同一 WiFi 路由器出口上网时，两者的 `ipv4_srflx` 大概率是**同一公网 IP 的不同端口** [拓扑]。
- PC 向手机 `ipv4_srflx` 发包，需要 WiFi 路由器支持 hairpin/NAT loopback。代码没有 hairpin 检测、没有“同公网 IP”特判、没有失败后的替代候选（`client/src-tauri/core/src/strict_direct.rs:489-520`；`filter_peers` 只过滤不排序，`punch.rs` 对所有 peer 均匀发包）[代码]。
- 历史背景（不可直接外推）：RFC 5128 时代消费级 NAT hairpin 通过率不足 25%（`docs/learnings/2026-09-24-cgnat-domain-direct-path-research.md:63`）。

### 环 4：双向 ACK 在单向可达下卡死

- `race` 的确认条件是收到对端 ACK 且 echo 命中本端 nonce（`crates/aerofold-transport-quic/src/punch.rs:259-285`）；收到 PUNCH 只回 ACK，不会主动向源地址再发 PUNCH（`:249-256`）[代码]。
- 在“手机能到 PC、PC 不能到手机”的拓扑里：
  - 手机的 PUNCH 到达 PC → PC 回 ACK → 手机确认；
  - PC 的 PUNCH 到手机 `192.168.2.z` 不可达；到手机 srflx 若无 hairpin 也不可达 → 手机不会收到 PC 的 PUNCH，也就不会向 PC 回 ACK；
  - PC 等不到 ACK，3 s 后 `punch_timeout`（`client/src-tauri/core/src/strict_direct.rs:357-362`）[代码 + 拓扑]。
- 这是 U-M2-05 复盘“确认方早退半通”的拓扑放大版：协议要求**双向**确认，而二级 NAT 只给了**单向**可达。现有 300 ms 确认宽限只解决“对端最后几发 PUNCH 无人应答”（`crates/aerofold-transport-quic/src/punch.rs:81-85`），不解决“本端根本发不到对端”。

### 环 5：对称 NAT 判据可能在 race 前误杀

- `generate_candidates` 对两个 STUN observer 的映射做比较；只要 `mapped.len() >= 2 && 任意两个不同` 就 `return Err(nat_symmetric_bilateral)`（`client/src-tauri/core/src/strict_direct.rs:503-511`），发生在 `report_candidates` 与 `race` 之前 [代码]。
- 服务端 STUN 是同一公网 IP 的 3478/3479 两个**端口**（`server/compose.yaml:35`、`:42`）。二级 NAT 链里只要有一层是端口依赖映射（APDM/EDM），两个 observer 就会看到不同映射端口 → 直接报 `nat_symmetric_bilateral` [代码 + 拓扑]。
- 后果：**连 PC 的 `192.168.1.x` 这条可能可用的 LAN 候选都不会尝试**。判据是“本端两观测点不同”，代码却把它归为 `nat_symmetric_bilateral`，并没有测对端 NAT（`client/src-tauri/core/src/strict_direct.rs:160-165`）[代码]。

### 环 6：候选交换只有 WS 推送，没有 GET 兜底

- `run_strict` 入场 drain pending + 等通道增量，窗口 3 s；peers 空即 `punch_timeout`（`client/src-tauri/core/src/strict_direct.rs:328-355`）[代码]。
- 服务端只在 `added > 0` 时向对端 WS 推送；若对端 WS 恰好断线/重连，`Hub.Send` 返回 0，只记 warn，不重投（`server/internal/httpapi/candidates.go:288-295`）。生产 strict 链没有调用 GET `/candidates`；仓库内 GET 调用点另有 checkup、live_smoke、examples/e2e、aerofold-report（tools 消费）（`client/src-tauri/core/src/checkup.rs:416-427`、`client/src-tauri/tests/live_smoke.rs:497-520`、`client/src-tauri/examples/e2e.rs:750`、`crates/aerofold-report/src/lib.rs:107`）[代码]。

### 环境侧待排查（非代码结论）

- **Windows 防火墙/入站 UDP**：punch socket 绑定 `0.0.0.0:0` 后接收来自 `192.168.1.y` 的入站 UDP；没有放行规则就收不到 PUNCH。代码中没有防火墙处理。
- **手机默认路由**：`lan_ip_via_connect` 只按到 STUN 的公网路由选一个 IP（`client/src-tauri/core/src/strict_direct.rs:473-479`）。若 Android 默认网络是蜂窝而非 WiFi，手机会上报蜂窝侧 IP/srflx，连 `192.168.1.x` 的出站路径都不存在。
- **二级路由策略**：部分路由器会阻止“WAN 侧私网目的地址”或开启 AP 隔离，导致手机→PC 的 `192.168.1.x` 也不通。
- **macOS 本地网络权限**：strict 的 UDP 打洞需要本地网络授权；孤儿进程会 `EHOSTUNREACH`（`docs/learnings/2026-10-01-macos-local-network-orphan-gating.md`；`docs/runbooks/e2e-three-network-matrix.md:123`）。
- **自建 STUN 在局域网内的额外坑**：若 `AEROFOLD_PUBLIC_ORIGIN` 指向局域网服务器，STUN 看到的“反射地址”是私网，服务端 `Filter` 会把私网 `ipv4_srflx` 当幽灵剔除（`server/internal/candidates/net.go:56-63`），候选进一步减少。当前默认公网 ECS 不触发，但自建部署要查。

## ④ 优化选项 A-D 与推荐押注

### A. relay-first + 后台打洞 + 无损晋升

- **做什么**：把已存在但未接线的 `PathController`（`crates/aerofold-transport-quic/src/controller.rs:1-25`）接入 `send_engine`/`recv_answer`：默认先走 relay 数据面，同时后台对候选集 race；成功则冻结晋升 QUIC，失败/劣化留在 relay；候选交换从“仅 strict”改为“所有会话”。
- **动哪些文件**：`client/src-tauri/core/src/send_engine.rs`（连接构造 + `SendConn` 增 `PathController` 臂）、`client/src-tauri/core/src/recv_answer.rs`（同上）、`client/src-tauri/core/src/strict_direct.rs`（或抽公共候选/punch 编排，避免双实现）、`crates/aerofold-transport-quic/src/controller.rs`（若需导出/调整 `PathControllerOpts`）、`client/src-tauri/core/src/commands.rs` 与前端 settings（`strict` 从“开关”降为“策略”或移除）。
- **改动量估计**：约 300–600 LOC + 集成/回环测试，2–4 人日。
- **风险**：高。它是所有会话的数据面状态机；冻结晋升、双向计数、relay 句柄生命周期、回退语义都要重新验。`PathController` 只在 crate 测试与 `tools/quicprobe` 跑过，产品路径接线属于首次真集成。
- **预期收益**：解决“默认不试直连”的产品级问题；同网段/同子网用户无需知道 strict 开关即可直连；README 的直连叙事才成立。
- **对本拓扑**：单独不够。race 仍要求双向确认，候选生成仍只有 lan+srflx；没有 hairpin 或单向确认增强，最后仍会留在 relay。

### B. 单向可达即建链（prflx 观测源 + 超时后继续 QUIC）

- **做什么**：让 `race` 在窗口耗尽时不要丢掉已观察到的 tag 合法 PUNCH 源；`run_strict` 在“已看到对端 PUNCH 但没等到 ACK”时继续 FPX + QUIC：
  - host（server）侧：创建 QUIC server endpoint，等待对端拨入，不再要求自己先收到 ACK；
  - guest（client）侧：把观察到的 PUNCH 源作为拨号地址（或保留 `confirmed_addr`），向 host 发 QUIC Initial；
  - QUIC 握手本身验证回程；失败再按原三码报错。
- **动哪些文件**：`crates/aerofold-transport-quic/src/punch.rs`（记录 `observed_src`，超时返回 `Partial{ socket, observed }` 或新增 `RaceOutcome`；约 60–100 LOC）、`client/src-tauri/core/src/strict_direct.rs`（host/guest 的超时后续接 FPX+QUIC；约 40–80 LOC）、可选 `crates/aerofold-transport-quic/src/conn.rs`（server 侧 pin 加固；约 30 LOC）、对应单测/回环测试。
- **改动量估计**：约 150–250 LOC，1–2 人日。
- **风险**：中。半通/假通窗口变大；需要明确“什么算看到对端”（tag 合法、role 相反、源地址稳定）；host 接受 QUIC 的安全面要绑定观察源。当前 `endpoint_from_socket` 的 server 分支不消费 `expected_fp`（`crates/aerofold-transport-quic/src/conn.rs:86-88`），建议把 FPX 拿到的 `peer_fp` 用于服务端客户端证书 pin，或至少把接受范围绑定到观察到的 PUNCH 源。
- **预期收益**：直接命中本拓扑。二级 NAT 下，手机→PC 的 `192.168.1.x` 出站方向通常是通的；B 把这条单向通道变成双向 QUIC 会话，PC 不需要能路由到 `192.168.2.z`，也不需要 hairpin。反方向（手机作 host、PC 作 guest）同样成立：PC 观察到手机的 `192.168.1.y:port` 后主动拨入，二级路由的 NAT 映射会放行回程。
- **概念依据**：反向拨号/可达性不对称是标准模式（`docs/learnings/2026-09-24-cgnat-domain-direct-path-research.md:54-59`）；U-M2-05 已证明 QUIC 建立在打洞 socket 上、prflx 源学习是既有机制（`crates/aerofold-transport-quic/src/punch.rs:249-285`），B 只是把“学到源地址”从 ACK 目的地扩展成“可拨号目的地”。

### C. IPv6 直连候选

- **做什么**：枚举本机 IPv6 GUA（复用/扩展 `crates/aerofold-checkup/src/ifaces.rs:1-100` 的网卡枚举），生成 `type=ipv6` 候选，改造 punch socket/QUIC endpoint 支持 v6 或双栈，放开 `filter_peers` 的 v6 剔除（`client/src-tauri/core/src/strict_direct.rs:646-664`）。服务端已支持 `type=ipv6` 和 GUA 过滤（`server/internal/candidates/net.go:37-45`），客户端是缺口。
- **改动量估计**：约 200–400 LOC，3–5 人日（跨平台网卡枚举/双栈 socket/测试）。
- **风险**：中高。CPE IPv6 入站防火墙默认 Deny（SRS FR-8.13 IPv6 机会性条款，`docs/AeroFold-需求规格与技术架构报告.html:1168`）；二级路由未必路由 v6，可能拿不到 GUA 或没有前缀委派。
- **预期收益**：在“双端都有 GUA 且二级路由放行 v6”的环境里彻底绕开 v4 二级 NAT；但成功率取决于路由器，不是必然。
- **注意**：当前客户端不仅不生成 v6，`filter_peers` 还主动剔除 v6，所以即使服务端支持也永远用不上。

### D. 前置补丁三件（低成本止血）

1. **移动端 strict 开关**：在 `client/src/screens/MobileSettingsScreen.tsx` 暴露 `strict_direct`（或直接把直连尝试做成默认，见 A），否则 B 在当前手机 UI 上根本无法启用。
2. **候选 GET 兜底**：`run_strict` 在 peers 为空时，除等 WS 增量外再 `GET /api/v1/sessions/{id}/candidates` 一次（服务端已有端点，`server/internal/httpapi/candidates.go:377-388`），补 WS 推送丢失。
3. **放宽 port-only 对称判定**：`generate_candidates` 区分“地址不同”和“仅端口不同”：仅端口不同时不要直接 `nat_symmetric_bilateral`，至少让 LAN 候选继续进 race；或把该错误降级为“srflx 不可信”仍尝试 lan。

- **动哪些文件**：`client/src/screens/MobileSettingsScreen.tsx`（约 20 行）、`client/src-tauri/core/src/strict_direct.rs`（约 30–50 行）。
- **改动量估计**：约 0.5 人日。
- **风险**：低。
- **收益**：让 strict 在手机上可启用；避免 WS 丢帧导致 `punch_timeout`；避免“端口依赖 NAT”误杀 LAN 候选。它本身不解决单向可达，但它是 B 能跑起来的前提。

### 推荐押注

**押 B + D，不押 C 作为首选；A 是产品正确形态，但单独不解决本拓扑。置信度约 65%。**

理由：
- 二级 NAT 下，**手机→上游 LAN 的出站方向是拓扑中唯一必然存在的方向**（手机要上网就必须能出站）；PC 的 `192.168.1.x` 正在这个上游 LAN 里。B 把这条单向可达变成双向 QUIC（guest 拨观察到的主机源地址，host 接受；QUIC 握手验证回程），不需要 hairpin，也不需要 PC 路由到 `192.168.2.z`。
- 当前 `punch.rs` 已具备 prflx 源学习，只是把它用在 ACK/`confirmed_addr`，没有用于“超时后继续建链”；改动面小，收益直接。
- D 是入口：不改移动端或默认策略，B 在生产 UI 上不会被执行；不改 port-only 对称判定，B 可能在 race 前就被 `nat_symmetric_bilateral` 拦掉。
- 不押 C 作为首选的缘由：C 的成功依赖双端 GUA + 二级路由 v6 转发 + CPE 防火墙放行，变量比 B 多；C 适合作为并行机会项，而不是本拓扑的第一注。

## ⑤ 证伪步骤（PC punch 端口抓包五发定音）

> 前提：双端都能开启 strict（手机端需 D-1 补丁或手改设置文件）；PC 需临时打印 punch socket 的 `local_addr` 端口（当前 `strict_direct` 未暴露该端口，需加一行 diag 日志，且不写 token/身份明文）。UDP 抓包看 `AFP1`；`AFFP1` 是 FPX 指纹帧 magic，走 relay 控制信道（`crates/aerofold-transport-quic/src/controller.rs:66-69`、`client/src-tauri/core/src/strict_direct.rs:371-382`），UDP 抓包面不会出现，需在 relay 控制信道侧（日志/解密面）核对。

1. **发 0（前置锚）**：确认双端 `strict=true`、同一 session/sid，PC 记录 punch socket 端口与开始时间。若 PC 侧是 `strict=false`，直接停在环 0，不必抓包。
2. **发 1（单向通道是否存在）**：在 PC 上对 punch 端口抓 UDP。看是否出现来自 `192.168.1.y:port`（二级路由 WAN 地址）的 `AFP1` PUNCH。
   - 看不到：手机→PC 的 `192.168.1.x` 出站方向也不通（手机默认路由走蜂窝、二级路由阻止私网目的、Windows 防火墙等）。**B 前提不成立**，转 C（IPv6）或改网络拓扑。
   - 看到：进入发 2。
3. **发 2（双向确认缺口）**：看 PC 是否向该源回 `AFP1` ACK（37B），以及手机侧是否收到该 ACK 并停止 PUNCH。若手机已经确认、PC 仍在 3 s 后 `punch_timeout`，说明缺口正是“PC 收不到手机回发的 ACK”，**B 的靶点成立**。
4. **发 3（B 后的 QUIC 路径）**：实现 B 后重复发 1-2。看 PC 的 host QUIC accept / 手机 guest QUIC connect 是否在 `HANDSHAKE_WINDOW` 内完成。
   - 完成：本拓扑直连成立，记录路径类型与字节。
   - 失败：查回程包是否到达手机（二级 NAT 映射/防火墙）、服务端 pin 是否误拒、QUIC 端口是否被中间设备过滤。此时 B 不足，需进一步抓包定位。
5. **发 4（错误码/对照分流）**：
   - strict 直接报 `nat_symmetric_bilateral`：B 根本没跑到 race，先做 D-3（放宽 port-only 判定）或换 STUN 观测点。
   - PC 打手机 srflx 能通（hairpin 可用）：双方 strict 本来就能直连，问题只剩“默认不直连/手机无开关”，做 A 或 D-1，不是 B。
   - 把二级路由改成 AP/桥接模式让手机拿 `192.168.1.x`，若仍走中继：说明 strict 没开在双方或候选交换没发生（回到环 0/1），不是 NAT 打洞问题。

**取证留痕建议**：记录双端错误码、punch 端口、抓包时间窗、PUNCH/ACK 源地址、FPX/QUIC 是否出现；不记录 ticket/sid 全文、token、密钥或身份明文（G4）。
