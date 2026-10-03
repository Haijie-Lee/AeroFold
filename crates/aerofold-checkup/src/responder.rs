//! 体检应答半侧（plan C4 ③）：QUIC 端点 accept + sink/echo——契约 Layer C 行
//! 「对端 = checkup responder 模式」的落地面。
//!
//! 挂点 = recv_answer.rs spawn 区（probe_responder 同挂点判例）；spawn 面 = 既有
//! answer_start 生命周期，零新授权——socket 由壳层绑定注入，身份由会话 tag 派生
//! （[`crate::layer_c::derive_session_identity`]，与发起侧 CheckupOptions.session_tag
//! 同源同值）。
//!
//! 语义（契约 Layer C 行）：accept_bi → 首数据触发字节定方向（0x00 = SendToRecv 的
//! 对端半侧：sink 到 EOF 丢弃；0x01 = RecvToSend 的对端半侧：持续写直到对端关连接）；
//! 应答侧不计数不落盘（FR-9.5 应答侧口径——计数归发起侧，规避跨端取数）；未知触发
//! 字节 = 协议破坏，弃流不弃连接。

use tokio::task::JoinHandle;

use crate::layer_c;

/// 体检应答器句柄：持任务 JoinHandle（shutdown/Drop abort，probe_responder 同生命周期）。
pub struct CheckupResponder {
    handle: Option<JoinHandle<()>>,
}

impl CheckupResponder {
    /// 自持 socket 起应答端点：sock 归调用方绑定的独立 UDP（生产 = recv_answer 自绑
    /// 0.0.0.0:0，与 answer 的 punch race socket 无关）；session_tag = 会话 punch tag
    /// （demux_tag(&sid)，发起侧 CheckupOptions.session_tag 同值）。
    pub fn spawn(sock: std::net::UdpSocket, session_tag: [u8; 16]) -> Self {
        // 降级纪律（probe_responder 同判例）：socket 转换失败/身份派生失败 → 死句柄，
        // 体检应答属辅助面，禁拖垮 answer 会话
        let handle = layer_c::derive_session_identity(&session_tag)
            .ok()
            .map(|identity| {
                tokio::spawn(async move {
                    // 端点装配失败 = 本端环境故障：应答面退场（降级纪律同上）
                    let Ok(ep) = layer_c::server_endpoint(sock, &identity) else {
                        return;
                    };
                    // endpoint accept 返回 None = 任务 abort 后句柄链 drop——正常收场
                    while let Some(incoming) = ep.accept().await {
                        // 每连接独立任务；握手失败静默弃（应答面无报告出口）
                        tokio::spawn(async move {
                            if let Ok(conn) = incoming.await {
                                serve_conn(conn).await;
                            }
                        });
                    }
                })
            });
        Self { handle }
    }

    /// 终局（recv_answer run_recv 终态臂接线）：abort 端点任务，连接随 endpoint
    /// drop 链关闭。
    pub fn shutdown(&mut self) {
        if let Some(h) = self.handle.take() {
            h.abort();
        }
    }
}

impl Drop for CheckupResponder {
    /// 会话终局兜底（cancel 臂/anyhow 提前返回路径不经过 shutdown 显式调用）：
    /// Drop 即 abort，禁孤儿端点活过 answer 会话（probe_responder C-3 同裁定）。
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// 单连接服务环：accept_bi → 触发字节定方向 → sink / echo 写（语义见模块 doc）。
async fn serve_conn(conn: quinn::Connection) {
    loop {
        let Ok((mut send, mut recv)) = conn.accept_bi().await else {
            return; // 连接级失败/关闭：收臂
        };
        // 首数据触发字节（quinn 远端流首数据才对 accept 就绪——conn.rs R8⑥ 同实证）
        let mut trigger = [0u8; 1];
        if recv.read_exact(&mut trigger).await.is_err() {
            continue; // 单流失败不弃连接（下一方向新流）
        }
        match trigger[0] {
            layer_c::TRIGGER_SINK => {
                // sink 到 EOF 丢弃（SendToRecv 对端半侧；只读不存——FR-9.5 应答侧不落盘）
                let mut buf = vec![0u8; layer_c::CHUNK];
                while let Ok(Some(_)) = recv.read(&mut buf).await {}
            }
            layer_c::TRIGGER_ECHO => {
                // 持续写零块直到对端关连接（RecvToSend 对端半侧；写错即收臂——
                // 发起侧 dur 到点 close 连接，写面以错误感知终局）
                let chunk = vec![0u8; layer_c::CHUNK];
                loop {
                    if send.write(&chunk).await.is_err() {
                        return;
                    }
                }
            }
            _ => {} // 未知触发 = 协议破坏：弃流不弃连接
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CancellationToken, Direction, QuicTarget};
    use std::time::Duration;

    /// 真 QUIC 面（AEROFOLD_LIVE=1 门控，默认 SKIP 显式）：本进程双端全链——
    /// 应答半侧 accept + 发起半侧 measure_direct 双方向分时，吞吐非零 + 恒 30 格。
    #[tokio::test]
    async fn responder_serves_measure_direct_loopback() {
        if std::env::var("AEROFOLD_LIVE").ok().as_deref() != Some("1") {
            eprintln!("SKIP: 真 QUIC 面用例需 AEROFOLD_LIVE=1（默认跳过）");
            return;
        }
        let tag = [0x42u8; 16];
        let sock = std::net::UdpSocket::bind("127.0.0.1:0").expect("bind");
        let addr = sock.local_addr().expect("addr");
        let mut responder = CheckupResponder::spawn(sock, tag);
        let target = QuicTarget {
            addr,
            session_tag: tag,
        };
        let cancel = CancellationToken::new();
        // 测试快拍 1s/方向（生产 30s 走 LAYER_C_DUR）
        let s2r = crate::measure_direct(
            &target,
            Direction::SendToRecv,
            Duration::from_secs(1),
            &cancel,
        )
        .await
        .expect("SendToRecv 真面测量");
        let r2s = crate::measure_direct(
            &target,
            Direction::RecvToSend,
            Duration::from_secs(1),
            &cancel,
        )
        .await
        .expect("RecvToSend 真面测量");
        assert!(s2r.bytes_total > 0, "SendToRecv 吞吐非零");
        assert!(r2s.bytes_total > 0, "RecvToSend 吞吐非零");
        assert_eq!(s2r.per_second.len(), 30, "恒 30 格（不足补零）");
        assert_eq!(r2s.per_second.len(), 30);
        responder.shutdown();
    }
}
