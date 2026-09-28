# tools/ 探针与判分工具资产（U-P-02 T5 登记，2026-09-28）

> 收录 tools/ 下全部七件工具的用途/用法/出处/注意点。用法行逐字取自各工具模块头注释与既往单元证据，改动工具时同步本页（[MODIFIED 日期]）。服务端 cmd/ 探针族（wsprobe/stunprobe）不在本页范围，见 docs/architecture/ 对应单页。

## m2probe（Go：tools/m2probe/cmd/m2probe）

- **用途**：U-M2-01 数据面探针客户端——对 WS 中继四模式探测：dl=收（测 ECS 出站，→/source）、ul=发（测入站，→/sink）、echo=往返健全性（→/echo）、idle=零数据挂机保活验证（→/echo，忽略 -max-mib）。
- **关键用法**：`m2probe -url wss://… -mode dl|ul|echo|idle [-max-mib N]`；逐窗独立建连（Q3），窗行恰在窗末输出；mbps=bytes×8÷window_sec÷1e6 保留 2 位。
- **出处**：U-M2-01（plan 2026-09-23-u-m2-01-ws-relay-smoke §3.2）。
- **注意**：无 diag/REST 鉴权面（token 由外部供给的场景用 relaypair/quicprobe）。

## m7 判分/快照对（shell：tools/m7/）

- **m7-judge.sh**：U-M2-07 T0 判分器——raw/ 四形态输入 → 逐轮一行判定；判据由调用方逐字参数化（R1-B5）；缺件标 MISSING 留痕不判分。七列表头 `| ROUND | exit(h/g) | promoted | fallback | bytes | close_code | 备注 |`（R3-PM3）。
- **m7-snapshot.sh**：U-M2-07 T0 指标快照器——抓 m2relay 私有 registry 127.0.0.1:9094 + server :8080/metrics 共 8 指标；运行位置=本地 Git Bash，内部 ssh 包裹抓取。
- **出处**：U-M2-07（plan 2026-09-25-u-m2-07-acceptance-matrix T0）；长期复用资产（T0 步骤 2 原注）。
- **NOTE（逐字收录，D-21）**：m7-judge 消费 relaypair 末行 JSON 时，close_code 失败行可为 `"NONE"`——判分器与人均不得将 NONE 视为畸形输入。

## pairprobe（Rust：tools/pairprobe）

- **用途**：双端 iroh 建连 + 路径归因（direct/relay/mixed/none）+ 吞吐窗口测量。
- **关键用法**：输出 JSONL——收端首行裸 node_id、每连接关闭一行 JSON、末行 summary；发端每窗一行+末行 summary。退出码：成功 0 / 连接失败 1 / 用法错 2。
- **出处**：U-M1-07（plan 2026-09-23-u-m1-07-probe-calibration §契约矩阵逐字实现）。
- **注意**：iroh 面随 R15 方向 A 弃用后为历史资产（KI-018 早期采样载体）。

## quicprobe（Rust：tools/quicprobe）

- **用途**：AeroFold QUIC 打洞 fast-path 探针。三场景：`selftest`（单进程内存 relay+本机 UDP 全链：FPX→race→QUIC→晋升→写读→杀 QUIC→回退）、`relay-candidates`（C-F ①：真实 rendezvous 取候选竞速，`--api <http://…> --session <SID> --token <JWT> --role host|guest`）、`--freeze-window-guest-write`（冻结窗口构造轮，guest 侧对称冻结验证）。
- **关键用法**：G3——`--token` Bearer JWT 禁入日志/输出。
- **出处**：U-M2-05 T4（plan 2026-09-25 §4 T4 逐字）；两扩展=U-M2-08 T3/T6（plan 2026-09-26 C-C/C-E/C-F）。
- **注意**：真链轮先例=t9-rc5（候选交换走真 API，QUIC=本机私网环回竞速；127.0.0.1 lan 候选被 Q6 幽灵过滤剔除=设计使然，用私网 IP）。

## relaypair（Rust：tools/relaypair）

- **用途**：relay 双腿配对拨号件（U-M2-08 T3，矩阵 C-D 逐字）——host 腿先 attach，成功后 guest 腿；host→guest 发 N 字节；末行单行 JSON 汇总。
- **关键用法**：`relaypair --url <ws(s)://host/m2relay/pair> --session <SID> --host-ticket <T> --guest-ticket <T> --bytes <N> [--report-url <http://…/api/v1>] [--token <JWT>] [--rest-session <ID>]`。
- **注意**：①`--report-url` 与 `--token` 成对在场才装配 host 腿 relay-usage 上报（C-D）；`--rest-session`（D-26 修正面）=上报用会话 id 覆盖（示例双前缀缺陷修正，D-27 裸源口径配套）；②末行 JSON 的 close_code 失败行可为 `"NONE"`（见 m7 NOTE）；③G3 红线：ticket/token 真值零输出，sid 只出前 8 位。退出码：0=成功 / 1=运行失败 / 2=用法错。
- **出处**：U-M2-08 T3 + D-26/D-27 修正（判分表 t9-usage-r3/t9-attach 三轮）。

## relayprobe（Rust：tools/relayprobe）

- **用途**：iroh 自定义中继建连 + QUIC 地址发现（QAD）反射探针。
- **关键用法**：stdout 契约=末行单行 JSON：成功 `{"ok":true,"relay_url":…,"version_negotiated":…,"relay_connected":true,"home_relay":…,"qad_observed_addrs":[…],"direct_addr_count":N,"elapsed_ms":N}` exit 0；失败 `{"ok":false,"error":"…"}` exit 1。
- **出处**：U-M1-07 plan §5；与 pairprobe 同为 iroh 历史资产。

## udppunch（Go 三件套：tools/udppunch/cmd/{udppunch,udppunch-server,portcheck}）

- **用途**：NAT 映射维度探测（M2 diag 模块 NAT 分类原型）——同一本地 UDP socket 向服务端主端口+对照端口交替发包，服务端比对两端口源 ip:port：同 ip:port=EIM（锥型，打洞可行）/同 IP 异 port=EDM（对称 NAT，基本不可行）/异 IP=IP 级端点依赖（任何打洞不可行）。判定在服务端侧完成；portcheck=NAT 映射维度探测客户端。
- **出处**：M2 早期原型（diag NAT 分类前身；生产分类面=server/cmd/stunprobe，U-M2-04 实证）。
- **注意**：历史原型资产，diag 产品面勿直接复用（走 stunprobe 口径）。
