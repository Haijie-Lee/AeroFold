//! fake pair relay（U-M2-08 T3 测试件；transport-relay `fake_relay` 的哑管变体）。
//!
//! 形态裁定：relaypair 测试的双腿都是真 `connect_relay` 客户端——E2E Noise 握手在两腿间
//! 端到端完成，本件只当中继哑管，与 fake_relay.rs 的「对端模拟器」职责不同（后者要补完
//! 对端 Noise 角色，本件零 jwt/snow 面）：升级放行 → 首灌 CREDIT（RELAYED 起灌语义）→
//! 双腿 WS 数据帧互相**原样**转发（单泵单方向保序，与生产中继数据面同形）；一腿 Close →
//! 对腿回 4002 PEER_GONE（C-D：对端先退的良性拆除形态）。不解析 ticket（哑管无验证面）。

use futures::{SinkExt, StreamExt};
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode as WsCloseCode;
use tokio_tungstenite::tungstenite::protocol::CloseFrame as WsCloseFrame;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{accept_async, WebSocketStream};

use aerofold_wire::encode_credit;

/// 首灌额度 = 生产首灌 2MiB（§3.4；覆盖探针 N 字节域，credit 永不成为测试失败源）
const FIRST_GRANT: u64 = 2_097_152;

type Ws = WebSocketStream<tokio::net::TcpStream>;

/// 单方向哑管泵：rx 腿的数据帧原样推给 tx 腿（保序）；Close → 对腿 4002 后收泵。
/// 两泵都终结 = 会话拆除（半开腿随 split 半区 drop 关 socket）。
async fn pump(
    mut rx: futures::stream::SplitStream<Ws>,
    mut tx: futures::stream::SplitSink<Ws, Message>,
) {
    while let Some(Ok(msg)) = rx.next().await {
        match msg {
            Message::Binary(_) => {
                if tx.send(msg).await.is_err() {
                    break; // 对腿已亡：本泵收工（socket 随半区 drop 关闭）
                }
            }
            Message::Close(_) => {
                // 对端先退的良性拆除形态（C-D 口径：注册表 4002 PEER_GONE）
                let frame = WsCloseFrame { code: WsCloseCode::from(4002u16), reason: "".into() };
                let _ = tx.send(Message::Close(Some(frame))).await;
                let _ = tx.flush().await;
                break;
            }
            _ => {} // Ping/Pong/Text：哑管不转发（客户端数据面只有 Binary，TEXT 即协议破坏由客户端 reader 处置）
        }
    }
}

/// 最小双腿配对哑管（仅测试③的成功配对形态）。
pub(super) struct FakePairRelay {
    port: u16,
}

impl FakePairRelay {
    /// 监听回环随机端口；首两条 TCP 连接即 host/guest 两腿（接入次序不敏感——哑管对称）。
    pub(super) async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind loopback");
        let port = listener.local_addr().expect("local addr").port();
        tokio::spawn(async move {
            let (Ok(l1), Ok(l2)) = (listener.accept().await, listener.accept().await) else {
                return;
            };
            let (Ok(mut w1), Ok(mut w2)) = (accept_async(l1.0).await, accept_async(l2.0).await)
            else {
                return; // 升级失败（客户端早断等场景）
            };
            // 首灌 CREDIT 先发（RELAYED 起灌语义——两腿握手读循环旁路入账，放行 E2E 首消息）
            let grant = encode_credit(FIRST_GRANT).expect("grant fits u56 domain");
            if w1.send(Message::binary(grant.to_vec())).await.is_err() {
                return;
            }
            if w2.send(Message::binary(grant.to_vec())).await.is_err() {
                return;
            }
            let (s1, r1) = w1.split();
            let (s2, r2) = w2.split();
            let _ = tokio::join!(pump(r1, s2), pump(r2, s1));
        });
        FakePairRelay { port }
    }

    /// ws:// URL（基础端点形态；ticket 由 connect 自动拼 query——connect.rs 同契约）
    pub(super) fn url(&self) -> String {
        format!("ws://127.0.0.1:{}/m2relay/pair", self.port)
    }
}
