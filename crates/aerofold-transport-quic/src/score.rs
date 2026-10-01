//! 择优评分（U-M2-08 T5；契约矩阵 C-E 逐字）。
//!
//! 公式：`score = throughput_mbps * (1.0 - relay_penalty*is_relay) * (200.0 / (200.0 + rtt_ms))`
//! —— relay_penalty 惩罚中继路径的共享/绕行成本（锚 SRS :576）；rtt 因子半衰 200ms
//! （200ms RTT 时因子恰 0.5，单调递减有界）。**常量单点定义**：penalty 字面量只允许
//! 出现在 [`RELAY_PENALTY`] 声明一行，消费方（含测试）一律引用常量。

/// relay 路径罚分系数（SRS :576 锚；常量单点——penalty 字面量仅在本声明行出现，
/// 消费方含测试一律引用本常量）。
pub const RELAY_PENALTY: f64 = 0.35;

/// rtt 因子半衰参考值（ms）：rtt 取本值时因子恰 0.5。
pub const RTT_HALF_MS: f64 = 200.0;

/// 择优评分（C-E 公式逐字结构；常量单点见模块文档）。
pub fn path_score(throughput_mbps: f64, rtt_ms: f64, is_relay: bool) -> f64 {
    throughput_mbps
        * (1.0 - if is_relay { RELAY_PENALTY } else { 0.0 })
        * (RTT_HALF_MS / (RTT_HALF_MS + rtt_ms))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// u01 实测吞吐 fixture（relay 档，出处 .campaign/evidence/m2/u01-ws-relay-smoke.md :78 J2 行）。
    const U01_RELAY_THROUGHPUT: f64 = 5.54;
    /// u01 实测吞吐 fixture（echo 轮，出处同上 :17/:19/:21/:23）。
    const U01_ECHO_THROUGHPUT: f64 = 4.19;
    /// plan 步骤 4 钉扎的 rtt 三采样点。
    const RTT_SAMPLES: [f64; 3] = [10.0, 50.0, 200.0];

    /// plan 步骤 4：三采样点上 on-path/relay 比值恒 = 1/(1-relay_penalty)
    /// （rtt 因子对两路径同乘，比值中可约去——罚分必须与 rtt 无关）。
    #[test]
    fn score_relay_ratio_constant_across_rtt() {
        let expected = 1.0 / (1.0 - RELAY_PENALTY);
        for rtt in RTT_SAMPLES {
            let on = path_score(U01_RELAY_THROUGHPUT, rtt, false);
            let relay = path_score(U01_RELAY_THROUGHPUT, rtt, true);
            let ratio = on / relay;
            assert!(
                (ratio - expected).abs() < 1e-9,
                "rtt={rtt}: ratio {ratio} must equal 1/(1-relay_penalty)={expected}"
            );
        }
    }

    /// plan 步骤 4 心算期望（逐字）：4.19 × 1.0 × (200/250) = 3.352，容差 1e-9。
    #[test]
    fn score_u01_echo_onpath_expected_value() {
        let x = path_score(U01_ECHO_THROUGHPUT, 50.0, false);
        assert!((x - 3.352).abs() < 1e-9, "got {x}");
    }

    /// rtt 单调性（表驱动具名）：相邻采样点上 rtt 增大 score 必严格减小。
    #[test]
    fn score_rtt_monotonic_decreasing() {
        let cases = [
            ("10->50", 10.0, 50.0),
            ("50->200", 50.0, 200.0),
            ("10->200", 10.0, 200.0),
        ];
        for (name, lo, hi) in cases {
            let s_lo = path_score(U01_RELAY_THROUGHPUT, lo, false);
            let s_hi = path_score(U01_RELAY_THROUGHPUT, hi, false);
            assert!(
                s_lo > s_hi,
                "{name}: score must strictly decrease as rtt grows ({s_lo} vs {s_hi})"
            );
        }
    }

    /// 吞吐单调性（表驱动具名）：吞吐增大 score 必严格增大（on-path/relay 两态各一采样点）。
    #[test]
    fn score_throughput_monotonic_increasing() {
        let cases = [("on-path", false), ("relay", true)];
        for (name, is_relay) in cases {
            let lo = path_score(U01_ECHO_THROUGHPUT, 50.0, is_relay);
            let hi = path_score(U01_RELAY_THROUGHPUT, 50.0, is_relay);
            assert!(
                hi > lo,
                "{name}: score must strictly increase with throughput ({lo} -> {hi})"
            );
        }
    }

    /// 因子边界：零吞吐 → 零分（乘性公式零元）；rtt=0 → 因子 1（分数不超吞吐本身）；
    /// rtt=半衰点 → 因子恰 0.5。
    #[test]
    fn score_factor_boundaries() {
        assert_eq!(
            path_score(0.0, 50.0, false),
            0.0,
            "zero throughput must score zero"
        );
        assert_eq!(
            path_score(0.0, 50.0, true),
            0.0,
            "zero throughput must score zero (relay)"
        );
        let t = U01_ECHO_THROUGHPUT;
        assert!(
            (path_score(t, 0.0, false) - t).abs() < 1e-9,
            "rtt=0 must leave throughput unscaled"
        );
        assert!(
            (path_score(t, RTT_HALF_MS, false) - t * 0.5).abs() < 1e-9,
            "rtt at half-life must halve the score"
        );
    }
}
