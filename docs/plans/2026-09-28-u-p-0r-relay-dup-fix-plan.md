# U-P-0R relay 2x 误报修复 plan（caliber ML · aerofold-proof）

- 日期：2026-09-28；分支 `2026-09-28-u-p-0r-relay-dup-fix`（基于 main f4da9ab）
- 台账 `.caliber/exec/2026-09-28-u-p-0r-relay-dup-fix/progress.md`；门证据 `.campaign/evidence/proof/p0r-relay-dup-fix.md`

## §1 对齐快照

**目标重推**：KI-021 改判后的轻量修复——①e2e 件 `assert_integrity` 口径修正（`bytes_total`=引擎「含再确认」口径，session.rs:236-241 设计行为；断言应为 `files_verified==want_files && bytes_total>=want_bytes`，差额=重传，非失败）；②真链复验三档（8MiB 判定/64MiB relay 吞吐=WAL+FULL TODO 行消费/strict 16MiB）；③KI-021 重分类（harness 断言口径 bug 关闭）+sender 2x 全量重推带宽浪费另登记 TODO（真网 RTT 下每分片恰两发——疑 push 循环不待 ACK 窗口设计，M3 优化档裁定）。

**道层**：禁动引擎语义（bytes_total 口径是引擎设计，report.rs:5 注释在案——改的是 e2e 消费面）；真链三态如实；64MiB 若 RetriesExhausted 如实记（吞吐行只记成功档）。

**前提**：①PQ 已入产品（f4da9ab）；②e2e 件在 main（含 fix loop 03abbd9）；③m2relay restart 策略已部署。

## §2 GC

GC-A 白名单：client/src-tauri/examples/e2e.rs、docs/runbooks/e2e-three-network-matrix.md（**码表/schema 联动：§0:22 终报 schema 行加 retransmit_bytes+§5.3 增 FILES_UNVERIFIED 行并修 INTEGRITY_MISMATCH 语义行**）、docs/{TODO,known-issues,plans/本 plan}、.campaign/.caliber 豁免；禁碰：crates/（引擎口径不动）、server/、src-tauri/src/、client/src/。
GC-B 验证闸：src-tauri 三闸（fmt/clippy --all-targets -D warnings/test）；loop 档回归绿；真链 8MiB 判据=result:"ok"；64MiB ok 则记 mbps；strict 如实三态。

## §4 契约

- **C-1 断言修正**：`assert_integrity` 加 `strict_bytes: bool` 参——**loop 调用点传 true（恒等）**（内存对传无重传，多计型缺陷不得被掩盖）、selfloop relay/strict 两涉网调用点传 false（`bytes_total>=want_bytes`）；files 维度恒等不分档，失败专用新码 `FILES_UNVERIFIED`；`INTEGRITY_MISMATCH` 语义收窄=files 过但字节下界不达（防御位）。终报加 `retransmit_bytes: u64`（=bytes_total-want，**恒在字段，非 assert 路径一律 0**；ok_report/fail_report 签名随之加参）——runbook §0 schema 行/§5.3 码表同步（GC-A 白名单内）。
- **C-2 真链三档**（编排者跑）：cwd=client/src-tauri；cargo 直调 `C:/Users/Administrator/.rustup/toolchains/stable-x86_64-pc-windows-msvc/bin/cargo.exe`；env=CARGO_TARGET_DIR=F:/workspaces/AeroFold/.gotmp/rust-target+剥代理五件套（env -u http_proxy https_proxy HTTP_PROXY HTTPS_PROXY all_proxy 及大写 ALL_PROXY）；命令：`cargo run --example e2e selfloop --mode relay --size-mib 8 --out F:/workspaces/AeroFold/.gotmp/e2e-0r-a`（判定 result:"ok"）→ 同形 `--size-mib 64`（吞吐=mbps 入 TODO WAL+FULL 行）→ `--mode strict --size-mib 16`（三态如实）。
- **C-3 登记**：KI-021 关闭（改判=断言口径 bug，附 session.rs:236 锚）；TODO 新行=sender 2x 重推带宽优化（M3 档裁定）；TODO WAL+FULL 吞吐行=64MiB 实测值或如实保留。

## §5 任务序列

T0：C-1（coder 单 commit）→三闸+loop 回归；T1：C-2 三档（编排者）；T2：C-3 登记+证据+result+gate+push+merge（审查豁免论证：改动面=断言函数一址+终报字段，彩排本 plan 代审——**不豁免，走轻量审查**）。

## §7 风险

R-1 64MiB 真网长传断（RetriesExhausted）→如实+吞吐行保留 open；R-2 断言改宽漏真缺陷→**strict_bytes 分档机制**（loop 恒等=多计型缺陷仍被 loop 档抓住；涉网档 files 维度恒等不放宽）。

## §9 勘误

| # | 位置 | 原文 | 修正 | 来源 |
|---|---|---|---|---|
| 1 | §4 C-1/R-2 | 「>=通用」与「loop 保留恒等」机制矛盾 | strict_bytes 参数分档（loop=true 恒等/涉网=false 下界） | 彩排 F1 |
| 2 | §2 GC-A | 白名单漏 runbook（码表/schema 联动过期） | 补 runbook+T2 联动子步 | 彩排 F2 |
| 3 | §4 C-1 | retransmit_bytes 取值未定义 | u64 恒在，非 assert 路径 0；report 签名加参 | 彩排 F3 |
| 4 | §4 C-2 | 「剥代理」无展开 | cwd/直调路径/env 五件套/命令原文 | 彩排 F4 |