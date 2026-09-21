// U-M0-05 iroh 工程可行性 PoC：同进程双 Endpoint 全闭环（QUIC+TLS1.3+公钥身份+双向流）
// 验证项：crate 可构建、公钥即身份拨号、端到端加密通道建立、流传输吞吐（loopback）
// 不验证（环境不可达，挂起）：真实 NAT 打洞率、境内自建中继
use iroh::endpoint::presets;
use iroh::Endpoint;
use std::sync::Arc;
use std::time::Instant;

const ALPN: &[u8] = b"aerofold/poc/0";
const TOTAL: usize = 256 * 1024 * 1024; // 256 MB
const CHUNK: usize = 1024 * 1024; // 1 MiB

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // iroh 1.2 要求 crypto provider 显式挂在 builder 上（Empty preset 不带默认 provider）
    let provider = || Arc::new(rustls::crypto::ring::default_provider());
    // 两端各建 Endpoint（各自生成 Ed25519 密钥对，公钥即身份）
    let server = Endpoint::builder(presets::Empty)
        .crypto_provider(provider())
        .alpns(vec![ALPN.to_vec()])
        .bind()
        .await?;
    let client = Endpoint::builder(presets::Empty)
        .crypto_provider(provider())
        .alpns(vec![ALPN.to_vec()])
        .bind()
        .await?;
    println!("server EndpointId(=pubkey): {}", server.id());
    println!("client EndpointId(=pubkey): {}", client.id());

    let saddr = server.addr();
    println!("server direct addrs: {:?}", saddr.addrs);

    // server 任务：接受一条双向流，读 TOTAL 字节
    let srv = tokio::spawn(async move {
        let incoming = server.accept().await.expect("incoming");
        let connecting = incoming.accept()?;
        let conn = connecting.await?;
        let (mut _send, mut recv) = conn.accept_bi().await?;
        let t0 = Instant::now();
        let mut got: usize = 0;
        let mut buf = vec![0u8; 64 * 1024];
        while got < TOTAL {
            let n = recv.read(&mut buf).await?.expect("eof early");
            got += n;
        }
        let el = t0.elapsed().as_secs_f64();
        println!("server read done: {} bytes in {:.3}s", got, el);
        conn.close(0u32.into(), b"done");
        Ok::<f64, anyhow::Error>(el)
    });

    // client：按对端公钥身份 + 直连地址拨号（绕开发现服务，loopback 合理形态）
    let conn = client.connect(saddr, ALPN).await?;
    println!("connected: remote_id(=对端公钥验证)={}", conn.remote_id());
    let (mut send, _recv) = conn.open_bi().await?;
    let t0 = Instant::now();
    let chunk = vec![7u8; CHUNK];
    let mut sent: usize = 0;
    while sent < TOTAL {
        send.write_all(&chunk).await?;
        sent += CHUNK;
    }
    send.finish()?;
    let el_client = t0.elapsed().as_secs_f64();
    let el_server = srv.await??;
    println!(
        "RESULT bytes={} client_write_s={:.3} server_read_s={:.3} throughput_MBps={:.1}",
        TOTAL,
        el_client,
        el_server,
        TOTAL as f64 / el_server / 1e6
    );
    Ok(())
}
