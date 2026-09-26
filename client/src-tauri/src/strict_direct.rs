//! 严格直连策略层（U-C-04，plan C-2/C-3/C-4）。
//!
//! **T2 骨架（C-4）**：WS `connect.candidates` 对端帧的壳内落点——invoke 命令
//! `punch_peer_candidates` 转发入本模块的候选缓冲双结构；T3 填充 `decide_connect`
//! 策略流（candidates 生成/STUN 最小探测/punch race/FPX/QUIC 确立/三分类码）。
//!
//! 候选缓冲**双结构**语义（R-4：WS 候选帧先于 decide_connect 入场的竞态免疫）：
//!
//! - 模块级 pending 表（`Mutex<Vec<CandEntry>>`）：通道无存活接收端时到达的帧落此表；
//! - mpsc 通道（`Mutex<UnboundedSender>` + `Mutex<Option<UnboundedReceiver>>` 槽位）：
//!   消费者经 [`take_rx`] 取走 rx 后，帧直投通道由其缓冲。
//!
//! 两路必居其一、零丢失：[`push_peer_candidates`] 先试 `tx.send`（rx 在场即成功，
//! 帧缓冲在通道等消费），send 失败（rx 已被弃）把退回的条目落 pending 表；
//! `decide_connect`（T3）入场**先 drain pending 表再等通道增量**（plan C-2 逐字）。
//! drain 按 session_id 匹配取用，**异 session 条目拒收**（随 drain 一并丢弃，不入
//! 消费面）——Tauri 壳同时至多一个活跃 strict 会话的活性假设下防跨会话串扰，
//! 陈旧帧不滞留。

use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use std::sync::{Mutex, OnceLock};
use tokio::sync::mpsc::error::SendError;
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};

/// 单条候选（server candidates.Candidate 镜像：type/ip/port/priority 四键）。
/// type 闭集 = lan|ipv4_srflx|ipv6|relay，权威校验在服务端 shape 闸——壳内不重复
/// 闭集校验（转发载荷为服务端 kept 原文，T3 peers 过滤按 allowlist 取用）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cand {
    #[serde(rename = "type")]
    pub kind: String,
    pub ip: String,
    pub port: u16,
    pub priority: u32,
}

/// pending 表条目：帧归属会话（UUID）+ 批内候选。session_id 匹配校验的挂点。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CandEntry {
    pub session_id: String,
    pub cands: Vec<Cand>,
}

/// pending 表（模块级单例）：通道无存活接收端期间的帧缓冲，decide_connect 入场 drain。
fn pending() -> &'static Mutex<Vec<CandEntry>> {
    static PENDING: OnceLock<Mutex<Vec<CandEntry>>> = OnceLock::new();
    PENDING.get_or_init(|| Mutex::new(Vec::new()))
}

/// mpsc 门（模块级单例）：tx 恒在（push 路由面），rx 槽位 = 尚未被消费者取走的接收端。
/// rx 被弃后 `tx.send` 退回条目即路由回 pending 表；再次 [`take_rx`] 换新通道重接
/// 路由（死信已在退回时落 pending，零丢失）。
struct Gate {
    tx: Mutex<UnboundedSender<CandEntry>>,
    // T2 骨架期唯一读取点 take_rx 待 T3 接线（同单元下一 commit），暂压 dead_code
    #[allow(dead_code)]
    rx: Mutex<Option<UnboundedReceiver<CandEntry>>>,
}

fn gate() -> &'static Gate {
    static GATE: OnceLock<Gate> = OnceLock::new();
    GATE.get_or_init(|| {
        let (tx, rx) = mpsc::unbounded_channel();
        Gate {
            tx: Mutex::new(tx),
            rx: Mutex::new(Some(rx)),
        }
    })
}

/// WS candidates 帧落点（invoke 命令 `punch_peer_candidates` 的壳内核）：session_id
/// 非空校验 + 批形状解析（server kept 原文四键；任一条目形状非法整批拒——服务端
/// shape 闸同口径）→ 按模块头双结构路由。错误以 String 上抛（命令壳折 CmdError）。
pub fn push_peer_candidates(session_id: &str, cands: JsonValue) -> Result<(), String> {
    if session_id.is_empty() {
        return Err("empty session_id".to_string());
    }
    let cands: Vec<Cand> =
        serde_json::from_value(cands).map_err(|e| format!("candidates shape rejected: {e}"))?;
    let entry = CandEntry {
        session_id: session_id.to_string(),
        cands,
    };
    let g = gate();
    // 先试通道（rx 在场即成功）；rx 已弃时 SendError 退回条目原样落 pending 表——
    // UnboundedSender::send 的 Err(T) 携带原消息，零拷贝退回
    if let Err(SendError(back)) = g.tx.lock().expect("gate tx poisoned").send(entry) {
        pending().lock().expect("pending poisoned").push(back);
    }
    Ok(())
}

/// 取走通道接收端（decide_connect 入场消费面，T3 调用）：首次取槽位值（含缓冲帧）；
/// 槽位空（先前消费者已取且弃）换新通道重接路由——调用方持新 rx 期间的帧直投通道。
// T2 骨架先落消费面（plan §5-T2/T3 分工），T3 decide_connect 接线后摘除本 allow
#[allow(dead_code)]
pub(crate) fn take_rx() -> UnboundedReceiver<CandEntry> {
    let g = gate();
    let mut slot = g.rx.lock().expect("gate rx poisoned");
    if let Some(rx) = slot.take() {
        return rx;
    }
    let (tx, rx) = mpsc::unbounded_channel();
    *g.tx.lock().expect("gate tx poisoned") = tx;
    rx
}

/// drain pending 表（decide_connect 入场「先 drain 已存帧」步，plan C-2 逐字）：
/// session_id 匹配条目的候选并集；**异 session 条目拒收**（随表清空一并丢弃——
/// 模块头活性假设），防陈旧/串扰帧进入 T3 punch peers。
// T2 骨架先落消费面（plan §5-T2/T3 分工），T3 decide_connect 接线后摘除本 allow
#[allow(dead_code)]
pub(crate) fn drain_pending(session_id: &str) -> Vec<Cand> {
    let mut table = pending().lock().expect("pending poisoned");
    let entries = std::mem::take(&mut *table);
    entries
        .into_iter()
        .filter(|e| e.session_id == session_id)
        .flat_map(|e| e.cands)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 全局静态（pending/gate）跨测试共享且测试默认并行——串行锁防互踩：
    /// 各测试先持锁再 `reset_routing()` 钉路由起点，断言才可 Deterministic。
    static TEST_LOCK: Mutex<()> = Mutex::new(());

    /// 钉路由起点：清 pending 表 + 弃现 rx（tx 随之死亡，下一 take_rx 换新通道）。
    fn reset_routing() {
        pending().lock().expect("pending poisoned").clear();
        drop(take_rx());
    }

    fn cand(kind: &str, ip: &str, port: u16) -> Cand {
        Cand {
            kind: kind.to_string(),
            ip: ip.to_string(),
            port,
            priority: 100,
        }
    }

    fn cands_json(v: Vec<Cand>) -> JsonValue {
        serde_json::to_value(v).expect("test cands serialize")
    }

    /// ① 路由面：rx 在场 → 帧进通道缓冲（pending 空）；rx 弃后 → 帧退回 pending
    /// 表（drain 可取）。
    #[test]
    fn push_routes_channel_then_pending() {
        let _guard = TEST_LOCK.lock().unwrap();
        reset_routing();
        let mut rx = take_rx(); // 持有 rx：路由走通道

        push_peer_candidates("sess-a", cands_json(vec![cand("lan", "192.168.1.5", 5000)]))
            .expect("push must succeed");
        assert!(
            drain_pending("sess-a").is_empty(),
            "rx 在场：帧缓冲在通道，pending 必空"
        );
        // 通道缓冲帧应达（try_recv 零等待——unbounded 通道 send 即就绪）
        let got = rx.try_recv().expect("buffered frame must be in channel");
        assert_eq!(got.session_id, "sess-a");
        assert_eq!(got.cands, vec![cand("lan", "192.168.1.5", 5000)]);

        // rx 弃：tx 死 → push 退回 pending 表
        drop(rx);
        push_peer_candidates(
            "sess-a",
            cands_json(vec![cand("ipv4_srflx", "203.0.113.9", 6000)]),
        )
        .expect("push must succeed");
        let drained = drain_pending("sess-a");
        assert_eq!(
            drained,
            vec![cand("ipv4_srflx", "203.0.113.9", 6000)],
            "rx 弃后帧必须落 pending 表且 drain 可取"
        );
    }

    /// ② drain/异 session 拒：同表两会话条目，drain 只取匹配方的候选，异 session
    /// 条目随 drain 一并拒收（丢弃，二次 drain 得空——陈旧帧不滞留）。
    #[test]
    fn drain_takes_matching_and_rejects_foreign() {
        let _guard = TEST_LOCK.lock().unwrap();
        reset_routing(); // tx 已死：两帧均落 pending 表（本用例考 drain 面）

        push_peer_candidates("sess-keep", cands_json(vec![cand("lan", "10.0.0.2", 7000)]))
            .expect("push keep");
        push_peer_candidates(
            "sess-other",
            cands_json(vec![cand("lan", "10.0.0.3", 7001)]),
        )
        .expect("push other");

        let drained = drain_pending("sess-keep");
        assert_eq!(
            drained,
            vec![cand("lan", "10.0.0.2", 7000)],
            "只取匹配会话候选"
        );
        assert!(
            drain_pending("sess-other").is_empty(),
            "异 session 条目必须被拒收（丢弃），不滞留不给后续会话"
        );
        assert!(drain_pending("sess-keep").is_empty(), "drain 后表净");
    }

    /// ③ push 校验（命令壳入参防线）：空 session_id / 非数组 / 条目缺字段 → Err
    /// 且零副作用（不落表不进通道）。
    #[test]
    fn push_rejects_bad_session_or_shape() {
        let _guard = TEST_LOCK.lock().unwrap();
        reset_routing();

        assert!(
            push_peer_candidates("", cands_json(vec![cand("lan", "10.0.0.1", 1)])).is_err(),
            "空 session_id 必拒"
        );
        assert!(
            push_peer_candidates("sess-x", JsonValue::Array(vec![JsonValue::Null])).is_err(),
            "条目非对象形状必整批拒"
        );
        assert!(
            push_peer_candidates(
                "sess-x",
                serde_json::json!([{"type": "lan", "ip": "10.0.0.1"}])
            )
            .is_err(),
            "缺 port/priority 字段必拒（server kept 原文恒四键）"
        );
        assert!(drain_pending("sess-x").is_empty(), "被拒批零副作用：不落表");
    }

    /// ④ take_rx 换道重接：rx 弃后再 take_rx 得新通道，push 直投新 rx（T3 决策流
    /// 在场期间的增量路径）。
    #[test]
    fn take_rx_rearms_fresh_channel() {
        let _guard = TEST_LOCK.lock().unwrap();
        reset_routing();

        drop(take_rx()); // 槽位空 + 旧 tx 死
        let mut rx2 = take_rx(); // 换新通道
        push_peer_candidates("sess-b", cands_json(vec![cand("lan", "172.16.0.9", 8000)]))
            .expect("push must route to fresh channel");
        let got = rx2
            .try_recv()
            .expect("frame must arrive on re-armed channel");
        assert_eq!(got.session_id, "sess-b");
        assert_eq!(got.cands, vec![cand("lan", "172.16.0.9", 8000)]);
    }
}
