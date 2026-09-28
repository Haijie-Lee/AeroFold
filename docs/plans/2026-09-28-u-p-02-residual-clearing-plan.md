# U-P-02 残余清算 plan（caliber ML · aerofold-proof 单元 4/6）

> program=.campaign/program/aerofold-proof.yaml；分支=2026-09-28-u-p-02-residual-clearing；
> 基线 main=a4f8fd7。四子项：KI-020 改判 / KI-018 复测电池 / 工具资产登记 / FR-6.16 裁定。

## §1 对齐快照（选材侦查实证）

1. **KI-020 机制已破**：POST /diag/checks 双语义——`check_id` 空=发起（Start 分支）、非空=上报（Submit 分支，分叉在 server/internal/httpapi/diag.go:183-187）；status 由上报驱动（service.go:106-112 statusOf：uplink/downlink/bottleneck/recommended_path 四列任一非空→completed，否则恒 in_progress）。U-M2-08 t9-diag 只 POST 发起、从未 Submit → 恒 in_progress 是契约预期，非服务端缺陷。三次复现（U-M2-07 T2/U-M2-08 T9）同因。
2. **客户端体检面未实现**（grep 实证：client/src-tauri 零 diag 痕迹）：契约 §4.2 `diag.started/completed`=本地→UI 事件（客户端本地探针+回 POST 上报），该 agent 不存在。已有锚：docs/TODO.md:29-30（Layer B 发起侧+FR-9.1-9.14 全量挂起两行）+ acceptance/ac-16-link-visibility.py BLOCKED-IMPL。**缺的只有一轮真链 Submit 闭环实证**（发起→in_progress→上报→completed 值回显），证服务端链完备后即可改判关闭。
3. **鉴权路径可复用**：server/cmd/wsprobe/rendezvous.go 自含 注册→challenge→token（authToken :295）→REST；`-scenario rendezvous` 唯一场景。新增 `-scenario diag` 复用同模式（ed25519 自生成+internal/auth）。
4. **KI-018 现状**：主行（known-issues.md:26）处置面仍写「M2 落地后复测 iroh 直连面；隔期 30s 预检」=废弃口径（iroh 已弃、PQ 终局归因已定）；KI-018b 终局归因 2026-09-28 已写，但复测电池（PQ 产品面+负控对照）未跑。产品 PQ 已入（U-P-00 f4da9ab），live_smoke 三入口已装 install_pq_provider。
5. **工具资产**：TODO.md:16 open 行=tools/relaypair（--rest-session 修正面）+tools/quicprobe 两扩展（relay-candidates/--freeze-window-guest-write）登记+m7-judge 兼容 NOTE（close_code 失败行可为 "NONE"，D-21）。tools/ 现有 7 件：m2probe/m7(m7-judge+m7-snapshot)/pairprobe/quicprobe/relaypair/relayprobe/udppunch，均无 README。runbook 约定=docs/runbooks/&lt;operation&gt;.md 主题型不带日期（docs/README.md §2/§3）。
6. **FR-6.16**（SRS :294，P2）：离线 7 天清理 .part+标 abandoned。grep 实证 crates/aerofold-recv 无 abandoned/7d/清理逻辑（partfile.rs 生命周期=finalize/崩溃恢复，无时间清理）；TODO 无既有锚。
7. **CI 面**：server-ci.yml 触发 paths=server/**（T1 改 cmd/wsprobe 会触发）；client-smoke.yml 不含 server/**。

## §2 GC（红线，逐字有效）

- G3：token/sid/nonce 真值禁入一切输出/实录/文档/证据——工具 stdout 与证据只出 %.8s 截断；JWT 零输出。
- G4/G6：git add 显式路径，禁 -A/-u；`.campaign/` `.caliber/` 永不入 git；不碰用户未跟踪文件（tools/count_loc.py）。
- coder 不 push；编排者零动手改工作树（docs 治理面与实验命令执行归编排者，实验不改树）。
- Bash >4KB 脚本一律 Write 落盘再执行（静默截断坑）。
- **探测体量节制**（KI-018 升级行为教训：持续探测 1h 触发源 IP 黑洞）：T4 电池每客户端 ≤5 请求、零快速重复；不重跑失败的公网探测超过一轮。
- 工作树任务串行（分支串扰两事故先例）；T1 coder 执行期间编排者不发任何 worktree 写任务。

## §3 Review Focus

- T1 Go 工具：Submit 分支请求形状逐字 §4 矩阵（含 Idempotency-Key 双 POST）；数值断言禁字符串硬等（NUMERIC ::text 读回，ParseFloat 容差）；G3 输出面；httptest 单测不涉网。
- T3/T4 文档改判：行锚定（KI-020/KI-018/KI-018b 恰改目标行）、新事实全部带实验指针、废弃口径明标「作废」不静默删除。
- T5 登记：每工具用法行必须与 tools/*/src/main.rs 模块注释/既往 evidence 一致，禁凭空编造 flag。
- FR-6.16 裁定：只登记不实现（裁定+理由+实现面预估），SRS 不动（需求文档非状态追踪面）。

## §4 契约矩阵（T1 逐字依据）

| 面 | 形状 |
|---|---|
| 注册 | POST /api/v1/devices/register `{public_key, platform, name}` → `{device_id, server_nonce}`（免鉴权；镜像 rendezvous.go:278 register） |
| 换 token | 镜像 rendezvous.go:295 authToken（challenge→sign→JWT；internal/auth 同款） |
| 发起 | POST /api/v1/diag/checks，头 `Idempotency-Key: <uuid>`，体 `{profile:"quick", peer_device_id:<自 device_id>}` → 201 `{check_id, est_bytes:30000000, est_seconds:10, need_confirm:false}` |
| 快照 | GET /api/v1/diag/checks/{id} → `{status, nat_type, uplink_mbps, downlink_mbps, probe_bytes:{up,down,via_relay}, …}`；in_progress 态 mbps/nat_type=null |
| 上报 | POST /api/v1/diag/checks，头 `Idempotency-Key: <新 uuid>`，体 `{check_id, uplink_mbps:"12.5", downlink_mbps:"98.7", nat_type:"nat2", bottleneck:"uplink", recommended_path:"relay", probe_bytes:{up:15000000, down:15000000, via_relay:0}}` → 200 `{}`；nat_type 闭集 nat1..nat4/unknown、bottleneck 闭集 uplink/qos_throttle/downlink/disk/none、recommended_path 闭集 lan/ipv4_punch/tcp_punch/ipv6/relay（diag.go:47-51） |
| 输出 | stdout 恰五行 NAME=value：`DIAG_DEVICE=%.8s` / `CHECK_ID=<全值>` / `FORM_IN_PROGRESS=<0|1>`（两次 GET 均 in_progress 且 nat_type=null）/ `SUBMIT_COMPLETED=<0|1>`（末次 GET status=completed 且 nat_type=nat2 且 uplink≈12.5±0.01）/ `VERDICT=PASS|FAIL`；exit 0=PASS else 1；进度走 stderr（token 零出现） |

## §5 任务序列（T1 coder；T2-T6 编排者；T7 收口）

- **T1（coder，server 面）**：`server/cmd/wsprobe/` 新增 diag.go：`-scenario diag`（main.go 分叉处与 rendezvous 同式；忽略单设备 flags）。编排=注册→token→发起→GET#1 断言 in_progress+nat_type null→sleep 3s→GET#2 同断言→上报→GET#3 断言 completed+值回显（float 容差）。单测 diag_test.go：httptest 假 server 三态序列（in_progress/in_progress/completed）+ 全 assert 过；`go vet ./cmd/... && go test ./cmd/wsprobe/`（cwd=server/，GOCACHE=F:/workspaces/AeroFold/.gotmp/.gocache）。commit 于分支。
- **T2（编排者，实验）**：`go build -o ../.gotmp/wsprobe.exe ./cmd/wsprobe`（cwd=server/，产物落仓库根 .gotmp/——已存在且 .gitignore 已忽略）→ 公网直连尝试 `-api https://203-0-113-10.sslip.io -scenario diag` → 若连接层死（KI-018 形态）则回退 D-25 隧道形态（hosts 钉 `127.0.0.1 203-0-113-10.sslip.io`+`ssh -N -L 443:127.0.0.1:443 ecs-prod`，管理员 shell；跑毕撤 hosts 行+断隧道=清理项）。实录 stdout/stderr → `.caliber/exec/2026-09-28-u-p-02-residual-clearing/raw/t2-diag-*.{out,err}`；VERDICT=PASS 为过门。直连成功与否本身记为 KI-018 复测数据点（Go 栈形态）。
- **T3（编排者，docs）**：KI-020 行改判 closed——服务端链 Submit 闭环实证（T2 check_id+日期+实录指针）；自环恒 in_progress=上报驱动的契约预期；客户端体检面缺口不另开 KI（已有锚 TODO:29-30+AC-16 BLOCKED-IMPL）。
- **T4（编排者，电池+docs）**：三客户端各一记录（≤5 请求）：① `C:/Windows/System32/curl.exe -m 8 https://203-0-113-10.sslip.io/api/v1/health`（schannel 负控，期望切/超时，记错误形态）；② live_smoke `AEROFOLD_LIVE=1 cargo test --test live_smoke relay_handshake_loopback -- --nocapture`（PQ 产品面，期望绿；该测试无 #[ignore] 标记、门控=运行时 env 检查（live_smoke.rs:81），**禁用 -- --ignored**——否则过滤后 0 测试空跑 exit 0 假绿；--nocapture 同时保实录）；cargo 直调 stable 路径+五件套剥代理+CARGO_TARGET_DIR=.gotmp/rust-target；③ T2 已得的 Go 形态观察。KI-018 主行处置面重写：iroh 复测口径标废→「PQ 终局复测制度：触发=U-P-04 复验批 / 任一非 PQ 判别迹象变化；电池=①②③（本行 T4 实录为基线日 2）」；KI-018b 行尾追加复测实录（三形态+日期）。不新增 TODO 行（制度住 KI 行内）。
- **T5（编排者，docs）**：新建 `docs/runbooks/tool-assets.md`：七工具逐件四字段（用途一句/关键用法一行/出处单元/注意点）。数据源=tools/*/src/main.rs 或 *.go 模块头注释+既往 evidence（m7=m7-judge.sh+m7-snapshot.sh）；逐字收录两条 NOTE：① m7-judge 消费 relaypair 末行 JSON 时 close_code 失败行可为 `"NONE"`（D-21）；② relaypair `--rest-session` 修正面+quicprobe relay-candidates/--freeze-window-guest-write 两扩展（U-M2-08 T3/T6）。写毕关闭 TODO.md:16 行（closed+指针 tool-assets.md）。
- **T6（编排者，裁定+docs）**：FR-6.16 裁定=**延期 M3 产品化批**。TODO 新行（2026-09-28）：理由=P2 级/依赖 store last_active 离线计时+abandoned 状态+UI 清理面（recv 引擎现状无时间清理，partfile.rs 仅 finalize/崩溃恢复）/自用 MVP .part 手工清理可接受/U-P-03 bundle 优先；实现面预估≈2-3 天（store 扫描+状态+UI 提示）。SRS 不动。
- **T7（收口）**：result 五行 → collect → gate（CI server-ci 绿（server/** 必触发）；client-smoke 本单元无 client 面 diff=不触发，按 §6.5 如实记录即过门）→ 编排者 push+merge main → resume-note 更新。

## §6 验证总纲

1. T1：`go vet ./cmd/... && go test ./cmd/wsprobe/ -count=1` 绿；wsprobe `-scenario` 帮助含 diag。
2. T2：VERDICT=PASS 实录三件（out/err+GET 快照）；FORM_IN_PROGRESS=1（KI-020 形态复现于受控实验）。
3. T4：电池三记录齐（负控错误形态/PQ 绿/Go 观察）；live_smoke 过门判据=`relay_handshake_loopback ... ok`+`1 passed` 且输出含 `[live-loop]` 行（证明 env 门控生效非 skip，`skipped: set AEROFOLD_LIVE` 字样不得出现）。
4. docs diff 审：KI-020 closed+指针、KI-018 双行更新、TODO 两行闭合/新增、tool-assets.md 七件齐——全部带实证出处。
5. merge 后 server-ci（server/** 触发）+ client-smoke（若有 client 面无 diff 则不触发，如实记录）绿。

## §7 风险

- 公网 Go TLS 亦被切（若过滤器不认 Go 的 ClientHello）→ D-25 隧道回退已预案（先例 m2-08）；不重试公网超过一轮（§2 节制）。
- 限速 429（IP Check）→ sleep 61s 重试一次（u07 先例）；再红则记实录改隧道口跑。
- NUMERIC 读回形态不定（"12.5"/"12.50"）→ 断言 ParseFloat 容差（§4 已钉）。
- prod DB 脚印：+1 设备行+1 check 行/轮（U-M2-08 同量级先例，可接受；实验恰跑一轮不重复）。
- hosts/隧道清理遗忘 → T2 步内联清理清单，跑毕即验（`grep sslip C:/Windows/System32/drivers/etc/hosts` 空+隧道进程退）。

## §8 skill 映射

- T1=caliber:coder（实现）；彩排=caliber:plan-reviewer（confusion-hunt，本 plan）；独立审查=caliber:code-reviewer（T1 diff）；docs 面（T3-T6）=编排者直笔（docs 治理归编排者裁定）。

## §9 勘误表

- 彩排 FIX-FIRST（plan-reviewer 2026-09-28，agent_03d0bf20）四条已回写：①F1 T4② 原 `-- --ignored` 空跑假绿→改 `--nocapture`+`1 passed`+`[live-loop]` 判据（live_smoke.rs 无 ignore 标记实证）；②F2 T2 构建输出 `../../.gotmp` 越仓→`../.gotmp`（cwd=server/）；③F3 §1.1 分叉行号 159-172→183-187、§4 闭集行号 46-49→47-51；④F4 T7 client-smoke「双绿」措辞→「不触发=如实记录即过门」。
