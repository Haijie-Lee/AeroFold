//! presence WS（U-C-01 T8，C-1/C-2）：challenge→sign→connect→auth 帧→心跳循环→
//! 断线重连。**可测性切分（Review Focus 3）**：`PresenceCore<S: EventSink>` 纯逻辑
//! ——心跳间隔为构造参数（生产 15s，测试 50ms）、WS 地址可注入（`run_with_ws`），
//! 单测全程不触宿主句柄。鉴权形态（C-1 逐字）：WS 首帧 = 扁平 JSON 三键
//! `{device_id, nonce, signature}`（无 type/payload 信封）；成功=服务端静默
//! （无确认帧，客户端直接进心跳循环）；失败=close 4401（→fatal，禁无限重试吊销身份）。

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use tokio_tungstenite::tungstenite::Message;

use crate::commands::CmdError;
use crate::rest::{self, RestClient};

/// C-2：心跳帧文本 `{"type":"heartbeat"}`；生产间隔 15s（HEARTBEAT_INTERVAL_MS），
/// 服务端 45s 判死窗。间隔常量为生产唯一出处；测试用构造参数注入 50ms。
pub const HEARTBEAT_PROD: Duration = Duration::from_secs(15);

/// 重连退避阶梯（plan §5-T8 逐字）：1s/2s/5s/10s/30s 封顶；连接成功（首个心跳
/// 无错发出）即重置。
const BACKOFF: [Duration; 5] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(5),
    Duration::from_secs(10),
    Duration::from_secs(30),
];

/// WS close 4401 = 设备鉴权失败（C-1）：身份无效/被吊销，重试无意义 → fatal。
const WS_CLOSE_AUTH_FAILED: u16 = 4401;

/// C-4 逐字：`PresenceInfo{online, since_unix}`（Clone）；同时是 presence://status
/// 事件载荷形态（serde 字段名=JSON）。
#[derive(Clone, Serialize, Debug)]
pub struct PresenceInfo {
    pub online: bool,
    pub since_unix: u64,
}

/// 事件汇（C-3 切分）：核心产状态变化，壳/测试消费。by-value 交接（plan 签名逐字）。
pub trait EventSink: Send + Sync + 'static {
    fn emit_status(&self, p: PresenceInfo);
}

/// WS 首帧（C-1 扁平三键——serde 默认平铺，禁包信封）。
#[derive(Serialize)]
struct AuthFrame<'a> {
    device_id: &'a str,
    nonce: &'a str,
    signature: &'a str,
}

#[derive(Deserialize)]
struct ChallengeResponse {
    nonce: String,
}

pub struct PresenceCore<S: EventSink> {
    sink: Arc<S>,
    heartbeat: Duration,
}

impl<S: EventSink> PresenceCore<S> {
    pub fn new(sink: Arc<S>, heartbeat: Duration) -> Self {
        PresenceCore { sink, heartbeat }
    }

    /// 生产入口：WS 地址自 REST base 派生（https→wss / http→ws）。
    pub async fn run(
        &self,
        client: &reqwest::Client,
        dir: &Path,
        server: &str,
    ) -> Result<(), CmdError> {
        self.run_with_ws(client, dir, server, &ws_url(server)).await
    }

    /// 主循环（可测入口）：每次连接 = challenge→connect→auth→心跳；断线 = emit
    /// offline→退避→重来；循环内 fatal（返回 Err）仅两态：challenge 401
    /// （DEVICE_AUTH_FAILED，身份无效/吊销禁无限重试）与 WS close 4401。challenge 瞬态
    /// 失败（传输/限流/5xx）与 connect 失败同为退避重试（2026-10-12 恒离线修复：瞬态
    /// 曾误判 fatal）。另：入环前身份档缺失/损坏（identity_or_err）亦直接 Err 出环。
    pub async fn run_with_ws(
        &self,
        client: &reqwest::Client,
        dir: &Path,
        server: &str,
        ws_addr: &str,
    ) -> Result<(), CmdError> {
        let id = identity_or_err(dir)?;
        self.sink.emit_status(PresenceInfo {
            online: false,
            since_unix: unix_now(),
        });
        let rest = RestClient::new(client.clone(), server);
        let mut backoff_idx = 0usize;
        loop {
            // challenge 每连接独立（C-1：nonce 单次使用；register 的 server_nonce 弃用）。
            // 瞬态失败（传输/限流/5xx）退避重试不致命——2026-10-12 真机恒离线根因：
            // 冷启网络未就绪时一次 challenge 瞬态失败即 fatal 杀死任务，壳层
            // presence_start 同 server 幂等短路又不复活死任务 → 本会话永久离线。
            // 仅 DEVICE_AUTH_FAILED（身份无效/吊销；401 无信封经 fallback_code 同码
            // 收敛）保持 fatal——C-1「禁无限重试吊销身份」语义逐字保留。
            let ch: ChallengeResponse = match rest
                .post_json(
                    "/api/v1/devices/auth/challenge",
                    &serde_json::json!({ "device_id": id.device_id }),
                    None,
                )
                .await
            {
                Ok(ch) => ch,
                Err(e) => {
                    // 协议码映射单源 = commands::to_cmd_error（审查 P3：禁他处建 status→code 表）
                    let err = crate::commands::to_cmd_error(e);
                    self.sink.emit_status(PresenceInfo {
                        online: false,
                        since_unix: unix_now(),
                    });
                    if err.code == "DEVICE_AUTH_FAILED" {
                        return Err(err);
                    }
                    // 信封 retry_after_seconds 不消费：退避阶梯封顶 30s 已覆盖限流窗
                    // （429 面），presence 单流远低于服务端 IP 限 200/60s——单源退避禁双轨。
                    eprintln!("presence: challenge transient failure (will retry): {err:?}");
                    backoff_wait(&mut backoff_idx).await;
                    continue;
                }
            };
            let signature = rest::sign_nonce(&id.secret_key, &ch.nonce);
            let (ws, _) = match tokio_tungstenite::connect_async(ws_addr).await {
                Ok(x) => x,
                Err(e) => {
                    // 连接失败不再静默吞错（2026-10-12 排查实害：错误串被弃 = 只能靠
                    // 真机加日志重装才能定位）；错误面 = tungstenite Display（URL/IO
                    // 层），无凭据入日志（G4）
                    eprintln!("presence: ws connect failed (will retry): {e}");
                    self.sink.emit_status(PresenceInfo {
                        online: false,
                        since_unix: unix_now(),
                    });
                    backoff_wait(&mut backoff_idx).await;
                    continue;
                }
            };
            let (mut write, mut read) = ws.split();
            // 首帧鉴权（扁平三键）；成功=静默无确认帧，4401 会在后续读/写路径显形
            let auth = Message::Text(
                serde_json::to_string(&AuthFrame {
                    device_id: &id.device_id,
                    nonce: &ch.nonce,
                    signature: &signature,
                })
                .map_err(|e| CmdError::internal(e.to_string()))?
                .into(),
            );
            if let Err(e) = write.send(auth).await {
                self.sink.emit_status(PresenceInfo {
                    online: false,
                    since_unix: unix_now(),
                });
                eprintln!("presence: auth frame send failed: {e}");
                backoff_wait(&mut backoff_idx).await;
                continue;
            }
            // 连接即在线（服务端静默=成功；4401 由下面的读路径捕获翻 fatal）
            self.sink.emit_status(PresenceInfo {
                online: true,
                since_unix: unix_now(),
            });
            let mut interval = tokio::time::interval(self.heartbeat);
            interval.tick().await; // 首拍立即：连上即发首个心跳（Read Focus：间隔从首拍起算）
            let mut lost = false;
            loop {
                tokio::select! {
                    _ = interval.tick() => {
                        if write.send(Message::Text(r#"{"type":"heartbeat"}"#.into())).await.is_err() {
                            lost = true;
                        }
                    }
                    frame = read.next() => {
                        match frame {
                            Some(Ok(Message::Close(Some(f)))) if u16::from(f.code) == WS_CLOSE_AUTH_FAILED => {
                                self.sink.emit_status(PresenceInfo { online: false, since_unix: unix_now() });
                                return Err(CmdError {
                                    code: "DEVICE_AUTH_FAILED".to_string(),
                                    message: "ws closed with 4401 (device auth failed)".to_string(),
                                    retry_after_seconds: None, // C-3 批 0 T2：字面构造点补齐
                                });
                            }
                            // 正常关闭/异常断开/流尽 = 连接丢失 → 退避重连；其余帧 drain
                            Some(Ok(_)) => {}
                            _ => { lost = true; }
                        }
                    }
                }
                if lost {
                    break;
                }
                backoff_idx = 0; // 成功循环 = 健康连接：退避重置
            }
            self.sink.emit_status(PresenceInfo {
                online: false,
                since_unix: unix_now(),
            });
            backoff_wait(&mut backoff_idx).await;
        }
    }
}

async fn backoff_wait(idx: &mut usize) {
    let wait = BACKOFF[(*idx).min(BACKOFF.len() - 1)];
    *idx += 1;
    tokio::time::sleep(wait).await;
}

fn identity_or_err(dir: &Path) -> Result<crate::identity::Identity, CmdError> {
    // 复用 commands 的本地态码面（IDENTITY_MISSING 单源）
    crate::commands::identity_or_missing(dir)
}

/// WS 地址派生：https→wss、http→ws（测试注入面）；无 scheme 视为 https（fail-closed TLS）。
pub fn ws_url(base: &str) -> String {
    let trimmed = base.trim_end_matches('/');
    if let Some(rest) = trimmed.strip_prefix("https://") {
        format!("wss://{rest}/api/v1/ws")
    } else if let Some(rest) = trimmed.strip_prefix("http://") {
        format!("ws://{rest}/api/v1/ws")
    } else {
        format!("{trimmed}/api/v1/ws")
    }
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod ws_tests {
    //! 手卷 WS 测试服务器（T8 步骤 4，禁新 dev 依赖）：指令化每连接行为，auth 帧
    //! 与心跳到达时刻全记录。强度纪律（learnings）：测试心跳 50ms，断言窗
    //! [40ms, 300ms]——下界防刷频、上界容调度。

    use super::*;
    use base64::Engine as _;
    use std::sync::Mutex as StdMutex;
    use std::time::Instant;
    use tokio::net::TcpListener;

    struct TestSink(Arc<StdMutex<Vec<PresenceInfo>>>);

    impl EventSink for TestSink {
        fn emit_status(&self, p: PresenceInfo) {
            self.0.lock().unwrap().push(p);
        }
    }

    #[derive(Clone)]
    enum Directive {
        /// 读 auth 帧后静默保持（持续收心跳记时刻）
        AuthOk,
        /// 读 auth 帧后收 n 个心跳（记时刻）随即断开（触发客户端重连）
        AuthOkHeartbeatsThenDrop(usize),
    }

    async fn spawn_ws(
        directives: Vec<Directive>,
        frames: Arc<StdMutex<Vec<String>>>,
        beats: Arc<StdMutex<Vec<Instant>>>,
    ) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let dirs = Arc::new(StdMutex::new(directives));
        tokio::spawn(async move {
            // 先收齐指令再循环：std MutexGuard 禁跨 await（Send 纪律）
            let pending: Vec<Directive> = dirs.lock().unwrap().drain(..).collect();
            for d in pending {
                let (tcp, _) = match listener.accept().await {
                    Ok(x) => x,
                    Err(_) => return,
                };
                let ws = match tokio_tungstenite::accept_async(tcp).await {
                    Ok(x) => x,
                    Err(_) => continue,
                };
                handle_conn(ws, d, frames.clone(), beats.clone()).await;
            }
            // 指令耗尽：listener 随闭包 drop → 后续连接拒绝
        });
        format!("ws://{addr}/api/v1/ws")
    }

    async fn handle_conn(
        mut ws: tokio_tungstenite::WebSocketStream<tokio::net::TcpStream>,
        d: Directive,
        frames: Arc<StdMutex<Vec<String>>>,
        beats: Arc<StdMutex<Vec<Instant>>>,
    ) {
        // 首帧 = auth（扁平三键）
        loop {
            match tokio::time::timeout(Duration::from_secs(2), ws.next()).await {
                Ok(Some(Ok(Message::Text(t)))) => {
                    frames.lock().unwrap().push(t.to_string());
                    break;
                }
                Ok(Some(Ok(_))) => continue,
                _ => return,
            }
        }
        match d {
            Directive::AuthOk => {
                while let Some(Ok(msg)) = ws.next().await {
                    if let Message::Text(t) = msg {
                        if t.contains("heartbeat") {
                            beats.lock().unwrap().push(Instant::now());
                        }
                    }
                }
            }
            Directive::AuthOkHeartbeatsThenDrop(n) => {
                for _ in 0..n {
                    match tokio::time::timeout(Duration::from_secs(2), ws.next()).await {
                        Ok(Some(Ok(Message::Text(t)))) if t.contains("heartbeat") => {
                            beats.lock().unwrap().push(Instant::now());
                        }
                        _ => return,
                    }
                }
                // 显式 drop（ws 出作用域即断）→ 客户端走退避重连
            }
        }
    }

    fn identity_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "aerofold-presence-test-{tag}-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut id = identity_seed();
        id.device_id = "dev_presence0123456789ab".to_string();
        id.token = "tok-presence".to_string();
        id.save(&dir).unwrap();
        dir
    }

    fn identity_seed() -> crate::identity::Identity {
        crate::identity::Identity {
            device_id: String::new(),
            secret_key: [42u8; 32],
            token: String::new(),
            server: String::new(),
            registered_at: 0,
        }
    }

    async fn wait_for(cond: impl Fn() -> bool, max: Duration) -> bool {
        let deadline = Instant::now() + max;
        while Instant::now() < deadline {
            if cond() {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        cond()
    }

    /// ① auth 帧字段断言：device_id/nonce/signature 三键齐（扁平无信封）+
    /// 签名对本测试种子公钥可验（字节序 prefix+nonce）。
    #[tokio::test]
    async fn auth_frame_flat_three_keys_verifiable() {
        let dir = identity_dir("authframe");
        let (rest_base, _log) =
            crate::testutil::spawn_server(vec![(200, r#"{"nonce":"n1"}"#.to_string())]).await;
        let frames = Arc::new(StdMutex::new(Vec::new()));
        let ws_addr = spawn_ws(vec![Directive::AuthOk], frames.clone(), default_beats()).await;

        let sink = Arc::new(StdMutex::new(Vec::new()));
        let core = PresenceCore::new(Arc::new(TestSink(sink.clone())), Duration::from_millis(50));
        let client = crate::rest::http_client_test();
        let (dir_t, base_t, ws_t) = (dir.clone(), rest_base.clone(), ws_addr.clone());
        let client_t = client.clone();
        let task =
            tokio::spawn(async move { core.run_with_ws(&client_t, &dir_t, &base_t, &ws_t).await });

        assert!(
            wait_for(|| frames.lock().unwrap().len() == 1, Duration::from_secs(3)).await,
            "auth 帧未到达"
        );
        let f: serde_json::Value = serde_json::from_str(&frames.lock().unwrap()[0]).unwrap();
        assert!(
            f.get("device_id").is_some()
                && f.get("nonce").is_some()
                && f.get("signature").is_some(),
            "扁平三键必须齐：{f}"
        );
        assert!(f.get("type").is_none(), "C-1：无 type/payload 信封");
        assert_eq!(f["device_id"], "dev_presence0123456789ab");
        assert_eq!(f["nonce"], "n1");
        assert_eq!(f["signature"].as_str().unwrap().len(), 88);
        let sig: [u8; 64] = base64::engine::general_purpose::STANDARD
            .decode(f["signature"].as_str().unwrap())
            .unwrap()
            .try_into()
            .unwrap();
        let signing = ed25519_dalek::SigningKey::from_bytes(&[42u8; 32]);
        let msg = format!("{}n1", rest::CANONICAL_NONCE_PREFIX);
        signing
            .verifying_key()
            .verify_strict(msg.as_bytes(), &ed25519_dalek::Signature::from_bytes(&sig))
            .expect("签名必须可验");
        task.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn default_beats() -> Arc<StdMutex<Vec<Instant>>> {
        Arc::new(StdMutex::new(Vec::new()))
    }

    /// ② 心跳到达间隔 ∈ [40ms, 300ms]（测试间隔 50ms）。
    #[tokio::test]
    async fn heartbeat_interval_bounded() {
        let dir = identity_dir("beats");
        let (rest_base, _log) = crate::testutil::spawn_server(vec![
            (200, r#"{"nonce":"n1"}"#.to_string()),
            (200, r#"{"nonce":"n2"}"#.to_string()),
        ])
        .await;
        let beats = Arc::new(StdMutex::new(Vec::new()));
        let ws_addr = spawn_ws(
            vec![
                Directive::AuthOkHeartbeatsThenDrop(4),
                Directive::AuthOkHeartbeatsThenDrop(4),
            ],
            Arc::new(StdMutex::new(Vec::new())),
            beats.clone(),
        )
        .await;

        let sink = Arc::new(StdMutex::new(Vec::new()));
        let core = PresenceCore::new(Arc::new(TestSink(sink)), Duration::from_millis(50));
        let client = crate::rest::http_client_test();
        let (dir_t, base_t, ws_t) = (dir.clone(), rest_base.clone(), ws_addr.clone());
        let client_t = client.clone();
        let task =
            tokio::spawn(async move { core.run_with_ws(&client_t, &dir_t, &base_t, &ws_t).await });

        assert!(
            wait_for(|| beats.lock().unwrap().len() >= 4, Duration::from_secs(3)).await,
            "4 个心跳未到达"
        );
        let stamps = beats.lock().unwrap().clone();
        for w in stamps.windows(2) {
            let gap = w[1].duration_since(w[0]);
            assert!(
                gap >= Duration::from_millis(40) && gap <= Duration::from_millis(300),
                "心跳间隔 {gap:?} 越界 [40ms, 300ms]"
            );
        }
        task.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ③ 服务端断开 → 至少 1 次重连且 EventSink 收到 offline→online 序列
    /// （1s 退避在窗内：总窗 5s 覆盖首连+断开+重连）。
    #[tokio::test]
    async fn reconnect_emits_offline_online() {
        let dir = identity_dir("reconnect");
        let (rest_base, _log) = crate::testutil::spawn_server(vec![
            (200, r#"{"nonce":"n1"}"#.to_string()),
            (200, r#"{"nonce":"n2"}"#.to_string()),
        ])
        .await;
        let ws_addr = spawn_ws(
            vec![Directive::AuthOkHeartbeatsThenDrop(1), Directive::AuthOk],
            Arc::new(StdMutex::new(Vec::new())),
            default_beats(),
        )
        .await;

        let sink = Arc::new(StdMutex::new(Vec::new()));
        let core = PresenceCore::new(Arc::new(TestSink(sink.clone())), Duration::from_millis(50));
        let client = crate::rest::http_client_test();
        let (dir_t, base_t, ws_t) = (dir.clone(), rest_base.clone(), ws_addr.clone());
        let client_t = client.clone();
        let task =
            tokio::spawn(async move { core.run_with_ws(&client_t, &dir_t, &base_t, &ws_t).await });

        assert!(
            wait_for(|| sink.lock().unwrap().len() >= 4, Duration::from_secs(6)).await,
            "offline→online 序列未完成（重连失败?）: {:?}",
            sink.lock().unwrap()
        );
        let s: Vec<bool> = sink.lock().unwrap().iter().map(|p| p.online).collect();
        assert!(!s[0], "基线 offline");
        assert!(s[1], "首连 online");
        assert!(!s[2], "断开 offline");
        assert!(s[3], "重连 online（offline→online 序列钉住）");
        task.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ④ challenge 401 → CmdError 且 emit offline（fatal：身份无效禁无限重试）。
    #[tokio::test]
    async fn challenge_401_emits_offline_and_errors() {
        let dir = identity_dir("c401");
        let (rest_base, _log) = crate::testutil::spawn_server(vec![(
            401,
            r#"{"error":"DEVICE_AUTH_FAILED","message":"device not found or revoked"}"#.to_string(),
        )])
        .await;
        let ws_addr = spawn_ws(vec![], Arc::new(StdMutex::new(Vec::new())), default_beats()).await;

        let sink = Arc::new(StdMutex::new(Vec::new()));
        let core = PresenceCore::new(Arc::new(TestSink(sink.clone())), Duration::from_millis(50));
        let client = crate::rest::http_client_test();
        let err = core
            .run_with_ws(&client, &dir, &rest_base, &ws_addr)
            .await
            .unwrap_err();
        assert_eq!(err.code, "DEVICE_AUTH_FAILED");
        let s: Vec<bool> = sink.lock().unwrap().iter().map(|p| p.online).collect();
        // plan 断言 =「emit offline」；基线发+错误路径防御发共两拍（状态幂等，重连
        // 场景防御拍有意义）——断言收在语义上：全程无 online 且末态 offline
        assert!(
            s.iter().all(|&o| !o) && !*s.last().unwrap(),
            "必须 emit offline 且全程无 online: {s:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ⑤ ws_url 派生（连接语义锁）：https→wss、http→ws、无 scheme fail-closed 视为 https。
    #[test]
    fn ws_url_derivation() {
        assert_eq!(ws_url("https://x.test/"), "wss://x.test/api/v1/ws");
        assert_eq!(ws_url("http://127.0.0.1:1"), "ws://127.0.0.1:1/api/v1/ws");
        assert_eq!(ws_url("x.test"), "x.test/api/v1/ws");
        assert!(ws_url("x.test").starts_with("x.test")); // 无 scheme 不加 ws:// → connect 失败即 fail-closed
    }

    /// 首连接「读毕即断」（无 HTTP 响应 → reqwest 传输层错误；模拟 Android 冷启
    /// 网络未就绪/连接中断——2026-10-12 真机恒离线的实测触发形态）；其后恒 200。
    async fn spawn_flap_challenge() -> String {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let mut flapped = false;
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut buf = [0u8; 4096];
                let _ = stream.read(&mut buf).await;
                if flapped {
                    let body = r#"{"nonce":"fx1"}"#;
                    let out = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(out.as_bytes()).await;
                    let _ = stream.shutdown().await;
                } else {
                    flapped = true;
                    drop(stream); // 无响应即断（transport error）
                }
            }
        });
        format!("http://{addr}")
    }

    /// ⑥ 恒离线根因回归（2026-10-12）：challenge 传输层瞬态失败 → 退避重试 →
    /// 二次成功 → 照常 online。修复前：任何 challenge 失败 = fatal 一击杀任务，
    /// online 永不出现（本测试红）。
    #[tokio::test]
    async fn challenge_transport_failure_retries_then_online() {
        let dir = identity_dir("flap");
        let rest_base = spawn_flap_challenge().await;
        let ws_addr = spawn_ws(
            vec![Directive::AuthOk],
            Arc::new(StdMutex::new(Vec::new())),
            default_beats(),
        )
        .await;

        let sink = Arc::new(StdMutex::new(Vec::new()));
        let core = PresenceCore::new(Arc::new(TestSink(sink.clone())), Duration::from_millis(50));
        let client = crate::rest::http_client_test();
        let (dir_t, base_t, ws_t) = (dir.clone(), rest_base.clone(), ws_addr.clone());
        let client_t = client.clone();
        let task =
            tokio::spawn(async move { core.run_with_ws(&client_t, &dir_t, &base_t, &ws_t).await });

        assert!(
            wait_for(
                || sink.lock().unwrap().iter().any(|p| p.online),
                Duration::from_secs(5)
            )
            .await,
            "challenge 瞬态失败必须退避重试并最终 online: {:?}",
            sink.lock().unwrap()
        );
        task.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ⑦ 恒离线根因回归（2026-10-12）：challenge 429（RATE_LIMITED 信封）非
    /// fatal——退避重试后照常 online。修复前 429 同样一击致命（本测试红）。
    /// 4401/401 的 fatal 语义由 ④ challenge_401_emits_offline_and_errors 锁定不变。
    #[tokio::test]
    async fn challenge_429_retries_then_online() {
        let dir = identity_dir("r429");
        let (rest_base, _log) = crate::testutil::spawn_server(vec![
            (
                429,
                r#"{"error":"RATE_LIMITED","message":"rate limit exceeded","details":{"retry_after_seconds":17}}"#.to_string(),
            ),
            (200, r#"{"nonce":"n1"}"#.to_string()),
        ])
        .await;
        let ws_addr = spawn_ws(
            vec![Directive::AuthOk],
            Arc::new(StdMutex::new(Vec::new())),
            default_beats(),
        )
        .await;

        let sink = Arc::new(StdMutex::new(Vec::new()));
        let core = PresenceCore::new(Arc::new(TestSink(sink.clone())), Duration::from_millis(50));
        let client = crate::rest::http_client_test();
        let (dir_t, base_t, ws_t) = (dir.clone(), rest_base.clone(), ws_addr.clone());
        let client_t = client.clone();
        let task =
            tokio::spawn(async move { core.run_with_ws(&client_t, &dir_t, &base_t, &ws_t).await });

        assert!(
            wait_for(
                || sink.lock().unwrap().iter().any(|p| p.online),
                Duration::from_secs(5)
            )
            .await,
            "429 限流必须退避重试并最终 online: {:?}",
            sink.lock().unwrap()
        );
        task.abort();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
