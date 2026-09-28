# U-P-01 AC 实化批 plan（caliber ML · aerofold-proof 单元 1/4）

- 日期：2026-09-28；分支 `2026-09-28-u-p-01-ac-realization`（基于 main 81c1c59）
- brief `.campaign/program/U-P-01-brief.md`；台账 `.caliber/exec/2026-09-28-u-p-01-ac-realization/progress.md`；门证据 `.campaign/evidence/proof/p01-ac-realization.md`

## §1 对齐快照

**目标重推**：acceptance/ 36 骨架中 MVP 子集（01/02/03/04/05/06/07/08/09/10/11/12/16/20/36）实化为真跑自动化检查——probe() 从 NotImplementedError 变为调用真实测试面/静态断言并如实三态；run_all 重跑产 last-run.txt 翻正；CI 增 client-smoke job（Rust workspace 构建+测试+AC product-class 子集）。结构性不可达如实归档（BLOCKED-ENV=真网类[入口防护拦截 rustls，KI-018b 终局+工单挂起]；BLOCKED-IMPL=未实现面[AC-11 锁定/AC-16 体检，T0 复核判定]）。

**道层**：AC probe 禁伪造绿（探针必须真跑测试/真做断言，跑不过=FAIL 如实）；三态判定禁美化（BLOCKED-ENV/BLOCKED-IMPL 必须有出处行——KI/TODO/源码缺失点）；CI job 禁假绿（ ACTIONS 语法本地验证+push 后 gh run 实跑绿才算）。失败形状 = probe 里塞 sleep/echo 假装通过、CI job 只编译不跑、BLOCKED 归档无出处。

**前提**：①run_all.py runner 契约在案（exit 0/1/3/4 四态，--out/--registry 参数，恒 36 行）；②引擎/壳/服务端测试面已在（workspace 187/0、server tests、src-tauri 85/0）；③e2e 件四子命令在（examples/e2e.rs，loop 档不涉网可 CI 跑）；④AC-01/02 真网档被入口防护阻断=KI-018b 终局归因（工单已提交用户侧）。

## §2 GC

GC-A 白名单：acceptance/**（ac-*.py/run_all.py/last-run.txt）、.github/workflows/**（增 client-smoke job 或新文件）、docs/{TODO,known-issues,learnings,plans/本 plan}、.campaign/.caliber 账本面豁免；**禁碰**：server/src、crates/、client/（src 与前端）、tools/、wire/。若 probe 需要 e2e 件加参数（如 AC-07 多文件）=**先停手报备裁定**（examples 属上单元资产，本单元只调用不修改）。
GC-B 验证闸：run_all 36 行全出且态分布符合 binding table 预期（product-class 全 PASS）；cargo 三闸（workspace 187/0 不漂；src-tauri 不涉改动）；go test ./... 零回归（server 不改=恒绿，跑一遍存证）；CI 语法验证（actionlint 或 yaml parse）+push 后 gh run 绿（编排者终审）。
GC-C probe 纪律：每 probe 注明绑定物（测试名/过滤器/静态断言点）；**probe 内部 subprocess timeout ≤100s**（run_all 外层 120s 硬限，超时如实 FAIL/TIMEOUT 摘要）；产出单行摘要入 last-run；python 零新依赖（标准库 subprocess/json/re）；**probe 调用常量表（T0 落 §9）**：cargo 直调 `C:/Users/Administrator/.rustup/toolchains/stable-x86_64-pc-windows-msvc/bin/cargo.exe`（火绒拦 shim 先例）+env CARGO_TARGET_DIR=F:/workspaces/AeroFold/.gotmp/rust-target（热缓存共享）+src-tauri 面 `--manifest-path ../client/src-tauri/Cargo.toml`（cwd=acceptance/ 起）+go 面 cwd=server/+GOCACHE=F:/workspaces/AeroFold/.gotmp/.gocache。

## §3 Review Focus

1. probe 是否真跑（grep 禁 NotImplementedError 残留/product-class 脚本禁恒返回常量）；2. 三态出处（BLOCKED 类必有 KI/TODO/源码锚）；3. binding table 与实际测试名一致（T0 校准后落 plan §9）；4. CI job 真跑测试面非只 build；5. AC-02/05/06 引擎级绑定 vs 真网档归 runbook 的边界不混。

## §4 契约矩阵

- **C-1 binding table（probe→证据绑定；测试名以 T0 校准后 §9 表为准，本行仅意图描述）**：AC-01 真网 e2e→BLOCKED-ENV（KI-018b 入口防护；probe=env_ok 内验证 runbook 与 e2e 资产在位+引 KI 锚——**允许改写 network 类骨架的 env_ok 使资产检查先行**）；AC-02 5GB 续传→引擎级 `cargo test -p aerofold-recv`（resume/bitmap/crash 过滤器）绿，**单行态=PASS（引擎级），真网维度写入摘要行**「PASS(engine-level; 真网档→runbooks/e2e-three-network-matrix.md)」；AC-03 零存储→server 测试绿+窄静态断言（**范围/模式/期望匹配数由 T0 校准落 §9，禁自造**）；AC-04 离线门控→壳层 presence 测试绿（实名 reconnect_emits_offline_online 等，T0 校准）；AC-05→aerofold-recv 续传子集绿；AC-06→crash/.part 恢复子集绿；AC-07 九文件→引擎多文件 interop 测试绿（若 e2e 需改=报备）+UI 无卡顿=人工注记；AC-08→server allowlist integration（**判绿=解析 `go test -v -tags=integration` 输出 `--- PASS` 行数>0，SKIP/无输出≠PASS→如实 BLOCKED-ENV（本地无 PG/Docker；CI integration job 为真跑面），禁以退出码判绿**）；AC-09→server keys+client keyring 绿（同 AC-08 判绿法）；AC-10→keyring decide/rotate 绿；AC-11→T0 复核（预期 BLOCKED-IMPL：server 无 attempt-lockout 实现）；AC-12→send 镜像缓存恢复测试绿（scenario4_source_moved_resumes_from_mirror_cache）；AC-16→BLOCKED-IMPL（**骨架 env_ok 改造授权：network→product 类改写**，出处 FR-9 体检面挂起 TODO 2026-09-27 两行）；AC-20→strict_direct punch 预算测试绿（T0 定名：近名 race_window_exhaustion_maps_punch_timeout 等，**无则走 R-1 降 BLOCKED-IMPL**）；AC-36→fpx/E2E 信道复用测试绿（punch_fpx_quic_run_send_full_ring）。**结构项现状勘误：24/28 已是 PASS（非 BLOCKED-ENV），维持不动；13/14/21/27/31 五条 BLOCKED-ENV 维持；15/17/18/19/22/23/29/30/32-35 network 类维持 BLOCKED-ENV 不动；25/26 local PASS 维持**。
- **C-2 impl_ok 重写**：产品在场判定=cargo metadata 可解析 workspace+`cargo build --example e2e` 产物存在（**编译级判定，单次构建共享；禁每 probe 真跑 e2e**——真执行留 CI 段一次）。
- **C-3 run_all+last-run.txt**：`python run_all.py --out acceptance/last-run.txt --registry acceptance/ac-registry.yaml`（registry 同步回写）；36 行期望态=以现 last-run.txt 为基线，本批预期变更：product-class 15 条按 C-1 桶（02/03/04/05/06/07/10/12/20/36→PASS【07=scenario5_multi_file 2 文件降级语义+摘要注记 9 文件/UI 人工档】，01/08/09/11→BLOCKED-ENV【11=T0 反转裁定：ratelimit.go 实现在场，TestBackoffFor engine-level 绿+CI integration 真跑面；08/09=本机 SKIP 形态】），16→BLOCKED-IMPL；**其余 21 条维持基线态不动**（含 24/28 PASS 与 15/17/18/19/22/23/29/30/32-35 BLOCKED-ENV）。GC-B 态分布断言按此逐行核。
- **C-4 CI client-smoke job**：.github/workflows/ 增 job（ubuntu-latest；dtolnay/rust-toolchain@stable+actions/cache；**前置 `actions/setup-node`+`cd client && npm ci && npm run build` 产 dist（generate_context! 编译期要求，gitignore 排除——U-R-04 教训）**；段一 workspace：`cargo fmt --check`+`cargo clippy --workspace --all-targets -- -D warnings`+`cargo test --workspace`；段二 `cd client/src-tauri && cargo test`+`cargo run --example e2e loop --out /tmp/e2e-out`（--out 必填；判据=终报 JSON result=="ok"）；段三 AC：`python acceptance/run_all.py --out ...`（runner 恒 exit 0 设计兼容 CI；断言 PASS 行数下限=T0 校准值，grep 机检）。**T2 前置：本机先跑 fmt/clippy 存证，红→停手报备裁定（GC-A 禁碰 crates/ 与 CI 门死锁风险）**。
- **C-5 非目标**：真网 e2e 翻绿（入口防护处置=U-P-00 PQ 推广+KI-021 修复独立线）；uTLS/PQ 客户端栈（U-P-00 域）；体检面实现；AC-11 锁定实现。

## §5 任务序列

- T0：binding table 校准（coder 逐 AC 核实测试过滤器真名+实跑绿一遍；AC-11/16 复核；产出=校准表落 plan §9 勘误）。
- T1：C-1/C-2 实化（15 AC probe+impl_ok 重写；本地 run_all 全量出 36 行）。
- T2：C-3 last-run 翻正落盘+C-4 CI job 增补+语法验证。
- T3：登记批（KI-018b 联动注记/learnings/TODO AC 面）。
- T4：独立审查（caliber:code-reviewer 审 acceptance/ 变更+CI）→fix loop。
- T5：门证据+result+gate+push+merge（CI run 绿=编排者 gh run watch 终审）。

## §6 验证总纲

run_all 36 行态分布断言（T0 校准表为准）；workspace 187/0；go test ./... 存证绿；CI run 实绿（run id 入证据）；白名单两段式（81c1c59 基线）。

## §7 风险

R-1 T0 校准发现绑定测试缺失（某 AC 无可绑测试面）→该 AC 降 BLOCKED-IMPL+TODO 行，禁造假绑定；R-2 CI 时长（Rust 冷缓存 ~15-25min）→缓存配置+非阻塞备注（首跑红则修 workflow 不改闸）；R-3 e2e loop 在 CI 无网环境可跑性（memory pair 不涉网=应可跑，若 CI 沙箱禁=改 CI 断言面并注记）；R-4 probe 超时挂死（subprocess timeout 全兜底）。

## §8 skill 映射

T0/T1（verification-before-completion：probe 必真跑）/T2（CI 落盘纪律）/T3-T5（登记与门）。

## §9 勘误

| # | 位置 | 原文 | 修正 | 来源 |
|---|---|---|---|---|
| 1 | §4 C-1 | network 类 AC（01/16/20/36）骨架 env_ok 先行 exit 3，probe 永不执行——改造未授权 | 授权改写 env_ok/ENV_CLASS（AC-01 资产检查入 env_ok；AC-16 改 product 出 BLOCKED-IMPL；AC-20/36 改造后跑引擎级测试） | 彩排 F1 |
| 2 | §4 C-1/C-3 | AC-02 双桶矛盾（引擎级 PASS vs 02 归 BLOCKED-ENV） | 单行态=PASS（引擎级），真网维度写摘要行 | 彩排 F2 |
| 3 | §4 C-3 | 态分布公式与现状错认（24/28 实为 PASS） | 改以现 last-run 为基线的逐行期望表 | 彩排 F3 |
| 4 | §4 C-1 | go integration skip+exit 0=假绿 | 判绿=解析 `--- PASS` 行数，SKIP→BLOCKED-ENV | 彩排 F4 |
| 5 | §4 C-4 | CI 无 dist 必炸 | setup-node+npm ci+build 前置 | 彩排 F5 |
| 6 | §2 GC-C | 超时值未钉（外层 120s 硬限） | probe 内部 ≤100s | 彩排 F6 |
| 7 | §4 C-2 | impl_ok「e2e loop 可跑」语义未钉 | 编译级判定+单次共享，真执行留 CI | 彩排 F7 |
| 8 | §4 C-4 | `-p aerofold-...` 省略名/loop 缺 --out | 写死 `cd client/src-tauri && cargo run --example e2e loop --out <dir>` | 彩排 F8 |
| 9 | §4 C-4 | 存量 fmt/clippy 绿否未验证即设 CI 门 | T2 前置本机存证，红→报备 | 彩排 F9 |
| 10 | §4 C-3 | run_all 未带 --registry | 补 `--registry acceptance/ac-registry.yaml` | 彩排 F10 |
| 11 | §4 C-1 | T0 校准结果无指针 | C-1 行首加「以 T0 校准后 §9 表为准」 | 彩排 F11 |
| 12 | §2 GC-C | probe 调用常量缺失 | 常量表入 GC-C（cargo 直调/manifest-path/GOCACHE） | 彩排 F12 |
| 13 | §4 C-1 | AC-03 静态断言无判据 | 范围/模式/期望数 T0 校准落 §9 追加行 | 彩排 F13 |
| 14 | §4 C-1/C-3 | AC-11 预设「server 无 attempt-lockout 实现→BLOCKED-IMPL」 | **反转**：实现在场（server/internal/ratelimit/ratelimit.go，lockouts+auth_attempts，已接 httpapi router）→改绑 ratelimit 测试面，态随 AC-08 同法（详见下方校准表 AC-11 行） | T0 实证 |
| 15 | §4 C-1/C-3 | AC-07 预设「引擎多文件 interop 测试」存在；AC-36 引名 `punch_fpx_quic_run_send_full_ring` | AC-07 recv 侧 8 场景全单文件、严格面不存在（BLOCKED-IMPL 候选，待裁定）；AC-36 实名=`strict_direct_loop_punch_fpx_quic_run_send_full_ring`（缺 `strict_direct_loop_` 前缀）。两行裁定后回写 C-3 期望表 | T0 实证 |

### T0 校准表（2026-09-28，15 行 binding 实名+实跑存证）

实跑环境常量按 §2 GC-C（cargo 直调+CARGO_TARGET_DIR=.gotmp/rust-target+剥代理 env -u；go 面 cwd=server+GOCACHE=.gotmp/.gocache）。三态缩写：E=PASS(engine-level)、ENV=BLOCKED-ENV、IMPL=BLOCKED-IMPL。

| AC | 绑定物类型 | 绑定实名（确切测试名/过滤器/断言定义） | 实跑结果 | 三态预期 |
|---|---|---|---|---|
| 01 | 资产在位+静态盘点 | `docs/runbooks/e2e-three-network-matrix.md` 在位；`client/src-tauri/examples/e2e.rs` 在位；现构建 `cargo run --example e2e`（无参）出 USAGE 四子命令 loop/selfloop/sender/receiver（dispatch e2e.rs:1499-1504）+exit 2；KI 锚=docs/known-issues.md:28 | 绿（构建+USAGE 实跑） | ENV 维持（env_ok 资产检查先行可行） |
| 02 | 引擎级集成测试 | `cargo test -p aerofold-recv --test recv_loop scenario2_interop_resume_fills_only_missing`（recv_loop.rs:391）；send 侧 `-p aerofold-send --test push_ack_loop scenario4_source_moved_resumes_from_mirror_cache`（push_ack_loop.rs:533）；单测 session::tests::resume_state_bitmaps_from_store | 绿（recv 41 单测+8 场景+6 向量；send 32 单测+9 场景全绿） | E，真网维度入摘要行（勘误 2 口径） |
| 03 | 静态断言+go 测试 | 断言：范围=`server/` 全树 *.go（含测试，无 vendor，强于原议 internal/relay）；模式=`grep -E "os\.Create\|os\.CreateTemp\|os\.OpenFile\|os\.WriteFile\|ioutil\.WriteFile"`；期望命中=0（实测 0；唯一近形 TestKeysCreateTempTTLValidation 为函数名子串非调用点）；`go test ./...` 全 ok | 绿（0 命中+测试全绿） | PASS |
| 04 | src-tauri 单测 | `cargo test --manifest-path ../client/src-tauri/Cargo.toml --lib presence::`（5 个）：presence.rs:453 reconnect_emits_offline_online、:491 challenge_401_emits_offline_and_errors、auth_frame_flat_three_keys_verifiable、heartbeat_interval_bounded、ws_url_derivation | 绿（lib 77/0 含 presence 5） | PASS |
| 05 | 引擎级续传/位图子集 | recv `scenario2_interop_resume_fills_only_missing`；push_ack_loop.rs:401 `scenario2_bitmap_intersection_sends_only_missing`；单测 session::tests::resume_state_bitmaps_from_store + store::tests::bitmap_and_contiguous_hole_form | 绿 | E |
| 06 | 引擎级 crash/.part 子集 | `-p aerofold-recv` scenario6_interop_part_crash_window_resume_overwrites_safely（recv_loop.rs:706）；partfile::tests::crash_window_part_persists_and_reopen_overwrite_is_idempotent；session::tests::recovery_final_present_part_missing_commits_verified + recovery_verified_idempotent_rename_and_skip | 绿 | E |
| 07 | 引擎多文件测试 | recv_loop.rs 8 场景全单文件（make_source 单 "a.bin" manifest）——多文件 interop 严格面**不存在**；最接近=push_ack_loop.rs:646 scenario5_multi_file_window_independent_and_id_order（2 文件、send 侧 fake receiver） | 部分绿/严格面不存在 | IMPL 候选（R-1）；备选=绑 scenario5 降级语义 E+摘要注记「9 文件/recv-interop 维度无测试面」——**报编排者裁定** |
| 08 | go integration | TestAllowlistCRUDAndAllows / TestAllowlistFingerprintValidation / TestAllowlistPaginationAndCursor（allowlist_integration_test.go:38/113/151）+ TestAllowlistLastDeliveredAtFollowsSessions（sessions_integration_test.go:759）；本机无 PG → 实测输出 `--- SKIP: TestX (0.00s)`（勘误 4 形态） | SKIP（4/4） | ENV（CI integration job 真跑面；判绿=`--- PASS` 行数>0） |
| 09 | go integration+src-tauri 单测 | keys 9 个（keys_integration_test.go）：TestKeysCreateFixedShape / TestKeysCreateTempTTLValidation / TestKeysListRuleH / TestKeysRotateGraceAndImmediate / TestKeysSixthFixedConflict / TestKeysDeleteRevokeLifecycle / TestKeysUnauthenticated / TestKeysListBadCursor400 / TestKeysAuditRowCountsOverWire；client keyring：fetch_current_filters_mixed_list / rotate_key_body_shapes_and_response_parse / create_key_bootstrap_body_and_parse / create_key_ttl_clamped_to_server_range | SKIP（9/9）+绿（client 4） | ENV（server 侧随 AC-08 同法；client 单测绿入摘要行） |
| 10 | src-tauri 单测 | `cargo test --manifest-path ../client/src-tauri/Cargo.toml --lib keyring::`（15 个）：decide_paused_wins_over_rotation_window / decide_no_key_rotates_with_grace / decide_renew_window_boundary_and_clamp_min / decide_short_ttl_key_waits_half_ttl / decide_renew_window_is_min_of_ahead_and_half_ttl / decide_wait_clamped_and_elapsed_deducted / decide_fixed_and_non_active_wait / rotate_key_body_shapes_and_response_parse / create_key_bootstrap_body_and_parse / create_key_ttl_clamped_to_server_range / fetch_current_filters_mixed_list / fetch_current_empty_list_returns_none / pause_flag_and_plaintext_cache_round_trip / ttl_remaining_parse_and_saturation / ttl_target_from_settings_minutes_scale | 绿（15/15） | PASS |
| 11 | go 单测+integration（**反转**，勘误 14） | 单测 TestBackoffFor（ratelimit_test.go，无 build tag）；链路面=ratelimit_integration_test.go 4 个 TestDeviceLockWithin59sWindow / TestNewFailureAfter61sNotInOldWindow / TestDeviceDimCountsOnlyFailures / TestIPWindowCountsAllAttempts + httpapi/ratelimit_integration_test.go:85 TestDeviceLockoutChain | 绿（TestBackoffFor PASS）+SKIP（5/5 链路） | 修正预设：非 IMPL；单行态=AC-08 同法 ENV（CI integration 真跑），TestBackoffFor 绿作 engine-level 注记 |
| 12 | 引擎级集成测试 | `cargo test -p aerofold-send --test push_ack_loop scenario4_source_moved_resumes_from_mirror_cache`（push_ack_loop.rs:533，plan 疑问「push_ack_loop.rs?」证实） | 绿 | E |
| 16 | 出处锚（无绑定面） | docs/TODO.md 行首锚「Layer B 探针发起侧」起两行（2026-09-27，Layer B 探针发起侧+FR-9.1-9.14 体检面挂起）在位（不钉行号，免 TODO 行漂移） | 出处成立 | IMPL 维持（env_ok 改 product 类出此态，勘误 1 授权） |
| 20 | src-tauri 单测 | src/strict_direct.rs:961 race_window_exhaustion_maps_punch_timeout + :1022 punch_candidates_error_maps_punch_timeout（plan「近名」实为正名在位） | 绿（lib 77/0 内） | PASS（R-1 降级不触发） |
| 36 | src-tauri 集成测试 | `cargo test --manifest-path ../client/src-tauri/Cargo.toml --test strict_direct_loop strict_direct_loop_punch_fpx_quic_run_send_full_ring`（tests/strict_direct_loop.rs:268，实名带前缀，勘误 15） | 绿（1/1） | PASS |

T0 附带实证：workspace 面 `cargo test -p aerofold-recv -p aerofold-send` 全绿（55+41）；`go test -v -tags=integration` 本机 SKIP 形态逐行存证（AC-08/09/11 判绿法按勘误 4）；意外发现——.gotmp/rust-target/debug/examples/ 存留陈旧 harness 壳 e2e-*.exe（打 libtest help 非真 e2e），C-2 impl_ok 的「e2e 产物存在」判定须以 `cargo build --example e2e` 现构建产物为据，禁读陈旧哈希件。