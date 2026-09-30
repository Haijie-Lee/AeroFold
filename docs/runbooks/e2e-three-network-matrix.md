# e2e 三网矩阵操作手册（U-R-04 用户人工换网档）

真链 e2e 三档矩阵（企业宽带 / 蜂窝热点 / macmini 自环）+ MVP §8.3 #1/2/5/6/12/23 映射的人工操作手册。
执行体 = 无头 e2e 件 `client/src-tauri/examples/e2e.rs`（commit `57a6b00`）；本手册全部命令与预期输出逐字对齐该实现，行为以实现为准。

- 依据：plan `docs/plans/2026-09-27-u-r-04-e2e-matrix-plan.md` §4 C-4；传输语义 `docs/architecture/wire-contract-transfer.md`；网络过滤现象 `docs/known-issues.md` KI-018b。
- 版本锚：分支 `2026-09-27-u-r-04-e2e-matrix`；两侧设备必须构建自**同一 commit**（§1.5 核对）。
- 纪律：真链结果三态 `ok / error / blocked-env` 如实记录，禁美化；`blocked-env` 是有效采样数据，不是操作失败。

## 0. 命令面速查（以 examples/e2e.rs parse_args 为准）

```
e2e loop     --out DIR [--size-mib N]
e2e selfloop --out DIR [--mode relay|strict] [--size-mib N] [--server URL]
e2e sender <PATH...> --key KEY [--mode relay|strict] [--server URL]       # sender（文件=位置参数）
e2e receiver --out DIR [--key-ttl-min N] [--mode relay|strict] [--session-id ID] [--server URL]
```

默认值：`--mode relay`；`--size-mib 8`（仅 loop/selfloop 有效）；`--key-ttl-min 10`（有效范围 1–60，服务端钳制 60–3600 秒）。
服务器参数序：`--server` > env `AEROFOLD_SERVER_URL` > 默认 `https://203-0-113-10.sslip.io`。
退出码：`0`=ok，`1`=error，`2`=blocked-env（用法错/未知子命令亦为 2）。
终报 = stdout 单行 JSON：`{"result":"ok|error|blocked-env","mode":"relay|strict|loop|cross","files":N,"bytes_total":N,"retransmit_bytes":N,"duration_millis":N,"mbps":N,"errors":["错误码/变体名"]}`。`retransmit_bytes` = 接收 `bytes_total`（引擎含再确认口径）超出期望字节的差额即重传字节，恒在字段；仅 loop/selfloop 断言路径计值，cross 腿与参数失败等非断言路径恒 0。

**三条实现级陷阱（读再跑）**：

1. **sender 的文件是位置参数，没有 `--files` 旗标**。解析器（e2e.rs `parse_args`）无 `--files` 分支，把 `--files` 字面量当旗标传入会把它当文件名，启动后立即以 `errors:["Io"]` 失败。正确形态：`e2e sender a.bin b.bin --key KEY`。
2. **sender 不接受 `--size-mib`**。5GB 级投递直接给真实文件路径（见 §4 #2）。
3. **`--session-id` 旗标当前无可用场景**（见 §3.3 结构限制）：e2e 件每次进程启动注册全新设备身份，而会话仅当事双方可见——传旧 session_id 只会落入 404 轮询直至 `CROSS_HANDSHAKE_TIMEOUT`。交接一律走 §3.2 的 stdin 粘贴形态。

## 1. 前置就位检查

### 1.1 ECS server 探活（两端各自跑一次）

```bash
curl -sS -o /dev/null -w "%{http_code}\n" https://203-0-113-10.sslip.io/api/v1/health
```

预期：`200`。非 200/连不上 → 服务端面问题，先查 `docs/runbooks/ecs-environment.md`，不必继续。

### 1.2 ECS STUN 探测（可选——仅 strict 档需要；relay 档不依赖）

需 Go 环境与仓库检出，在仓库根：

```bash
cd server && go run ./cmd/stunprobe -host 203.0.113.10 -ports 3478,3479 -scenario classify
```

预期 5 行 `NAME=value`（NAT_TYPE/MAPPING/FILTERING/ALLOCATION/DETAIL）；参考实证（2026-09-25 企业宽带）：`NAT_TYPE=NAT2`（stable / non_port_dependent / parity_preserved）。逐口 timeout = 本网 UDP 3478/3479 出不去，strict 档预期失败，relay 档不受影响。无 Go 环境可跳过本项。

### 1.3 Win 机就位（企业宽带 / 蜂窝热点，跑 sender 或 receiver 均可）

```bash
cd F:/workspaces/AeroFold
git branch --show-current        # 预期 2026-09-27-u-r-04-e2e-matrix
cd client/src-tauri
cargo build --release --example e2e
E2E="F:/workspaces/AeroFold/client/src-tauri/target/release/examples/e2e.exe"
"$E2E" loop --out F:/aero-e2e/loop-out     # 不涉网回环自检
```

loop 预期：stderr 一行 `[e2e] loop session_id=… size=8388608B`，stdout `{"result":"ok","mode":"loop","files":1,"bytes_total":8388608,…,"errors":[]}`，exit 0（T0 实测样例：`duration_millis:2841, mbps:22.5`）。不 ok → 本机构建/引擎面问题，先修再跨网。

### 1.4 macmini 就位（家宽）

```bash
ssh developer@192.168.5.21
cd ~/AeroFold && git fetch && git checkout 2026-09-27-u-r-04-e2e-matrix && git pull
cd ~/AeroFold/client && npm ci && npm run build      # dist/ 被 gitignore，generate_context! 编译期必需
cd ~/AeroFold/client/src-tauri && cargo build --release --example e2e
E2E=~/AeroFold/client/src-tauri/target/release/examples/e2e
"$E2E" loop --out ~/aerofold-e2e-loop
```

loop 判定同 §1.3。

### 1.5 版本核对（两端各跑）

```bash
git -C <仓库根> rev-parse --short HEAD     # 两侧输出必须一致（≥ 57a6b00）
```

## 2. 三档矩阵

| 档 | 发送端（host 腿） | 接收端（guest 腿） | 主证目标 | 当前已知预期 |
|---|---|---|---|---|
| A | Win @ 企业宽带 | macmini @ 家宽 | 跨网 e2e 送达（§8.3 #1） | Win 侧受 KI-018b 过滤，**预期 sender 侧 blocked-env**（采样史 5 次同形）；通过即主证 |
| B | Win @ 手机蜂窝热点 | macmini @ 家宽 | 真跨 ISP 送达（§8.3 #1 双证） | 蜂窝待采样（KI-018 时代 iroh 流死亡；KI-018b ClientHello 口径下未重采）——ok/blocked-env 皆有效证据 |
| C | macmini 自环（同机双身份） | 同左（同网对照） | 服务端+引擎链自洽对照 | macmini 家宽 rustls 面未采样（plan R-2）——两态皆有效 |

### 档 A 表（企业宽带 Win ↔ 家宽 macmini）

| 端 | 角色/网络 | 命令（小文件主证形态） | 预期 result |
|---|---|---|---|
| Win | sender / 企业宽带 | `"$E2E" sender F:/aero-e2e/32mib.bin --key XXXX-XXXX` | 预期 `blocked-env`（KI-018b）；`ok` = 过滤演化/换网生效，即 #1 主证 |
| macmini | receiver / 家宽 | `"$E2E" receiver --out ~/aerofold-e2e-out` | `ok`（对端 blocked-env 时本端停在等 pair，600s 超时 `CROSS_HANDSHAKE_TIMEOUT`） |

### 档 B 表（蜂窝热点 Win ↔ 家宽 macmini）

| 端 | 角色/网络 | 命令 | 预期 result |
|---|---|---|---|
| Win | sender / 手机热点 | `"$E2E" sender F:/aero-e2e/32mib.bin --key XXXX-XXXX` | 待采样；`ok` + 对端 `ok` = 真跨 ISP 主证 |
| macmini | receiver / 家宽 | `"$E2E" receiver --out ~/aerofold-e2e-out` | `ok` |

### 档 C 表（macmini 自环，同网对照）

| 端 | 角色/网络 | 命令 | 预期 result |
|---|---|---|---|
| macmini | 双身份自环 / 家宽 | `"$E2E" selfloop --mode relay --size-mib 64 --out ~/aerofold-e2e-out` | `ok` = 服务端信令+relay+引擎全链通（不证跨网） |
| macmini | 同上（strict 直连档） | `"$E2E" selfloop --mode strict --size-mib 16 --out ~/aerofold-e2e-out2` | 同机 punch NAT hairpin 可能不通（plan R-3 预期）——失败如实记，`punch_timeout` 形态 |

小文件制备（随机内容，伪随机块压去重/压缩面，两端同法）：

```bash
mkdir -p F:/aero-e2e && head -c 33554432 /dev/urandom > F:/aero-e2e/32mib.bin   # 32 MiB
```

## 3. 跨机操作时序（档 A/B 通用）

> 时序契约：receiver 先起 → stderr 一次性出示 temp key → **人工带外**传 key（口头/IM 均可）→ sender 起（`--key` 收 key，打印全值 session_id）→ 抄回 receiver（stdin 粘贴）→ 两侧各出一份终报。
> key 时效：receiver 启动即建 key，默认 ttl 10 分钟（`--key-ttl-min` 最大 60）——带外交接与 sender 启动须在窗口内完成，超时后 pair 报 403 `KEY_EXPIRED`。
> receiver 的 stdin 必须是交互终端（ssh 直连终端/本机终端均可；重定向 stdin 会在读 session_id 处 EOF → `VALIDATION_FAILED`）。
> 脚本化交接形态（2026-10-01 LAN-01 实证）：mac/Linux 侧 = keeper+fifo（`mkfifo` + `( sleep 99999 > fifo ) &` + `receiver < fifo`，注入 `printf '%s\n' "$SID" > fifo`）；**Win（Git Bash/MSYS）侧 fifo open-for-read 不阻塞、无写端即 EOF——禁用 fifo，用 `tail -n +1 -f 持久文件 \| receiver`，注入 = 追加写文件**。
> **mac 腿执行纪律（macOS 15 本地网络隐私）**：e2e（及任何需访问 LAN 的无签名进程）**禁 nohup/setsid 孤儿化**——孤儿进程重挂 launchd 后丢失登录会话的本地网络授予，`sendto(LAN)` 即 `EHOSTUNREACH (os error 65)`（公网/入向/loopback 不受影响，极具迷惑性）。必须保持进程树在存活会话内：经 ssh 跑就把该腿放 ssh 前台、连接保持到进程退出。症状签名与对拍实验见 learnings 2026-10-01-macos-local-network-orphan-gating。
> **代理 TUN/假 IP 审计（strict 轮前置）**：mac 侧 mihomo TUN（utun + dns-hijack + 分段路由）会把 STUN 域名解析到 fake-ip（198.18.x）并使路由选路探针落 utun 接口 → 引擎上报的 lan 候选 = 隧道地址（对端不可路由，punch 必败）。strict 轮前查：`route get <stun 地址>` 应落物理网卡、DNS 解析应为真实 IP、`netstat -rn -f inet \| grep -c utun` 应为 0；不符则 hosts 钉真实 IP + `PATCH /configs {"tun":{"enable":false}}`（unix socket，测后按原值恢复）。Win 侧同查代理 TUN 适配器（实测 cfw-tap 在位不影响 UDP 选路，但须先验证）。

### 3.1 标准时序（stdin 粘贴形态——当前唯一走得通的交接面）

**步 1｜receiver 侧起进程**（macmini，家宽）：

```bash
"$E2E" receiver --out ~/aerofold-e2e-out
```

预期 stderr 逐行（G4：key 以 `XXXX-XXXX` 示意，**实形为 8 位 Crockford 串、无横线**（如 `FNH05WYR`）；sid 截 8 位）：

```
[e2e] server=https://203-0-113-10.sslip.io mode=relay
[e2e] receiver online device_id=1a2b3c4d…
[e2e] RECEIVE_KEY（一次性出示，请带外交给 sender）: XXXX-XXXX
[e2e] 等待输入 sender 打印的 SESSION_ID（粘贴后回车）...
```

判定：走到「等待输入」行 = receiver 就位并挂起等交接。**保持该终端不动**。
若在 `online` 行前即出终报且 `result:"blocked-env"` → 本网被过滤（§5.2），换网或登记。

**步 2｜key 带外传给 sender 侧**：把 `RECEIVE_KEY:` 后的整串抄给 sender 侧操作者（IM/口头均可）。receiver 不关。

**步 3｜sender 侧起进程**（Win，企业宽带；文件 1–9 个，位置参数）：

```bash
"$E2E" sender F:/aero-e2e/32mib.bin --key XXXX-XXXX
```

预期 stderr 逐行：

```
[e2e] server=https://203-0-113-10.sslip.io files=1 mode=relay
[e2e] sender online device_id=5e6f7a8b…
[e2e] pair pending session_id=9f8e7d6c
[e2e] SESSION_ID=<全值>（全值，粘贴给 receiver——人工配对交接面；实形为 `sess_`+22 字符 NanoID，如 `sess_eHoY666qCoUtgIuaxXx9cQ`）
[e2e] files=1 bytes_total=33554432
```

判定：出现 `SESSION_ID=` 行即 pair 成立（该行是全值，人工交接唯一放行出口；其余日志 sid 只出现前 8 位）。

**步 4｜session_id 抄回 receiver**：把 `SESSION_ID=` 后的全值粘贴到步 1 的 receiver 终端，回车。receiver 继续输出：

```
[e2e] session_id=9f8e7d6c
```

（静默轮询至会话可见 → 自动 accept → 复核 key 消费 → 建连；无中间输出，属正常。）

**步 5｜等两侧终报**。sender 在等 accept（最长 120s）；accept 后两侧各取 relay-offer 建连（receiver 先挂等，sender 后连；建连失败自动重试 3–5 次，stderr 可见 `relay connect attempt N failed: <码>`）→ 传输 → 各自 stdout 单行终报。

receiver 终报样例（ok）：

```
{"result":"ok","mode":"cross","files":1,"bytes_total":33554432,"duration_millis":9120,"mbps":28.1,"errors":[]}
```

sender 终报样例（ok）：

```
{"result":"ok","mode":"cross","files":1,"bytes_total":33554432,"duration_millis":9030,"mbps":28.3,"errors":[]}
```

**判定**：两侧 `result:"ok"`，且 `files` 一致、sender `bytes_total`（bytes_confirmed 口径）= receiver `bytes_total` = 源文件字节和。接收产物位于 `--out` 下的会话目录：`~/aerofold-e2e-out/<session_id>/32mib.bin`（另有一个 `recv.db` 位图库，属正常产物）。完整性 = 引擎在 VERIFY 帧内建整文件 BLAKE3 复算，终报 ok 即含校验通过。

**步 6｜收尾**：两侧进程终报后自行退出；temp 身份目录（`%TEMP%/aerofold-e2e-id-*`、`$TMPDIR/aerofold-e2e-id-*`）与发送侧镜像缓存为一次性残留，可随手清理（§5.3 CacheLowSpace 行）。

### 3.2 传输进度观测面

e2e 件传输中无进度输出（事件面收进内存 sink）。进度唯一观测面 = 接收侧会话目录里的 `.part` 文件尺寸增长（每 8 MiB 分片写透）：

```bash
ls -l ~/aerofold-e2e-out/*/        # macmini；Win 同理 dir 会话目录
```

`.part` 转正（rename 成最终文件名）发生在该文件 VERIFY ok 后。

### 3.3 中断 / kill 后的真实行为与可执行恢复

**引擎面（真实存在）**：发送侧镜像缓存 + `state.json`（`%TEMP%/aerofold-e2e-mirror-cache/<session_id>/`；可用 env `AEROFOLD_IDENTITY_DIR` 挪根），接收侧 `.part` + SQLite 位图（`<out>/<session_id>/`），全部按 session_id 落盘，引擎支持同 session_id 重入续传（wire-contract-transfer.md C-9/C-10/C-11：「重连 = 调用方以同 session_id 重新 run_send」）。

**信令面（当前 e2e 件的结构限制——同会话重入不可达）**，三条实现证据：

1. e2e 件每次进程启动都注册**全新设备身份**（`temp_id_dir` = temp 目录 + 纳秒时间戳，e2e.rs）；
2. temp key **一次性**：accept 即消耗；已用 key 再走 pair/prepare → 409 `KEY_ALREADY_USED`（server/internal/httpapi/pair.go:388-405）；
3. 会话仅当事双方可见，非当事方 `GET /sessions/{id}` → 404（server/internal/httpapi/sessions.go:181-192）。

因此「同 session_id 重跑」在当前 e2e 件上的实际行为：receiver 重跑（新身份）轮询旧会话 404 至 600s 超时 → `CROSS_HANDSHAKE_TIMEOUT`；sender 重跑（同 key）→ pair/prepare 409 `KEY_ALREADY_USED`。若未来 e2e 件补身份持久化/会话重入通道，此处应升级为「`--session-id` 同值重跑 = 位图续传」的真续传手册（本节即占位）。

**中断操作命令**（平台逐字）：

| 动作 | Win | macmini |
|---|---|---|
| 常规中断（Ctrl-C） | 终端 `Ctrl+C`（进程即死，**本侧无终报**） | 同左 |
| 强杀（模拟断电/kill） | `taskkill /F /IM e2e.exe`（或 `/PID <pid>`） | `kill -9 <pid>` / `pkill -9 e2e` |

**对侧表现时间线**（用于判定哪侧先死）：

- sender 先死 → receiver 的连接随之闭合，秒级出 `error` 终报（`Io`/`Protocol`/`Timeout`）。
- receiver 先死 → sender 的在途分片进入重试：ack 超时 10s + 退避 1/2/4/8/16/30/30/30 秒、至多 8 次（C-8），最迟约 2 分钟后 `RetriesExhausted` 终报退出。

**可执行恢复 = 完整重跑**（新 key → 新 session；证明送达与 BLAKE3 终局一致，**不构成**字节级续传证据）：

```bash
# ① receiver 侧重起（出新 key）
"$E2E" receiver --out ~/aerofold-e2e-out
# ② sender 侧同文件重跑，--key 换成 ① 新出的 key
"$E2E" sender F:/aero-e2e/32mib.bin --key <新KEY>
# ③ 新 SESSION_ID 粘回 ① 的 stdin，等两侧终报（同 §3.1 步 4-5）
```

中断现场处置：旧会话在接收侧 `<out>/<旧session>/` 残留 `.part`+`recv.db`、发送侧镜像缓存残留分片——留作中断证据（§4 各项要用）或整目录删除。

## 4. §8.3 六项映射

> 判定口径：终报 `result` 三态 + `errors`；「BLAKE3 对齐」由引擎 VERIFY 帧内建复算承载，终报 ok 即含校验通过。留痕格式见 §6。

### #1 跨运营商端到端投递

- **操作**：档 A 跑一轮、档 B 跑一轮（§3.1 全时序）。
- **判定**：该档双侧终报 `result:"ok"` 且 `files` 一致、两侧 `bytes_total` 对上源文件字节。
- **留痕**：双侧终报 JSON 原文 + 档位 + 两端网络名（§6）。blocked-env 形态照登（KI-018b 采样）。

### #2 大文件 5GB+中断 60s+恢复+BLAKE3 对齐

- **操作**：
  1. 制备 ≥5 GiB 随机文件（=5368709120 字节；sender 无 `--size-mib`，投真实文件）：`head -c 5368709120 /dev/urandom > F:/aero-e2e/5gib.bin`。磁盘需求：sender 侧源文件+镜像缓存 ≥10 GiB，receiver 侧 ≥5 GiB。
  2. 档 A 按 §3.1 用该文件起传（建议 `--key-ttl-min 60` 拉长交接窗）。
  3. 传输中段（§3.2 观测 `.part` 约半程）将 **receiver 侧断网 60 秒**（关 Wi-Fi/拔网线），**两侧进程都不动**，60s 后恢复网络。
- **时长预估**（5120 MiB = 40960 Mib，`mbps` 口径 Mibit/s）：10 Mbps ≈ 68 分钟；20 ≈ 34；50 ≈ 14；100 ≈ 7。另计镜像缓存写盘开销。
- **判定**：分片级重试预算（C-8）可吸收 60s 断网——ack 超时按档分口径：relay 腿/跨机 strict=90s（KI-021 放宽，静死上限 ~9×90s+121s≈15 分钟）；loop/selfloop strict=10s（退避序列累计 121s/分片，最迟约 2 分钟）——若底层连接熬过静默窗，传输自动续行，双侧终报 `ok` 且 `bytes_total`=5368709120 → **#2 通过**。若任一侧终报 `error`（`Timeout`/`RetriesExhausted`/`Io`/`Closed`）= 断网超出路径存活窗，属有效采样：照登，随后按 §3.3 完整重跑验证终局一致性（此重跑不计作 #2 续传证据）。
- **留痕**：断网前后时间戳 + `.part` 半程尺寸 + 双侧终报原文。

### #5 接收端离线 3 分钟恢复不重传

- **操作**：档 A 传输中段 receiver Ctrl-C → 计时 3 分钟（期间 sender 以 `RetriesExhausted` 自退的时限按档分口径：relay 腿/跨机 strict=ack 90s（KI-021），静死上限 ~9×90s+121s≈15 分钟，3 分钟窗内通常仍在途不退；loop/selfloop strict=10s，最迟约 2 分钟自退）→ receiver 重起、按 §3.3 完整重跑。
- **可观测面（如实）**：已确认分片的落盘证据 = 中断现场 `<out>/<旧session>/recv.db`（SQLite 位图，已写盘确认分片计数在库，可离线 sqlite3 审计）；**「恢复后已确认分片不重传」当前不可观测**——完整重跑是新 session（全量重传），且发送侧重试事件收进内存 sink 无日志。
- **判定**：本次可证子项 = 重跑后双侧终报 `ok` 且 `bytes_total` 对上；零重传子项 = **结构不可达**（同会话重入被 §3.3 三条挡死），如实登记，不伪证。
- **留痕**：中断时刻 + `recv.db` 审计输出（可选）+ 重跑双侧终报原文。

### #6 断电一致性（.part）

- **操作**：档 A 传输中段 receiver `kill -9`（Win `taskkill /F /IM e2e.exe`；mac `kill -9 <pid>`）→ 保留现场（`<out>/<旧session>/f*.part` + `recv.db`）→ 按 §3.3 完整重跑。
- **恢复链说明**：实现的崩溃恢复权威 = SQLite 位图（落盘序 `.part flush → 位图 commit → ACK`，`synchronous=FULL`；恢复时以对端 BITMAP 为跳过集唯一权威，wire-contract-transfer.md C-5/C-10），终局一致性 = VERIFY 帧整文件 BLAKE3。SRS 原文的「分片短哈希校验 .part」对应实现即此位图链。
- **判定**：重跑双侧终报 `ok`，且**新**会话目录内最终文件齐全、无 `.part` 残留（`ls ~/aerofold-e2e-out/<新session>/`）；旧会话目录的 `.part` 属中断现场证据（留或删，不计入本判定）。断电后仅重传损坏区段的端到端演示 = 结构不可达（同 §3.3），如实登记。
- **留痕**：kill 时刻 + 旧会话目录清单（`ls -l` 输出）+ 重跑双侧终报原文。

### #12 kill 进程会话恢复

- **操作**：档 A 传输中段 sender `kill`（命令同 #6 表）→ receiver 秒级出 `error` 终报 → 发送侧现场审计：镜像缓存 `%TEMP%/aerofold-e2e-mirror-cache/<session>/`（分片 bin + `state.json`，`files[].acked` = 已确认分片索引，state.json 为原子写持久态）→ 按 §3.3 完整重跑。
- **判定**：本次可证子项 = kill 后镜像缓存/state.json 留存（引擎续传态的持久化证据）+ 重跑后 **receiver 侧终报 `ok`** 且字节数对上；「重启后自动恢复未完成会话」端到端 = 结构不可达（§3.3；产品壳面恢复属 UI 运行时人工档，不在本 e2e 件范围）。
- **留痕**：kill 时刻 + `state.json` 摘录（acked 计数）+ 重跑 receiver 终报原文。

### #23 附录索引（中断续传的路径无关性）

- **归宿**：本 runbook §6 即交付证据入口；#23 的「中断前后链路类型不同仍续传」依赖同会话重入 = 与 #5 同根结构不可达（§3.3），如实登记。当前可证面 = 档 B/C 等多路径送达本体（#1 判定承载）。
- **留痕**：各档记录按 §6 归档于 `.campaign/evidence/recv/r04-e2e-matrix.md`；blocked-env 采样追加 `docs/known-issues.md` KI-018b 序列。

## 5. 失败分流

### 5.1 三态与退出码

| result | exit | 含义 | 流向 |
|---|---|---|---|
| `ok` | 0 | 全链通过 | §6 留痕 |
| `error` | 1 | 协议/参数/引擎/服务端明确失败 | §5.3 码表处置后重跑 |
| `blocked-env` | 2 | register/auth/pair 阶段网络层失败形状（connect refused / tls handshake / timeout 家族） | §5.2 KI-018b 登记 |

### 5.2 blocked-env 现形与 KI-018b 登记

现形特征（与 U-R-04 采样#5 实测同形）：启动后亚秒级（<1s）出终报，`{"result":"blocked-env",…,"errors":[…]}`，exit 2。机理 = 本网对 rustls TLS ClientHello 指纹的行为级过滤（KI-018b：与协议流类型无关，控制面+数据面全断）。
处置：换网重跑（这正是本矩阵的目的）；本结果按 §6 登记 KI-018b 采样序列，**不是无效数据**。

### 5.3 错误码表（errors[] 可能出现的码 → 含义 → 处置）

| 码 | 出现面 | 含义 | 处置 |
|---|---|---|---|
| `PRESENCE_OFFLINE` | blocked-env | 注册成但 presence 30s 不在线（WS 面被滤） | §5.2 登记，换网 |
| `INTERNAL_ERROR`（伴 blocked-env） | register 阶段 | 连接层即断的过滤形态（采样#5 同形） | §5.2 |
| `VALIDATION_FAILED` | 启动即出，duration 0 | 参数缺失/非法：`--out` 缺、`--mode` 非 relay/strict、`--key` 空、文件数 0 或 >9、stdin 空粘贴 | 对照 §0 修正命令 |
| `KEY_INVALID` / `KEY_EXPIRED` | sender pair 阶段（403） | key 过期/吊销/无效 | key 一次性：receiver 重起出新 key 重走交接 |
| `RECEIVER_OFFLINE` | sender pair/prepare | key 属主设备（receiver 进程）不在线 | 先起 receiver 并保持存活；key 必须来自同一个 receiver 进程 |
| `CROSS_HANDSHAKE_TIMEOUT` | sender 等 accept（120s）/ receiver 等 pair（600s） | 交接链没走完（key 没传到 / SESSION_ID 没粘 / 对端被滤） | 核对 §3.1 步序；重走交接 |
| `KEY_ALREADY_USED` | receiver accept（409） | key 已被消耗 | 重走交接 |
| `SESSION_STATE_CONFLICT` | pair 应答非 pending | 会话状态冲突 | 重走交接 |
| `SESSION_NOT_FOUND` | 404 | 会话不存在，或本进程（新身份）非当事方 | 核对 session_id；见 §3.3 结构限制 |
| `RATE_LIMITED` | 429 | 服务端限流 | 稍候重试 |
| `DEVICE_AUTH_FAILED` | 401 | token 失效 | 重跑（身份一次性） |
| `HTTP_<status>` | REST 无错误信封兜底 | 非预期服务端应答 | 留痕上报 |
| `Transport` | REST 传输层（reqwest 发送/读体失败） | 请求未拿到服务端应答（连接/TLS/DNS 层断） | 伴 blocked-env 形状（网络层失败家族）按 §5.2 换网照登；其余留痕上报 |
| `Io` / `CacheIo` | sender 引擎面 | 源文件不可读 / 镜像缓存 IO（**注意：`--files` 字面量误用也现此形**） | 核对文件路径与 §0 陷阱 1 |
| `CacheLowSpace` | sender 准备期 | 缓存盘空间不足（需求=清单字节−已镜像字节） | 清 `%TEMP%`/`$TMPDIR` 下 `aerofold-e2e-mirror-cache`，或设 env `AEROFOLD_IDENTITY_DIR` 挪到大盘 |
| `SourceLost` | sender 重传面 | 源文件变动/丢失（size+mtime 快照比对） | 恢复源文件原样后重跑 |
| `StateCorrupt` | 双侧引擎面 | 会话态文件损坏（禁静默丢弃） | 删该 session 的缓存目录/接收目录后重跑 |
| `Timeout` / `RetriesExhausted` | 引擎面 | 对端中断或网络死亡超出重试预算（C-8） | 完整重跑（§3.3） |
| `VerifyFailed` | 引擎面 | 整文件 BLAKE3 复算 8 轮重传后仍不符 | 不应出现——留痕上报（bug 证据） |
| `FILES_UNVERIFIED` | 终报 | RecvReport 对账：`files_verified` 未达期望文件数（引擎整文件校验未全过→查文件面） | 不应出现——留痕上报，查接收目录产物与 `--out` 盘面 |
| `INTEGRITY_MISMATCH` | 终报 | RecvReport 对账：文件数已齐但字节下界不达（防御位；涉网档 `bytes_total≥期望`、loop 档恒等——引擎 bytes_total 含再确认，差额在 `retransmit_bytes`） | 不应出现——留痕上报 |
| `StoreError` | receiver 引擎面 | 接收侧 SQLite/盘 IO | 查 out 盘空间/权限 |
| `Protocol` | 引擎面 | 协议帧违例/流早闭 | 留痕上报 |
| `Upgrade` / `Handshake` / `Credit` / `Closed` | relay 建连面 | 中继 WS 升级/握手/信用/关闭失败 | 建连自带 3–5 次重试；持续失败查 ECS m2relay |
| `punch_timeout` | strict 档 | 打洞/QUIC 确立超时（8s 窗） | 同机 hairpin 不通常见（R-3）；跨网失败如实登记 |

## 6. 证据留痕格式（#23 索引入口）

每轮运行（每档每次）按下卡留痕，归档 `.campaign/evidence/recv/r04-e2e-matrix.md`：

```
### <YYYY-MM-DD HH:MM> 档<X> <发送端网络名> ↔ <接收端网络名>
- 版本：2026-09-27-u-r-04-e2e-matrix @ <short sha>（两端一致）
- 命令：<sender 命令原文> / <receiver 命令原文>
- sender 终报：<stdout JSON 原文>（exit N）
- receiver 终报：<stdout JSON 原文>（exit N）
- 判定：<通过项（#编号）/ 失败码与处置>
- 现场（中断类必附）：<时间戳 / .part 尺寸 / state.json 摘录 / recv.db 审计>
```

G4 纪律：留痕内 sid/ticket 一律截前 8 位；key plaintext（XXXX-XXXX）不得写入任何归档。
