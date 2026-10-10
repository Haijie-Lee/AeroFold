// U-P-00 C-2（plan §4，spike 8a2072a 配方收编）：PQ 产品面共享装配——KI-018b 对策。
// KI-018b 终局归因：击杀点=阿里云公网入口防护层，按 ClientHello key_share 键控放行——
// 无 PQ 组的 rustls 形态即切（连接层断，Os 10054），产品（rustls 全栈）从公网任何网络
// 均无法连自服务器。reqwest 0.12（client.rs get_default() 优先）与 tokio-tungstenite
// 0.30（tls.rs ClientConfig::builder() 进程默认）都吃进程默认 provider，故本函数必须
// 先于一切 TLS 面调用（lib.rs run() 首行；e2e main 开头同引）。
//
// 关键置顶（spike 首轮实证 2026-09-28）：rustls 的 key_share 只发 provider.kx_groups[0]
// （client/tls13.rs initial_key_share 取首组），aws-lc-rs 默认序 X25519 在前 →
// named_groups 虽含 X25519MLKEM768 但 key_share 不含 → 入口过滤器仍切。openssl 3.5.5
// 放行形态 = key_share 首位即 X25519MLKEM768，故显式置顶对齐；保留 X25519 次位，非 PQ
// 对端仍可经 HRR 回落。装配点必须唯一（禁散装多处 install_default，plan §3-1）。
pub fn install_pq_provider() {
    let mut provider = rustls::crypto::aws_lc_rs::default_provider();
    provider.kx_groups = vec![
        rustls::crypto::aws_lc_rs::kx_group::X25519MLKEM768,
        rustls::crypto::aws_lc_rs::kx_group::X25519,
    ];
    // Err 分支=已有默认（幂等无害）：进程默认 provider 全进程只装一次，重复装配落此分支
    rustls::crypto::CryptoProvider::install_default(provider).ok();
}
