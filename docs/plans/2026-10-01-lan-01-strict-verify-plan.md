# LAN-01 plan — LAN strict 跨机全链验证 + 速率对比（lan-resume-b W1 首单元）

> 定级：ML（program-forge 声明，caliber 五维复量不升：可逆性轻=纯 CLI 实验、方案轻=唯一锁定）
> 单元 brief：.campaign/program/LAN-01-brief.md；charter：.campaign/pipeline/lan-resume-b.md
> 方法权威：docs/runbooks/e2e-three-network-matrix.md；执行面命令已全部内联本 plan，无 runbook 亦可逐字执行
> 门证据：.campaign/evidence/lan-resume-b/l01-strict-lan-verify.md（留痕卡逐轮 append）
> 彩排回写：工序 4 发现 X1-X8 与任务块明细已全部修复内联（2026-10-01）

## §1 对齐快照

- 目标一句话：同 LAN（192.168.5.0/24）双机 e2e `--mode strict` 双向全链 ok + 选路=直连断言 + 速率对比 4Mbps 中继基线，全 CLI 远程零代码改动。
- 已确认取舍：方案唯一（e2e 三网矩阵 runbook 的 LAN 变体）；坑位清理归 LAN-02，本单元只登记不修；selfloop strict 同机 hairpin 两态皆有效采样（runbook §2 档 C 表 strict 行「plan R-3 预期」措辞出处）。
- 折叠 Ruling（阶段 1 方案确认停）：三条件核对——①用户「按四批排序推进+不要停」明确授权 ②方案无取舍（charter 锁死 W1 内容+e2e 方法既有）③无不可逆操作（Clash PATCH 可逆且测后恢复）→ 折叠，记 ledger。
- 开放决策点：无。

## §2 Global Constraints

1. **零代码改动**：本单元纯验证——双机 `git status --short` 全程仅可见 untracked 构建产物；`.campaign/` 与 `.caliber/` 已入 .gitignore（验证：`git check-ignore -v .campaign/evidence` 有输出），证据文件不入 git、不违本条。
2. **版本同源铁律**：双机 `git rev-parse --short HEAD` 必须一致 = main `54ed291`。Win 侧=编排者本仓现状即 main（不一致=上报不修）；macmini 侧用 T1 给定命令同步。
3. **G3/G4**：留痕内 sid 截前 8 位；RECEIVE_KEY plaintext 只许存在于远端 /tmp 日志与编排会话瞬态，**禁入**留痕卡/证据文件/git（卡内一律写 `XXXX-XXXX`）。
4. **Clash 纪律**：macmini Clash 先 GET 记录原 mode 到远端 `/tmp/mm-state/clash-orig-mode`，再 PATCH rule；T6 按记录值 PATCH 恢复并 GET 复核相等（global 模式 Fake-IP 劫持国内 ECS 全断——ui-real-core-resume-note.md:24 判例出处，背景性引用免读）。
5. **磁盘前置**：Win F: ≥3G 空闲；macmini `df -h /` ≥3G；sender 镜像缓存需求 ≈ 文件字节 ×2（64MiB 文件 → 裕度充足）。
6. **三态如实**：ok/error/blocked-env 全是有效采样，禁美化；punch_timeout/hairpin 失败照登不返工。
7. **身份一次性**：e2e 件每进程新设备身份——每轮跑完全链只一次，不做同 session 重入（结构不可达，勿试）。
8. **停修边界**：T1 检查失败的分类处置——环境修复类（磁盘清理/重跑 build/重 PATCH Clash/npm run build 重跑）可自行修后重查；产物异常类（N0 loop 不 ok、rev-parse 同步后仍不一致、health 连续两轮非 200）→ 停，上报编排者。

## §3 机制契约（逐字，执行者免推导）

### 3-0 通道与双机面

- **Win 侧** = 编排者本机 Git Bash 直接执行；LAN IP = 192.168.5.23（仅判定面——e2e 信令经服务端自动交换候选地址，**任何命令都不需手工填对端 IP**）。
- **macmini 侧** = SSH 别名 `macmini`（~/.ssh/config：HostName 192.168.5.21，User developer，key 免密）。预检：`ssh -o BatchMode=yes -o ConnectTimeout=5 macmini 'echo OK'` → 须回 `OK`。
- **复杂远程逻辑**（>5 行/含后台进程/重定向/heredoc）：写本地临时 .sh，`ssh macmini 'bash -s' < <脚本>` 执行（免引号地狱）；单行简单命令才 `ssh macmini '<命令>'`。远程脚本首行恒 `export PATH=/opt/homebrew/bin:$PATH`（非交互 SSH 不载 profile）。
- **跨调用状态**：落远端 `/tmp/mm-state/<key>` 文件（mkdir -p 先行）；变量不驻留两次 ssh 调用之间。
- **远端工具差异**：macOS = BSD 工具链（grep 无 `-P`、`stat -f%z`、`sed -i ''`）；zsh glob 失配中止 && 链——glob 前先 `[ -e <路径> ]` 判存在。

### 3-1 e2e 命令面（逐字）

```
e2e loop     --out DIR                                   # 不涉网回环自检
e2e selfloop --out DIR [--mode relay|strict] [--size-mib N]   # 单进程自交接，无需 FIFO/stdin
e2e sender   <PATH...> --key KEY [--mode relay|strict]   # 文件=位置参数 1-9 个；禁 --files 旗标（会被当文件名，起即 errors:["Io"]）；不收 --size-mib
e2e receiver --out DIR [--mode relay|strict] [--key-ttl-min N]
```
默认值 `--mode relay`、`--size-mib 8`、`--key-ttl-min 10`（范围 1-60）。服务器默认 `https://203-0-113-10.sslip.io`（本单元不显式传 --server）。
退出码：0=ok / 1=error / 2=blocked-env。
终报 = stdout 最后一行单行 JSON：`{"result":"ok|error|blocked-env","mode":"cross|relay|strict|loop","files":N,"bytes_total":N,"retransmit_bytes":N,"duration_millis":N,"mbps":N,"errors":["码"]}`（mbps=Mibit/s；cross 档 = sender/receiver 跨机，mode 字段值以实跑为准抄录，判定不读该字段）。

二进制路径：Win `E2E="F:/workspaces/AeroFold/client/src-tauri/target/release/examples/e2e.exe"`；macmini `E2E=~/AeroFold/client/src-tauri/target/release/examples/e2e`。

### 3-2 交接日志行与抓取（逐字）

receiver  stderr 关键两行（出现=就位）：
```
[e2e] RECEIVE_KEY（一次性出示，请带外交给 sender）: XXXX-XXXX
[e2e] 等待输入 sender 打印的 SESSION_ID（粘贴后回车）...
```
sender stderr 关键行：
```
[e2e] SESSION_ID=<UUID 全值>（全值，粘贴给 receiver——人工配对交接面）
```
抓取命令（BSD/GNU 通用）：
```bash
KEY=$(sed -n 's/.*RECEIVE_KEY.*: \([0-9A-Z-]*\).*/\1/p' /tmp/e2e-recv.log | head -1)
SID=$(sed -n 's/.*SESSION_ID=\([0-9a-fA-F-]\{36\}\).*/\1/p' /tmp/e2e-send.log | head -1)
```
「等待输入」行轮询：`until grep -q '等待输入' /tmp/e2e-recv.log 2>/dev/null; do sleep 1; done`（上限 60s，超时=分流）。

### 3-3 FIFO 交接脚本（跨机档逐轮同构；N 轮 = receiver 所在机执行）

receiver 机（经 §3-0 通道执行，>5 行走 `'bash -s'` 脚本形态）：
```bash
export PATH=/opt/homebrew/bin:$PATH        # Win 侧此行省略
E2E=<按机取值>; OUT=<按机取值>
rm -f /tmp/e2e-fifo && mkfifo /tmp/e2e-fifo
mkdir -p "$OUT" /tmp/mm-state
rm -f /tmp/e2e-recv.log
( sleep 99999 > /tmp/e2e-fifo ) &  echo $! > /tmp/mm-state/keeper-pid
nohup "$E2E" receiver --out "$OUT" --mode <MODE> < /tmp/e2e-fifo > /tmp/e2e-recv.log 2>&1 &
echo $! > /tmp/mm-state/recv-pid
```
sender 机（前台跑，stdout+stderr 同 tee 落 log）：
```bash
"$E2E" sender <FILE> --key "$KEY" --mode <MODE> 2>&1 | tee /tmp/e2e-send.log
```
SID 回注（receiver 机）：`echo "<SID>" > /tmp/e2e-fifo`
完成判定：`wait` receiver pid（远程形态=轮询 `kill -0 $(cat /tmp/mm-state/recv-pid)` 不存在即退出）→ 读 /tmp/e2e-recv.log 尾部终报 JSON 行；每轮总超时 20 分钟（超时=kill 双侧记 error 采样+分流）。
清理：`kill $(cat /tmp/mm-state/keeper-pid) 2>/dev/null; rm -f /tmp/e2e-fifo`。

### 3-4 语义与判据推导

- **strict ok = 直连成立**：strict 档禁中继兜底（FR-8.8 语义，背景引用免读）——失败只出 punch_timeout/error，不静默落 relay；选路断言由模式语义承载，无第二观测面。
- **ack 口径**：跨机 strict 腿 ack 超时 90s（KI-021）；loop/selfloop strict=10s。
- **速率判据**：relay 走 ECS shaper 限幅 4Mbps（m2 实证面）→ strict 阈值 ≥ 25 Mbps（中继物理不可达）；relay 对照 ≤ 6 Mbps；速率比 = 双侧 mbps 同侧相比（sender 比 sender、receiver 比 receiver），取较小比值 ≥ 4。
- **key TTL** 默认 10 分钟，脚本化交接秒级完成；超时 KEY_EXPIRED → 重走该轮（记一轮 error 采样不判单元失败）。
- **punch_timeout 终报形态**：`result:"error"`、`errors:["punch_timeout"]`、exit 1。

## §4 实验矩阵（五轮七卡，顺序执行；编号 N 为本 plan 唯一命名空间）

| # | 档 | sender | receiver | 模式/文件 | 主证 |
|---|---|---|---|---|---|
| N0 | loop 自检 | 双机各自本机 | 同左 | `e2e loop --out <OUT>` | 构建/引擎面 ok |
| N1 | cross | Win | macmini | strict，Win 造 64MiB | D1/D2/D3 主证 |
| N2 | cross | macmini | Win | strict，mac 造 64MiB | D1 双向性 |
| N3 | cross | Win | macmini | relay，复用 N1 文件 | D4 基线 |
| N4 | selfloop | 双机各自 | 同机 | strict 16MiB | D5 hairpin 采样 |

文件制备（发送侧本机执行）：Win `mkdir -p F:/aero-e2e/lan01 && head -c 67108864 /dev/urandom > F:/aero-e2e/lan01/64mib.bin`；macmini `mkdir -p ~/aerofold-e2e-lan01 && head -c 67108864 /dev/urandom > ~/aerofold-e2e-lan01/64mib.bin`（双机内容无需一致）。
落盘 OUT：Win `F:/aero-e2e/lan01`；macmini `~/aerofold-e2e-lan01`。N0/N4 的 OUT：Win `F:/aero-e2e/lan01/loop`、`F:/aero-e2e/lan01/self`；macmini `~/aerofold-e2e-lan01/loop`、`~/aerofold-e2e-lan01/self`。

## §5 任务块

画像: 性质=操作; 难度=集成; 领域词=[e2e, strict, LAN, Clash, FIFO]
技能消费: [superpowers:verification-before-completion（§8 总门=其 Gate Function 逐条实例化）, superpowers:executing-plans（六查一停结构）, macmini-cli（§3-0 通道面来源：mm-run/ssh bash -s、/tmp/mm-state、BSD 工具链、zsh glob 雷）, flash-model-code-discipline 限缩=纪律4 逐轮即时留痕+§7 逐点核对禁静默替换（Clash 原值恢复/终报原文禁改写）, superpowers:systematic-debugging（条件件：分流表未覆盖的根因不明异常才启用）]
弃用裁定: TDD（零代码改动无实现面）、code-review（零 diff 可审）、rust-patterns/rust-testing/frontend-patterns/error-handling（零代码面）——工序 4 Phase 2 证据在台账

- **T1 就位核对**（编排者 inline，逐项留证进卡 A）：
  ① macmini 同步：`ssh macmini 'bash -s'` 执行 `export PATH=/opt/homebrew/bin:$PATH; cd ~/AeroFold && git fetch origin && git checkout -f main && git reset --hard origin/main && git rev-parse --short HEAD`；Win `git rev-parse --short HEAD`——双侧 = `54ed291`（不一致按 §2-8 产物异常类停）。
  ② ECS 可达性探针（执行中复量修订 2026-10-01：curl 探针在本环境为负控——mac LibreSSL 必被阿里云 PQ 过滤器切（ui-real-core 判例）、Win schannel 同形被切而 github 直连 200 对照成立，curl 000 ≠ 服务端挂；有效探针 = rustls 客户端即 e2e 本体）：双机各跑 `"$E2E" selfloop --mode relay --size-mib 1 --out <OUT-loop>/probe` → 终报 `result:"ok"` 即服务端信令+中继链全通（T1③ 构建完成后执行；本探针同时覆盖 N0 前的链路预检）。curl health 仅作对照留痕，不作判据。
  ③ 双机构建：Win `cd F:/workspaces/AeroFold/client/src-tauri && cargo build --release --example e2e`；macmini `cd ~/AeroFold/client && npm run build && cd src-tauri && cargo build --release --example e2e`（dist 新鲜性前置；exit 0）。
  ④ Clash：原值 `ssh macmini "curl -s --unix-socket /tmp/verge/verge-mihomo.sock http://localhost/configs | /usr/bin/python3 -c 'import json,sys;print(json.load(sys.stdin).get(\"mode\",\"?\"))'"` → 存 `/tmp/mm-state/clash-orig-mode` 并抄进卡 A；PATCH：`ssh macmini "curl -s -X PATCH --unix-socket /tmp/verge/verge-mihomo.sock -H 'Content-Type: application/json' -d '{\"mode\":\"rule\"}' http://localhost/configs"` → GET 复核 = rule。
  ⑤ 磁盘：Win `df -h /f`、macmini `ssh macmini 'df -h /'` → ≥3G。
  ⑥ N0：双机各 `e2e loop --out <OUT-loop>` → stdout 末行 JSON `"result":"ok"` 且 exit 0（写卡 1/2）。
  任一不过按 §2-8 分类处置。
- **T2 N1**（Win→mac strict）：§3-3 逐字（receiver 机=macmini 经 ssh 'bash -s' 脚本；sender 机=Win 前台 tee）；「等待输入」行确认后起 sender；SID 回注；完成判定；写卡 3。
- **T3 N2**（mac→Win strict）：反向同形（receiver 机=Win 本地 Git Bash 跑 §3-3，export 行省略；sender 机=macmini 经 ssh 前台 tee 形态=`ssh macmini "cd ~/aerofold-e2e-lan01 && ~/AeroFold/client/src-tauri/target/release/examples/e2e sender 64mib.bin --key $KEY --mode strict 2>&1 | tee /tmp/e2e-send.log"`）；写卡 4。
- **T4 N3**（Win→mac relay 对照，复用 N1 文件）：同 T2 唯 `--mode relay`；写卡 5。
- **T5 N4**（selfloop strict 双机）：各自一条命令到底（无 FIFO）：`"$E2E" selfloop --mode strict --size-mib 16 --out <OUT-self> 2>&1 | tee /tmp/e2e-self.log`；macmini 侧经 ssh；写卡 6/7。
- **T6 收口**（编排者 inline，写卡 B）：判定式逐项核销 → Clash 按 `/tmp/mm-state/clash-orig-mode` 恢复并 GET 复核（证据行进卡 B）→ 清理（fifo 已随轮清理；keeper 进程kill；64mib.bin 与 OUT 目录留档不删，记卡 B）→ 证据文件成稿 → `LAN-01-result.md` 五行（schema 见 §8-5，路径 `.campaign/program/LAN-01-result.md`）→ 上报编排者收账。

## §6 判定式（逐项，证据落留痕卡）

- **D1** N1+N2 双侧终报 `result:"ok"`、`files:1`、两侧 `bytes_total`=67108864 → LAN strict 双向全链通（主证）
- **D2** N1/N2 以 `--mode strict` 起跑且 ok → 直连成立（§3-4 语义承载）
- **D3** N1/N2 双侧 `mbps` ≥ 25 → 非中继物理面
- **D4** N3 双侧 `mbps` ≤ 6 且 同侧速率比（N1sender/N3sender 与 N1receiver/N3receiver 取小）≥ 4 → 速率对比成立
- **D5** N4 两态如实登记（ok 或 errors:["punch_timeout"] 皆有效；blocked-env 才走 §7 分流）
- **D6** N1-N3 `errors:[]` 且 `retransmit_bytes` < 3355444（=5%×67108864 上取整）
- **完整性**：终报 ok 即含引擎 VERIFY 帧 BLAKE3 复算通过（引擎内建），不另验 SHA

## §7 失败分流（命中即按行执行，不即兴）

| 现形 | 处置 |
|---|---|
| 启动亚秒 blocked-env（TLS 过滤家族） | macmini 侧先 GET Clash mode 确认=rule（Fake-IP 劫持形态）；Win 侧查代理/杀软；照登 KI-018b 采样后重试一轮 |
| punch_timeout（N1/N2 cross strict） | 前提 1 证伪面 → **停**，charter 复量触发器①（B 档 e2e 降级中继路径，charter 弹性点节）；本轮如实登记后上报编排者 |
| KEY_EXPIRED / CROSS_HANDSHAKE_TIMEOUT | 交接时序失误 → 重走该轮（记 error 采样一轮） |
| CacheLowSpace | §2-5 磁盘前置漏检 → 清理后重走该轮 |
| N3 relay 对照 >6Mbps | shaper 面异常 → 如实登记并上报编排者（不阻塞 D1-D3 判定；ECS m2relay 排查归编排者后续动作，本单元不带查） |
| selfloop blocked-env | 同首行分流 |

## §8 验证总门（= 编排层 gate 输入）

1. `.campaign/evidence/lan-resume-b/l01-strict-lan-verify.md` 存在非空（首建动作=写入标题行+卡 A），含卡 A（T1 就位六查+Clash 原值）、卡 1-2（N0 双机）、卡 3（N1）、卡 4（N2）、卡 5（N3）、卡 6-7（N4 双机）、卡 B（T6 收口：Clash 恢复复核值+清理记档）
2. 留痕卡模板逐字（每轮）：
   ```
   ### <YYYY-MM-DD HH:MM> <轮次> <发送端> ↔ <接收端>
   - 版本：main @ <sha>（两端一致）
   - 命令：<sender 命令原文> / <receiver 命令原文>
   - sender 终报：<stdout JSON 原文>（exit N）
   - receiver 终报：<stdout JSON 原文>（exit N）
   - 判定：<D 编号核销 / 失败码与处置>
   ```
3. D1-D4、D6 全绿（D5 两态）；任一红 → 分流表已执行且记录处置
4. Clash 已恢复原 mode（证据=卡 B 恢复后 GET 值=卡 A 原值）
5. LAN-01-result.md 五行契约（逐字 schema）：
   ```
   verdict: pass|fail|concerns
   结论: ≤3 行
   证据: <文件指针清单>
   实测: <预测 vs 实际，可空>
   ruling: <新增 ruling 清单，可空>
   ```

## §9 风险登记

| 风险 | 处置 |
|---|---|
| FIFO 交接时序竞态（keeper 未起/receiver 早退） | §3-3 顺序钉死；每轮先轮询「等待输入」行确认再sender（§3-2 轮询命令） |
| macmini cargo build 慢（release e2e 增量） | 批0 已建 release target 热缓存；超时预算 20 min |
| N3 relay 时长 ≈134s（64MiB@4Mbps）占窗 | 计划内；总矩阵预估 ≤ 20 分钟 |
| Git Bash `head -c /dev/urandom` 慢 | 超时换 `dd if=/dev/urandom bs=1M count=64 of=<path>` |
| ssh 会话断（长跑 N3） | sender 前台 tee 在 Win；receiver nohup 在远端——单 ssh 断不杀 nohup 进程；重连后读日志续判 |

## §10 执行后修订（2026-10-01 执行闭环追记；与证据卡 B 同源）

1. **§3-2 抓取格式订正**：`SESSION_ID` 实形 = `sess_`+22 字符 NanoID（plan 初稿按 runbook 写的 UUID-36 系文档漂移）；`RECEIVE_KEY` 实形 = 8 字符 Crockford 无横线。抓取 sed 已按实形修订执行。runbook 已同步订正。
2. **§3-3 stdin 交接面分平台**：mac 侧 keeper+fifo 形态可用；Win（Git Bash/MSYS）fifo open-for-read 不阻塞即 EOF（N2 首轮 VALIDATION_FAILED 实证），改 `tail -n +1 -f 持久文件 | receiver`，注入 = 追加写文件。
3. **§3-3 新增 mac 腿铁律（本单元最大发现）**：mac 侧 e2e 进程**禁 nohup/孤儿化**，必须保持在前置 ssh 会话内运行——macOS 15 本地网络隐私对 unicast LAN 门控，孤儿进程（重挂 launchd）丢失会话授予，`sendto(LAN)` 即 EHOSTUNREACH（公网/入向/loopback 不受影响）。N1 前 11 轮 punch_timeout 全部定案于此（卡具伪影，非产品缺陷、非前提证伪；§7 复量①触发器据此解除）。症状签名/对拍实验/纪律全文 = learnings 2026-10-01-macos-local-network-orphan-gating.md。RB-03 mac 腿沿用此纪律。
4. **T1② 探针组补「代理 TUN/假 IP 审计」**：mihomo TUN（utun+dns-hijack+分段路由）会把 STUN 域名解析到 fake-ip 并使路由选路探针落 utun → 引擎 lan 候选 = 隧道地址不可路由。strict 轮前三件套：`route get <stun>` / DNS 解析值 / utun 路由计数；处置 = hosts 钉 IP + PATCH tun.enable=false（记录-恢复，本单元已执行并复原）。Win cfw-tap 实测不劫 UDP 选路但须先验证。
5. **诊断例外登记**：根因期对 e2e.rs（候选明细/错误 detail 两行 eprintln）与 punch.rs（race 收发四点 eprintln）做过临时打点，双机同 patch；定案后全部 revert + 重构建复原 54ed291 净态（git status 净），正式轮成绩出自净态二进制。
