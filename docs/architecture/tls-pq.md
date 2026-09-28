# TLS/PQ 装配——客户端传输安全单页（U-P-04 落档，2026-09-28）

> 域当前真相：客户端对外 TLS 形态与装配契约。历史归因与采样实录见 docs/known-issues.md KI-018/018b。

## 现状（单源）

- 客户端 TLS 栈 = **rustls + aws-lc-rs provider**，kx_groups = `[X25519MLKEM768, X25519]`（ML-KEM 混合组**置顶**）。
- 单源装配：`client/src-tauri/src/tls_pq.rs` `install_pq_provider()` —— aws_lc_rs default_provider 顶层替换 kx_groups 后 `install_default().ok()`。
- 消费点：产品 `lib.rs run()` 首行、e2e.rs、live_smoke 三入口——全部经此单源。

## 装配契约（铁律）

- **新 TLS 消费点必须先 `install_pq_provider()`**：crate 同时启用 ring+aws_lc_rs 双 feature 时 `ClientConfig::builder()` 走 `from_crate_features()` 歧义路径会直接 panic（tungstenite 建连即炸）；未装 provider 的默认 ring 形态会被公网入口切断（见下）。
- QUIC 面（quinn/ring 显式 provider）**不在此列**——经裁定不动（U-P-00 ruling）。

## 环境事实（阿里云公网入口，2026-09-28 终局归因）

- 入口防护层键控 **TLS ClientHello 的 key_share PQ 形态**：PQ 混合组客户端放行（OpenSSL 3.5.5 / Chrome / Go 1.27.1 默认 / 本产品 rustls+aws-lc-rs 四维实证），无 PQ 组客户端被切（schannel 实证 0.09-0.14s；rustls-ring 实录 0.16-0.33s；LibreSSL/WSL OpenSSL 3.0=连接层断无 HTTP 状态码，时序未采样——形态定性见 KI-018b）。
- 击杀形态=入口侧伪造源地址 RST（宿主 ACK 后 25-56μs），实例内零痕迹；持续探测有源 IP 升级黑洞行为——复测节制=每客户端 ≤5 请求。
- 复测制度与基线实录：KI-018 行处置面（基线日 2/3 形态一致=稳定）。

## 指针

- 实现：client/src-tauri/src/tls_pq.rs
- 归因全文与昭雪记录：docs/known-issues.md KI-018/KI-018b；教训=docs/learnings/2026-09-28-e2e-blocked-env-attribution.md
- 复验资产：client/src-tauri/tests/live_smoke.rs（AEROFOLD_LIVE=1）+ wsprobe -scenario diag（Go 维度）
