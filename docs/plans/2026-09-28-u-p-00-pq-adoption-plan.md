# U-P-00 PQ 产品面推广 plan（caliber ML · aerofold-proof 单元 0）

- 日期：2026-09-28；分支 `2026-09-28-u-p-00-pq-adoption`（基于 main）
- brief `.campaign/program/U-P-00-brief.md`；台账 `.caliber/exec/2026-09-28-u-p-00-pq-adoption/progress.md`；门证据 `.campaign/evidence/proof/p00-pq-adoption.md`

## §1 对齐快照

**目标重推**：spike（8a2072a）已验证的 PQ 配方从 dev-dependencies 推广到产品面——客户端 TLS 栈（REST/reqwest+WSS/tungstenite 共用的进程默认 provider）换 aws-lc-rs 且 `kx_groups=[X25519MLKEM768, X25519]` 置顶，解 KI-018b「产品公网不可达」（阿里云入口按 key_share 键控放行）。**用户 2026-09-28 已批准全量推广**。

**道层**：只动 TLS provider 装配面，禁协议/业务逻辑改动；QUIC 面（transport-quic 显式 ring provider）**裁定不动**（不经该过滤器）；验证判据=blocked-env 形态消失（register/pair/offer/WSS attach 真通），传输完整性归 KI-021 不在本单元；真实链路结果如实三态。

**前提**：①spike 8a2072a 配方与构建零坑实证（aws-lc-rs 1.18.1 冷构建 3m13s）；②reqwest 0.12.28/tungstenite 0.30.0 均取 CryptoProvider::get_default() 进程默认（源码级已核）；③服务器健康+ECS 栈已恢复（restart 策略小修 51f813d 部署中）。

## §2 GC

GC-A 白名单：client/src-tauri/{Cargo.toml,Cargo.lock,src/lib.rs,src/tls_pq.rs（取共享模块路线时）,examples/e2e.rs}、docs/{TODO,known-issues,learnings,plans/本 plan}、.campaign/.caliber 豁免；**禁碰**：crates/（含 transport-quic 的 ring——裁定不动）、server/、client/src/（前端）、wire/。
GC-B 验证闸：workspace 187/0；src-tauri 三闸（fmt/clippy --all-targets -D warnings/test）；真链判定=`e2e selfloop --mode relay --size-mib 8` 剥代理跑，**判据收紧=result:"ok"，或 result:"error" 且 errors 恰为 ["INTEGRITY_MISMATCH"]（完整性归 KI-021）；其余任何 error 码（Upgrade/Handshake/Io/Timeout 等）=网络面未修复不算过**；产品装配冒烟=`cd client/src-tauri && cargo check --lib` 绿+前端零改动；QUIC 零改动验证=`git diff main...HEAD --stat -- crates/` 输出为空（三点式基线，非工作树 diff）；回滚配方=git revert 单笔。
GC-C 纪律：provider 装配点必须在任何网络调用前（lib.rs run() 首行，注释说明 why=KI-018b）；禁在 crates/ 侧加 provider 装配；Cargo.lock 随解析产物提交。

## §3 Review Focus

1. 装配点唯一且最早（禁散装多处 install_default）；2. dev-dep spike 残留收编干净（examples 的 dev-dep rustls 与产品 dep 合并后无版本漂移）；3. QUIC 面零改动验证（transport-quic diff 必须为空）；4. 真链判定三态如实；5. kx_groups 序=[MLKEM768, X25519]（次位 HRR 回落）且注释引 KI-018b。

## §4 契约矩阵

- **C-1 产品装配**：`client/src-tauri/src/lib.rs` `run()` 首行（tauri::Builder 链之前）调 `tls_pq::install_pq_provider()`；Cargo.toml [dependencies] rustls 终态行逐字=`rustls = { version = "0.23", default-features = false, features = ["logging", "std", "tls12", "ring", "aws_lc_rs"] }`（src-tauri 独立 workspace 不继承根表——禁 workspace=true 语法；与现有产品行同基座追加 aws_lc_rs）。
- **C-2 spike 收编**：新建 `src/tls_pq.rs`：`pub fn install_pq_provider()`（aws_lc_rs default_provider + `kx_groups=vec![X25519MLKEM768, X25519]` 置顶 + install_default，注释引 KI-018b）；lib.rs `pub mod tls_pq;`+run() 首行调用；e2e.rs 装配段改引共享函数。dev-dependencies **仅收敛 rustls 一项**（产品 dep 已含 aws_lc_rs）；env_logger 保留（e2e 在用）。
- **C-3 真链验证**：e2e selfloop relay 8MiB（判据见 GC-B）+ strict 档（预期 punch_timeout 环境面如实）+ 服务器侧 m2relay 日志佐证（attach 记录）。
- **C-4 登记**：KI-018b 补「产品面已推广」行；learnings 配方一条（key_share 键控+置顶教训）；TODO PQ 行关闭。

## §5 任务序列

T0：C-1+C-2（coder，单 commit）；T1：C-3 真链验证（编排者跑+归档）；T2：独立审查（code-reviewer）→fix loop；T3：C-4 登记+门证据+result+gate+push+merge。

## §6 验证总纲

GC-B 全项；QUIC diff 空；真链终报归档；审查双 verdict；白名单两段式（main 基线）。

## §7 风险

R-1 aws-lc-rs 入产品依赖后 Tauri bundle 构建时长/工具链（cmake）——`cargo check --lib`+tauri 构建面验证，炸=登记+回退裁定；R-2 e2e 真链被 KI-021 遮蔽（INTEGRITY_MISMATCH）——判据已分立（网络面 vs 完整性面）；R-3 网络抖动误判——剥代理 env+重跑一次复核。

## §8 skill 映射

T0（TDD：装配点单测可省——无逻辑分叉，以 e2e 真链为准）；T1（verification-before-completion）；T2-T3（登记与门）。

## §9 勘误

| # | 位置 | 原文 | 修正 | 来源 |
|---|---|---|---|---|
| 1 | §4 C-1 | 「version=workspace 钉版」——src-tauri 独立 workspace 够不着根表，字面 cargo 报错 | 终态行逐字（0.23+五 feature 基座+aws_lc_rs） | 彩排 F1 |
| 2 | §2 GC-A | 白名单未含 C-2 要新建的 src/tls_pq.rs（契约自相矛盾） | 白名单补 src/tls_pq.rs | 彩排 F2 |
| 3 | §2 GC-B | 「不再 blocked-env 即算修复」反向假绿（relay 段 error 不属 blocked-env 也会字面过） | 收紧=ok 或恰 INTEGRITY_MISMATCH，其余 error=未修复 | 彩排 F3 |
| 4 | §4 C-2 | dev-deps「项」未限定（env_logger 会被误删） | 仅收敛 rustls，env_logger 保留 | 彩排 F4 |
| 5 | §2/§6 | check/QUIC diff/tauri 构建三处无确切命令 | cd client/src-tauri 前缀+三点式 diff+命令全形 | 彩排 F5 |
