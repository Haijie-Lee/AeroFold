//! 测试专用 HTTP/1.1 mock 应答器（PC-01 T4：mock_http 三份收敛单源）——**生产路径禁用**。
//!
//! 前身三份（strict_direct_loop.rs / answer_interop.rs 壳外 mod mock_http + commands.rs
//! #[cfg(test)] mod test_http）：pub(crate) 面对集成测试不可见，被迫逐份复刻；收敛为
//! 无条件 pub（先例 transport-quic::testutil）。两个入口：
//! - [`spawn_ok`]：循环 accept，每连接收一请求恒回 200 `{}`（集成测试 REST mock 面）；
//! - [`spawn_server`]：按 responses 序逐连接回一响应，耗尽即停收；recorded.len() =
//!   已 accept 连接数（accept 即计数占位，零出站负向断言的计数面）。
//!
//! [`Recorded`] 取超集三字段（含 head）：既有 path/body 消费点零涟漪，head 供发起链
//! Idempotency-Key/Bearer 头断言。

use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

#[derive(Debug, Clone)]
pub struct Recorded {
    pub path: String,
    pub body: String,
    /// 原始请求头块（含请求行）：发起链 Idempotency-Key/Bearer 头断言面
    ///（pair 发起测试新增；既有测试只读 path/body 零涟漪）。
    pub head: String,
}

pub type Log = Arc<Mutex<Vec<Recorded>>>;

/// AN-06 T3（R-A8）：运行表计数断言串行锁——send_engine/recv_answer 运行表是全局
/// 静态表（并行测试共表），`active_send_count/active_answer_count` 的精确计数断言
/// 必须独占测量窗口；触表测试统一持锁（生产路径禁用，与本模块其余件同纪律）。
/// 中毒→into_inner 续用（相邻测试 panic 不连锁放大）。
pub static RUN_TABLE_SERIAL: Mutex<()> = Mutex::new(());

/// 循环 accept 应答器：每连接收一请求恒回 200 `{}`，记录 path+body 供断言与
/// guest 侧「对端候选发现」消费（strict_direct_loop 判例语义原样）。
pub async fn spawn_ok() -> (String, Log) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let log: Log = Arc::new(Mutex::new(Vec::new()));
    let log_task = log.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            let log = log_task.clone();
            tokio::spawn(async move {
                if let Some(rec) = read_request(&mut stream).await {
                    log.lock().unwrap().push(rec);
                }
                let _ = stream
                    .write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}",
                    )
                    .await;
            });
        }
    });
    (format!("http://{addr}"), log)
}

/// 按序耗尽应答器：responses 逐连接回一响应，耗尽即停收（commands.rs test_http
/// 判例语义原样；T8 presence 测试复用 challenge 腿同源）。
pub async fn spawn_server(responses: Vec<(u16, String)>) -> (String, Log) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let log: Log = Arc::new(Mutex::new(Vec::new()));
    tokio::spawn(serve(listener, responses, log.clone()));
    (format!("http://{addr}"), log)
}

async fn serve(listener: TcpListener, responses: Vec<(u16, String)>, log: Log) {
    for (status, body) in responses {
        let (mut stream, _) = match listener.accept().await {
            Ok(x) => x,
            Err(_) => return,
        };
        // accept 即计数（连接本身即「出站」证据；读失败时占位保留）
        log.lock().unwrap().push(Recorded {
            path: "<connect>".to_string(),
            body: String::new(),
            head: String::new(),
        });
        if let Some(req) = read_request(&mut stream).await {
            let mut guard = log.lock().unwrap();
            *guard.last_mut().unwrap() = req;
        }
        write_response(&mut stream, status, &body).await;
    }
}

async fn read_request(stream: &mut TcpStream) -> Option<Recorded> {
    let mut buf: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 4096];
    let header_end;
    loop {
        let n = stream.read(&mut chunk).await.ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            header_end = pos;
            break;
        }
    }
    let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let path = head.lines().next()?.split_whitespace().nth(1)?.to_string();
    let content_len: usize = head
        .lines()
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.eq_ignore_ascii_case("content-length")
                .then(|| v.trim().parse().ok())?
        })
        .unwrap_or(0);
    let want = header_end + 4 + content_len;
    while buf.len() < want {
        let n = stream.read(&mut chunk).await.ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    let body = String::from_utf8_lossy(&buf[header_end + 4..]).to_string();
    Some(Recorded { path, body, head })
}

async fn write_response(stream: &mut TcpStream, status: u16, body: &str) {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        _ => "Error",
    };
    let out = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(out.as_bytes()).await;
    let _ = stream.shutdown().await;
}
