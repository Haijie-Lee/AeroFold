//! 重挂监督助手（R1-RA16 / R2）：同 ticket 反复重连。
//!
//! 看门狗内置在连接内（conn.rs watchdog task：credit==0 且无入站数据 ≥45s → 主动断），
//! 本层只负责「连接死亡/连接失败 → 退避 → 同 ticket 重连」循环；何时停止由调用方
//! 通过 `Decision::Stop` 决定（ticket 失效换票等语义归 U-M2-03 信令面）。

use std::future::Future;
use std::time::Duration;

use aerofold_transport::{ConnectOpts, TransportError};

use crate::connect::{connect_relay, Params};
use crate::conn::RelayConn;

/// 调用方对本次连接的裁决。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// 连接终结（读/写失败、看门狗触发）后重连。
    Retry,
    /// 结束监督循环。
    Stop,
}

/// 重挂监督循环：connect → 交给 `on_conn`；`Retry`（含看门狗触发的连接死亡与
/// connect 阶段失败）→ 指数退避（500ms 起倍增，5s 封顶）→ 重连。
///
/// 注意：`on_conn` 闭包内应自行消费连接直至其终结（读侧 EOF/错误），随即返回
/// `Decision::Retry` 或 `Decision::Stop`。
pub async fn reattach<F, Fut>(opts: ConnectOpts, mut on_conn: F) -> Result<(), TransportError>
where
    F: FnMut(RelayConn) -> Fut,
    Fut: Future<Output = Decision>,
{
    let params = Params::default();
    let mut backoff = Duration::from_millis(500);
    loop {
        match connect_relay(&opts, &params).await {
            Ok(conn) => {
                // 成功一次即重置退避（长断链恢复后不应继承旧惩罚）
                backoff = Duration::from_millis(500);
                if on_conn(conn).await == Decision::Stop {
                    return Ok(());
                }
            }
            // connect 失败（对端未就绪 / 4003 窗口 / 网络断 / 看门狗域超时）一律退避重试：
            // 终止条件只在 on_conn 侧（本层不解释 ticket 生命周期语义）
            Err(_) => {}
        }
        tokio::time::sleep(backoff).await;
        backoff = (backoff * 2).min(Duration::from_secs(5));
    }
}
