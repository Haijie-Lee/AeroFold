//! relayprobe — iroh 自定义中继建连 + QUIC 地址发现（QAD）反射探针。
//!
//! stdout 契约（plan §5，末行单行 JSON）：
//! 成功 `{"ok":true,"relay_url":…,"version_negotiated":…,"relay_connected":true,
//!        "home_relay":…,"qad_observed_addrs":[…],"direct_addr_count":N,"elapsed_ms":N}`，exit 0；
//! 失败 `{"ok":false,"error":"…"}`，exit 1。

use std::{
    path::{Path, PathBuf},
    process,
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use clap::Parser;
use iroh::{Endpoint, RelayMap, RelayMode, RelayUrl, Watcher, endpoint::presets, tls::CaTlsConfig};
use serde_json::json;
use webpki_types::{CertificateDer, pem::PemObject};

/// §5 契约：默认 timeout 20
const DEFAULT_TIMEOUT_SECS: u64 = 20;
/// relay 连上后等 QAD 反射地址收敛的空闲窗：地址集窗内不再增长即提前收口
const QAD_SETTLE_IDLE: Duration = Duration::from_millis(2500);
/// 地址集轮询间隔
const ADDR_POLL_TICK: Duration = Duration::from_millis(200);

#[derive(Debug, Parser)]
#[command(
    name = "relayprobe",
    about = "iroh custom-relay connect + QUIC address discovery (QAD) probe"
)]
struct Args {
    /// Relay URL to probe, e.g. https://203-0-113-10.sslip.io
    #[arg(long)]
    relay_url: RelayUrl,

    /// Overall probe timeout in seconds
    #[arg(long, default_value_t = DEFAULT_TIMEOUT_SECS)]
    timeout_secs: u64,

    /// PEM file with the CA root(s) to trust for relay TLS (replaces system roots)
    #[arg(long)]
    root_cert: Option<PathBuf>,
}

#[tokio::main]
async fn main() {
    let args = Args::parse();
    match run(&args).await {
        Ok(report) => {
            emit(&success_json(args.relay_url.clone(), &report));
            // 硬退出：跳过 Endpoint 析构与后台任务回收，保证契约 exit code 且进程不悬挂
            process::exit(0);
        }
        Err(err) => {
            emit(&failure_json(&err));
            process::exit(1);
        }
    }
}

struct Report {
    home_relay: RelayUrl,
    observed: Vec<String>,
    elapsed_ms: u128,
}

async fn run(args: &Args) -> Result<Report> {
    let started = Instant::now();
    let overall = Duration::from_secs(args.timeout_secs);
    // timeout_secs 是全程预算：bind/online/settle 各段共享，逐段用剩余额度包 timeout
    let left = || overall.saturating_sub(started.elapsed());

    // C22 禁 n0 公共中继面：presets 一律 Minimal（编排骨裁定），relay 仅含目标地址（Custom）
    let mut builder = Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Custom(RelayMap::from_iter([
            args.relay_url.clone(),
        ])));
    if let Some(pem_path) = &args.root_cert {
        builder = builder.ca_tls_config(CaTlsConfig::custom_roots(load_roots(pem_path)?));
    }

    let endpoint = tokio::time::timeout(left(), builder.bind())
        .await
        .map_err(|_| anyhow::anyhow!("timeout after {}s: endpoint bind", args.timeout_secs))?
        .context("endpoint bind")?;

    // online()（endpoint.rs:1366）轮询 home_relay_status 直至任一 relay is_connected
    tokio::time::timeout(left(), endpoint.online())
        .await
        .map_err(|_| {
            anyhow::anyhow!(
                "timeout after {}s: relay not connected ({})",
                args.timeout_secs,
                args.relay_url
            )
        })?;

    let home_relay = endpoint
        .home_relay_status()
        .get()
        .iter()
        .find(|status| status.is_connected())
        .map(|status| status.url().clone())
        .context("no connected relay after online()")?;

    // QAD 反射：OBSERVED_ADDRESS 帧在 QUIC 建连后陆续到达，地址集稳定即收口；
    // 预算耗尽也只收口不报错——relay_connected 已成立，成功语义不受 settle 截断影响
    let mut observed = sample_direct_addrs(&endpoint);
    let mut idle_since = Instant::now();
    while idle_since.elapsed() < QAD_SETTLE_IDLE && !left().is_zero() {
        let _ = tokio::time::timeout(left(), tokio::time::sleep(ADDR_POLL_TICK)).await;
        let now = sample_direct_addrs(&endpoint);
        if now != observed {
            observed = now;
            idle_since = Instant::now();
        }
    }

    Ok(Report {
        home_relay,
        observed,
        elapsed_ms: started.elapsed().as_millis(),
    })
}

fn sample_direct_addrs(endpoint: &Endpoint) -> Vec<String> {
    // Endpoint::addr() = watch_addr().get()（endpoint.rs:1207/1281）：直连地址当前快照
    let addr = endpoint.addr();
    let mut addrs: Vec<String> = addr.ip_addrs().map(|a| a.to_string()).collect();
    addrs.sort(); // 幂等输出：settle 的"稳定"判定依赖采样可比
    addrs
}

fn load_roots(path: &Path) -> Result<Vec<CertificateDer<'static>>> {
    // 用法同型 iroh-relay/src/main.rs:72-79 load_certs：pem_file_iter → collect Result
    CertificateDer::pem_file_iter(path)
        .with_context(|| format!("failed to open root cert file {}", path.display()))?
        .collect::<Result<Vec<_>, _>>()
        .with_context(|| format!("failed to parse PEM root cert {}", path.display()))
}

fn success_json(relay_url: RelayUrl, report: &Report) -> serde_json::Value {
    // WS 子协议协商版本 Endpoint 公共 API 不暴露（iroh-relay/src/client.rs:311/423 只在内部），
    // 按编排骨裁定走出口：unknown + version_note
    json!({
        "ok": true,
        "relay_url": relay_url.to_string(),
        "version_negotiated": "unknown",
        "version_note": "not_exposed_by_api",
        "relay_connected": true,
        "home_relay": report.home_relay.to_string(),
        "qad_observed_addrs": report.observed,
        "direct_addr_count": report.observed.len(),
        "elapsed_ms": report.elapsed_ms,
    })
}

fn failure_json(err: &anyhow::Error) -> serde_json::Value {
    // "{:#}" 展开 context 链；serde_json 转义保证单行 JSON 合法
    json!({ "ok": false, "error": format!("{err:#}") })
}

fn emit(value: &serde_json::Value) {
    // 契约 = 末行单行 JSON；process::exit 不走析构，须先显式 flush
    use std::io::Write as _;
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{value}");
    let _ = out.flush();
}
