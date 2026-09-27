# U-R-04 真链 e2e 矩阵 plan（caliber ML · aerofold-recv 单元 4/4，v2 彩排修订版）

- 日期：2026-09-27；分支 `2026-09-27-u-r-04-e2e-matrix`（基于 U-R-03 末笔 543e25d）
- brief `.campaign/program/U-R-04-brief.md`；台账 `.caliber/exec/2026-09-27-u-r-04-e2e-matrix/progress.md`；门证据 `.campaign/evidence/recv/r04-e2e-matrix.md`
- v2：彩排 FIX-FIRST 全量落修（3×P1+4×P2+8×P3，勘误表见 §9）

## §1 对齐快照

**目标重推**：真链 e2e 三面——①**无头 e2e 件**（client/src-tauri/examples/e2e.rs：register/auth/pair/accept/offer/relay 建连/Noise/run_send↔run_recv 全产品链，无 AppHandle——live_smoke 判例核心复用）；②**macmini 自动档**（ssh 自动：家宽网真服务器自环 e2e=relay 模式全链 + strict punch 档 + 吞吐实测=WAL+FULL TODO 行消费）；③**换网人工 runbook**（三网档矩阵操作手册+§8.3 #1/2/5/6/12/23 映射——用户人工档）。本机 Windows 档=BLOCKED-ENV 采样留痕（KI-018b 预期）。

**道层**：e2e 件禁复制产品逻辑（全部直调 crate/壳核心函数——违反即回炉；strict 档 guest 腿走生产面 `decide_connect_with_sock`，不走测试手扮协议编排）；真链结果如实记（`result` 三态 ok/error/blocked-env，禁美化）；macmini 自动档禁改动 macmini 系统配置（只 clone/build/run 于用户目录 `~/AeroFold`）。失败形状 = e2e 件自带 mock 假装真链/macmini 构建炸点（tauri 全链 macOS 构建）占用过巨/人工矩阵项漏文档。

**用户裁定边界（2026-09-26 夜）**：自助优先；**手机热点/跨网双机/托盘运行时=人工档**——本单元交付后这些项在 runbook 里一跑即出，不阻塞 gate（gate 判据=自动档三面+runbook 完备）。

**五维复量**：影响面 = client/src-tauri/examples/（新）+docs/runbooks/（新）+docs 治理面；风险 = 中（macmini 构建时长/网络面未知）；维持 ML。

**前提**：①live_smoke 三剧本判例（boot_device/pair/offer/connect 全无 AppHandle）；②macmini ssh skill 在（key+密码兜底）；③ECS 服务端在跑（公网 https://203-0-113-10.sslip.io）；④STUN 3478/3479 已放行+stunprobe NAT2 实证（TODO 2026-09-25 行已关）；⑤strict_direct `decide_connect_with_sock` pub 面在（strict_direct.rs:266）；⑥REST 交接端点全在（GET/POST `/sessions/{id}/candidates`、GET `/relay-offer`、`/accept`、`/pair`、`/pair/prepare`、POST/GET `/receive/keys`——router.go:207-291，live_smoke.rs:362-517 消费判例）。

## §2 GC

GC-A 白名单：client/src-tauri/examples/（新）、docs/runbooks/（新）、docs/{TODO,known-issues,learnings,plans/本 plan}、**.campaign/ 与 .caliber/ 账本面（brief 强制件豁免）**；**禁碰**：server/、crates/、tools/、src-tauri/src/ 与 src-tauri/Cargo.toml（如需核心函数/依赖微调=先停手报备裁定——含 blake3：**禁为 example 新引依赖**，完整性断言走 RecvReport）、client/src/（前端零改动）、.github/。
GC-B 验证闸：workspace 187/0（GC-A 不碰 crates/，数字不漂）；src-tauri 三闸逐字：`cargo fmt --check`、`cargo clippy --all-targets -- -D warnings`（--all-targets 纳入 examples，防假绿）、`cargo test`；example `loop` 子命令回环自测（memory pair，不涉网，退出码 0+`result:"ok"`）；macmini 实跑留痕（输出+退出码）；runbook 落盘。
GC-C e2e 件纪律：零 mock（真 register/真 pair/真 relay/真引擎）；服务器参数序=CLI `--server` 优先 → env `AEROFOLD_SERVER_URL`（壳层单源名，commands.rs:266）→ 默认 `https://203-0-113-10.sslip.io`；G4（sid/ticket %.8s、密钥 plaintext 仅 receiver 跨机档一次性 stderr 提示、禁入终报 JSON）；输出=终报单行 JSON（schema 见 C-1）。

## §3 Review Focus

1. e2e 件是否全直调核心（grep 禁出现手搓协议帧/手扮 race 编排）；2. macmini 档结果三态如实；3. runbook 可执行性（用户视角逐字）；4. 吞吐口径（计时窗 C-1 钉死：run_send 起 → run_recv 终报止，WAL+FULL commit 面的真实数字）；5. §8.3 映射完备（六项各有归宿：已证/待人工/结构不可达）。

## §4 契约矩阵

### C-1 e2e 件 `client/src-tauri/examples/e2e.rs`

**子命令集**：`selfloop` / `sender` / `receiver` / `loop` 四个（v2：loop 独立定义，≠selfloop）。

**无头组装配方（禁调 start_send/answer_start——两者首参 AppHandle，send_engine.rs:386/recv_answer.rs:347；禁用私有件 assemble_transfer/CHUNK_SIZE）**：
- 发送面：`build_manifest(&paths, SendConfig::default().chunk_size)`（aerofold-send/src/manifest.rs:38）→ `MirrorCache::new`（cache.rs:26）→ `SessionState::load`（镜像恢复）→ `run_send(conn, &session_id, &manifest, &mut cache, prior, SendConfig::default(), &mut VecSink::new())`（session.rs:858）。
- 接收面：`run_recv(conn, &root, Some(&session_id), RecvConfig::default(), &mut VecSink::new())`（aerofold-recv/src/session.rs:50）；`root` = CLI `--out DIR`（必填于 receiver/selfloop，默认 error 退出）。
- 完整性断言：**不引 blake3**——断言 RecvReport `{files_verified == manifest.files.len(), bytes_total == 期望字节}` 且无 VerifyFailed（引擎整文件 BLAKE3 复算已内建于 VERIFY 帧）。

**`selfloop`**（同机双设备经真服务器；参数 `--mode relay|strict [--size-mib N]`，N 默认 8）：
- relay 模式：boot 双设备（live_smoke.rs:284-359 七步判例：temp key→pair/prepare→pair→accept→双侧 GET relay-offer→双 `connect_with_params` m2relay→Noise）→ host 腿 run_send（N MiB 生成文件：`--size-mib` 个 1 MiB 伪随机块单文件）/guest 腿 run_recv → 完整性断言 → 终报。
- strict 模式：同链建 session 后，**两侧均走生产面 `decide_connect_with_sock`**（host/guest 各一 Role；candidates 互推经 REST：己侧 POST `/sessions/{id}/candidates` + 轮询 GET 喂 `push_peer_candidates`；stun_servers 取自 relay-offer 载荷，非 CLI）→ QuicConn → run_send/run_recv → 断言 → 终报。
- 计时窗（吞吐口径）：`run_send` 调用起 → `run_recv` 返回终报止，`duration_millis` 按此窗；mbps = size_mib×8×1024×1024/duration。

**`receiver`**（跨机 guest 腿；参数 `--out DIR [--key-ttl-min N]`）：POST `/receive/keys` 建 temp key → **plaintext 一次性打印 stderr**（提示人工带外交给 sender）→ 轮询 GET `/receive/keys` 至 state=consumed（pair 成立）→ GET `/relay-offer` → relay 建连/strict decide → run_recv → 终报。
**`sender`**（跨机 host 腿；参数 `--files PATH... --key KEY`，KEY=receiver 侧带外所得 plaintext）：key 验证 → pair/prepare→pair（文件清单+总字节）→ 打印 `session_id`（全值——用户人工配对用）→ offer 双推后进入建连 → run_send → 终报。**v2：删 `--offer-json`**（交接全走 REST 轮询+key 带外，无文件通道）。

**`loop`**（回环自测，不涉网，可作未来 CI 闸；本单元不动 .github/）：`aerofold_transport_quic::testutil::memory_relay_pair()`（testutil.rs:29，pub 无 cfg 门；Box<dyn TransportConn+Send> 恒 Unpin 满足 run_send 泛型）造双 conn → 同进程 tokio::join! 跑 run_send/run_recv → 断言同上 → 终报。判绿=exit 0+`result:"ok"`。

**终报 schema（四子命令同形，stdout 单行 JSON）**：`{"result":"ok|error|blocked-env","mode":"relay|strict|loop|cross","files":u32,"bytes_total":u64,"duration_millis":u64,"mbps":f64,"errors":["<错误码/变体名>"]}`——errors 禁 Display 全文（Io 嵌绝对路径，send_engine.rs:148 判例；只取变体名/错误码）。blocked-env 判定：register/auth/pair 阶段网络层失败（connect refused/tls handshake/timeout 形状）→ `blocked-env`（KI-018b 采样口径）。

### C-2 macmini 自动档（v2：执行面+前置钉死）

执行面：**coder 经 Bash `ssh developer@192.168.5.21 '<命令串>'` 执行**（macmini-cli skill 形态；编排者不亲手跑）。步骤逐字：
1. 前置飞行检查：ssh 探 `cargo --version && node --version && git --version`（任一缺失→停手登记，R-1 降级）。
2. `~/AeroFold` clone/pull：`git clone -b 2026-09-27-u-r-04-e2e-matrix https://github.com/hardy-li/aerofold.git ~/AeroFold`（已在则 `cd ~/AeroFold && git fetch && git checkout 2026-09-27-u-r-04-e2e-matrix && git pull`）。**前置：编排者先 `git push origin 2026-09-27-u-r-04-e2e-matrix`**（推送=编排者职责，coder 不 push）。
3. dist 前置（generate_context! 编译期要求 client/dist 存在，而 dist 被 gitignore）：`cd ~/AeroFold/client && npm ci && npm run build`（产出 dist/）。
4. 构建：`cd ~/AeroFold/client/src-tauri && cargo build --release --example e2e`（工作目录必须在 client/src-tauri——根 workspace members=crates/* 不含壳；首次全链构建时长记录进证据）。
5. relay selfloop：`./target/release/examples/e2e selfloop --mode relay --size-mib 64 --out ~/aerofold-e2e-out` → 终报 JSON 归档。
6. strict selfloop：`... selfloop --mode strict --size-mib 16 --out ~/aerofold-e2e-out2`（同机 punch NAT hairpin 可能不通=R-3 预期，三态如实）。
7. 吞吐记录：64MiB relay 档 `mbps` 值=TODO 2026-09-26 WAL+FULL 行消费数据。
失败形态如实：构建炸=登记+降级跳过（R-1）；网络断=blocked-env 采样（R-2）。禁改 macmini 系统配置。

### C-3 Win 本机档

同 example 跑 relay selfloop：`cd client/src-tauri && cargo run --example e2e selfloop --mode relay --size-mib 8 --out F:/workspaces/AeroFold/.gotmp/e2e-out`——**预期 blocked-env**（KI-018b：本网络 ClientHello 指纹过滤 rustls 形态）；终报 JSON 归档为采样#5 证据。若意外 ok 亦如实记（复检 KI-018b 边界）。

### C-4 runbook `docs/runbooks/e2e-three-network-matrix.md`

前置（ECS server/ECS STUN/macmini/Win 各自就位检查命令逐字）→ 三档矩阵表（企业宽带 Win↔家宽 macmini / 热点 Win↔家宽 macmini / macmini 自环档）→ 跨机操作时序（receiver 起→stderr 抄 key→带外传 key→sender 起→抄 session_id→等终报，逐字命令）→ §8.3 六项映射（#1=跨档 e2e 跑通；#2=`--size-mib 5120`+中途断网 60s 步骤；#5=receiver Ctrl-C 后 3min 内重跑（bitmap 续传零重发断言=errors 空且 bytes_total 含已收）；#6=receiver `kill -9` 模拟+重跑位图校验；#12=sender kill+重跑；#23=runbook 附录索引）→ 每步命令逐字+预期输出+判定标准。

### C-5 非目标

30 组 NAT 统计（#13/#14 属 M3 档）；链路择优/回切（FR-8.6/10.6 未实现）；体检（TODO 挂起）；UI 手工双机联调（用户日常首用即验，运行时 TODO 行）；.github/ CI 接线。

## §5 任务序列

- T0：C-1 e2e 件四子命令全量+`loop` 回环自测绿（TDD：先 loop 后涉网三件）。
- T1：**编排者 push 分支** → C-3 Win 本机档实跑（BLOCKED-ENV 采样）→ C-2 macmini 前置检查+clone+dist+构建+relay selfloop（coder 经 ssh）。
- T2：C-2 macmini strict 档+吞吐记录；（macmini relay 若败则 T2 降级为问题登记）。
- T3：C-4 runbook 落盘+§8.3 映射。
- T4：登记批（KI 采样/TODO 吞吐行关闭/learnings）。
- T5：门证据+result（verdict 按 macmini 实况：全通=pass；macmini 面败=concerns 留人工档）+§6 全量。

## §6 验证总纲

workspace 187/0；src-tauri 三闸（clippy --all-targets 逐字命令见 GC-B）；loop 自测绿；macmini 实跑输出归档；runbook 存在且六项映射完备；白名单两段式（543e25d 基线）。

## §7 风险

R-1 macmini 构建炸/超时——具体炸点：tauri.conf.json `frontendDist:"../dist"` 要求 client/dist 存在（gitignore 排除），新 clone 缺 dist 则全量依赖编完才在 aerofold-ui 报错（C-2 步骤 3 前置已堵；仍炸=登记+降级 Win 本机档+runbook 承接）；R-2 macmini 家宽对 ECS 也被滤（KI-018 家宽曾有 iroh 过滤史——m2relay/rustls 形态未知，实测为证，blocked-env 亦是有效数据）；R-3 strict selfloop 同机 punch NAT hairpin 不通（预期可能——如实记，真跨 NAT punch 归人工档）；R-4 e2e 件复制逻辑（review grep 闸：禁手搓协议帧/手扮 race）；R-5 macmini 磁盘/权限（用户目录 ~/AeroFold 约定）。

## §8 skill 映射

T0（TDD loop 自测）/T1-T2（verification-before-completion 真链三态）/T3（runbook 落盘纪律）/T4-T5（落盘）。

## §9 勘误

| # | 位置 | 原文 | 修正 | 来源 |
|---|---|---|---|---|
| 1 | §4 C-1/§5 T0 | loop 子命令无定义，与 selfloop 混淆 | loop 独立契约（memory_relay_pair 不涉网） | 彩排 F1 |
| 2 | §4 C-2/§5 | macmini 分支未推送、无 push 步骤与执行人 | T1 编排者 push 前置 | 彩排 F2 |
| 3 | §4 C-1 | --offer-json 文件通道与「选 REST 轮询」自相矛盾；跨机 pair/key 交接链无契约 | 删 --offer-json；receiver/sender 时序契约钉死（key stderr 带外+REST 轮询） | 彩排 F3 |
| 4 | §4 C-1 | 未点名 AppHandle 墙与无头组装面 | 组装配方逐字（build_manifest/MirrorCache/VecSink/run_recv 签名） | 彩排 F4 |
| 5 | §4 C-1/§2 GC-A | BLAKE3 比对需新引 blake3 撞白名单 | 改 RecvReport 断言，禁新依赖 | 彩排 F5 |
| 6 | §4 C-2/§7 R-1 | macmini dist/node 前置炸点未列 | 飞行检查+npm build 步骤+R-1 具体形态 | 彩排 F6 |
| 7 | §4 C-2 | ssh 执行面归属/工作目录未钉 | coder 经 Bash ssh；cd client/src-tauri 逐字 | 彩排 F7 |
| 8 | §2 GC-C | SERVER_BASE env 名仓库不存在 | AEROFOLD_SERVER_URL+--server 优先序 | 彩排 F8 |
| 9 | §4 C-1/C-3 | --size-mib 无默认值；C-3 无命令 | 默认 8；C-3 命令逐字 | 彩排 F9 |
| 10 | §4 C-1 | 终报 errors 格式/result 值域未钉 | schema 三态+错误码纪律 | 彩排 F10 |
| 11 | §4 C-1 | strict guest 腿形态两指；stun 来源未写 | decide_connect_with_sock 生产面+offer 载荷取 stun | 彩排 F11 |
| 12 | §4 C-1/§3 | 计时窗未定义 | run_send 起→run_recv 终报止 | 彩排 F12 |
| 13 | §2 GC-B | clippy 默认不含 examples | --all-targets 逐字 | 彩排 F13 |
| 14 | §2 GC-A | 白名单缺账本面豁免 | 补一行 | 彩排 F14 |
| 15 | §5 T0 | 「CI 可跑」可能被字面加 workflow | 改「不动 .github/」 | 彩排 F15 |
| 16 | §4 C-1 计时窗 | mbps 公式量纲不自洽（duration 未标单位） | mbps=Mibit/s = bytes×8/1024²/duration_s（e2e.rs 文件头有案） | T0 漂移#1 |
| 17 | §4 C-1 receiver | 「轮询 keys 至 consumed 发现 pair」不可行（keys 行无 session_id、无 sessions 列表端点；state 词表=used） | receiver 补 `--session-id` flag+stdin 兜底；key 消费复核留 accept 后 | T0 漂移#2 |
| 18 | §4 C-1 组装配方 | run_send 写作 `&manifest, &mut cache` | 实际 owned `Vec<FileEntry>`+`MirrorCache`+泛型 sink（session.rs:858-871） | T0 漂移#3 |
| 19 | §4 C-1 | sender/receiver 参数表未列 --mode | 跨机档 `--mode relay\|strict` 二态保留 | T0 报备 |
| 20 | §4 C-2 步骤 2 | clone URL 写 hardy-li/aerofold | 实际 origin=Haijie-Lee/AeroFold（私有库，macmini 匿名 clone 拒；其 ssh key 已授权，走 git@github.com:Haijie-Lee/AeroFold.git） | T1b 实测 |
| 21 | §4 C-1/§4 C-4 | sender 写 `--files PATH...` | 实现为位置参数文件列表，无 --files 旗标；--size-mib 不适用于 sender（自备真实文件） | T3 核对 |
| 22 | §4 C-4 | 「同 session_id 重跑=断点续传」处方 | e2e 件上结构不可达（每进程新设备身份/temp key 一次性/非当事方 404）——runbook 改「引擎态留存审计+完整重跑可证+续传子项登记」，产品面续传归 UI 双端（U-R-02 已证） | T3 三证据 |
| 23 | §4 C-1 | receiver --session-id 假设可发现 pair | 新身份非当事方 404，实际无可用场景；交接时序=stdin 粘贴（runbook §3 按此写） | T3 核对 |
| 24 | §1/§4 C-2 | macmini=家宽网假设 | 实测 macmini 与 Win 同 LAN 同出口（ssh 192.168.5.21 直达）；且 macmini 本地挂 Clash TUN（DNS Fake-IP 198.18.x 实证）——「家宽档」当前不存在，档 C 实为同网对照 | T1b 实测 |
| 25 | §4 C-2/§7 R-2 | R-2 预设「macmini 家宽对 ECS 形态未知」 | 已实测收敛：ECS 服务器健康（阿里云外部视角 443 全通）；**ClientHello 指纹键控过滤**（同机直连对照：openssl TLS1.3 握手过、schannel/LibreSSL 切；换 SNI 同切、80 端口 308 通）——KI-018b 口径确认+扩容（LibreSSL 形态新证）；macmini Clash TUN Fake-IP 为叠加层非根因 | T1b+编排者四方探针（2026-09-28） |
