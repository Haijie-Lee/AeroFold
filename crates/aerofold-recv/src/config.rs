//! RecvConfig 接收参数（plan §4 C-7 / §9-0 F10 钉定清单）。

use std::time::Duration;

/// 接收引擎可调参数（F10 逐字字段集；Default 值逐字 8/16/1s/64MiB）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecvConfig {
    /// VERIFY 失败清位图重收环周期上界（C-5；超限 = [`RecvError::VerifyFailed`]）。
    pub retry_max: u32,
    /// ACK 批量条数触发阈值（C-5 写穿透批量双触发之一：攒满即 flush）。
    pub ack_batch_n: usize,
    /// ACK 批量时间触发间隔（C-5 双触发之二：距上次 flush 超时即 flush——低速率会话的
    /// 保活上界）。
    pub ack_flush_interval: Duration,
    /// 整文件 BLAKE3 流式复算的分段字节（C-8 保活：段间发空 ACK 帧，防长文件复算期
    /// 对端超时；段粒度钉为可注入参数 = 测试面）。
    pub rehash_segment_bytes: u64,
    /// Ok 收尾宽限窗（PC-02 GUI 验收 2026-10-04 实锤）：VERIFY 已 FIN 写出后，连接
    /// Drop（strict 直连腿 = quinn Connection drop → CONNECTION_CLOSE）背靠背出发，
    /// 对端 VerifyWait 可能尚未读出 VERIFY 即收 close → stream reset → 发端
    /// SendError 误报「传输失败」（数据全量已确认，纯收尾误判）。宽限 = shutdown 后
    /// 持连等待对端读走终帧再放行 Drop；仅 Ok 路径生效（Err 路径即时收口）。
    pub close_grace_ms: u64,
}

impl Default for RecvConfig {
    fn default() -> Self {
        RecvConfig {
            retry_max: 8,
            ack_batch_n: 16,
            ack_flush_interval: Duration::from_secs(1),
            rehash_segment_bytes: 64 * 1024 * 1024,
            close_grace_ms: 2_000,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Default 值逐字锁定（plan §4 C-7：8/16/1s/64MiB）——表驱动具名断言。
    #[test]
    fn default_values_match_plan() {
        let c = RecvConfig::default();
        assert_eq!(c.retry_max, 8, "retry_max");
        assert_eq!(c.ack_batch_n, 16, "ack_batch_n");
        assert_eq!(
            c.ack_flush_interval,
            Duration::from_secs(1),
            "ack_flush_interval"
        );
        assert_eq!(c.rehash_segment_bytes, 64 * 1024 * 1024, "rehash_segment");
        assert_eq!(c.close_grace_ms, 2_000, "close_grace_ms");
    }
}
