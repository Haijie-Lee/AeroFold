//! SendConfig 发送参数（契约 C-8 窗口/退避/超时语义的配置面）。

use std::time::Duration;

/// 发送引擎可调参数（C-8；字段集 = plan T4 逐字，Default 值逐字 4/10s/8/8MiB/15s/15s）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SendConfig {
    /// 每文件 in-flight（已发未 ACK）分片数上界（C-8；默认 4 = FR-6.5 确定性语义）。
    pub window: usize,
    /// 单分片自发完起未确认的等待时长，超时进入退避重传（C-8）。
    pub ack_timeout: Duration,
    /// 分片级重试次数上界（C-8；退避序列 1/2/4/8/16/30/30/30，超限 = RetriesExhausted）。
    pub retry_max: u32,
    /// 分片大小字节（C-3 闭区间 [1MiB, 32MiB]；默认 8MiB = FR-6.1）。
    pub chunk_size: u32,
    /// 每文件 BITMAP 收齐等待超时（C-8；VERIFY-fail 后刷新 BITMAP 复用同值）。
    pub bitmap_wait_timeout: Duration,
    /// VERIFY 等待超时（C-8；收到任何合法帧重置计时）。
    pub verify_wait_timeout: Duration,
}

impl Default for SendConfig {
    fn default() -> Self {
        SendConfig {
            window: 4,
            ack_timeout: Duration::from_secs(10),
            retry_max: 8,
            chunk_size: 8 * 1024 * 1024,
            bitmap_wait_timeout: Duration::from_secs(15),
            verify_wait_timeout: Duration::from_secs(15),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Default 值逐字锁定（plan T4：4/10s/8/8MiB/15s/15s）——表驱动具名断言。
    #[test]
    fn default_values_match_plan() {
        let c = SendConfig::default();
        assert_eq!(c.window, 4, "window");
        assert_eq!(c.ack_timeout, Duration::from_secs(10), "ack_timeout");
        assert_eq!(c.retry_max, 8, "retry_max");
        assert_eq!(c.chunk_size, 8_388_608, "chunk_size");
        assert_eq!(
            c.bitmap_wait_timeout,
            Duration::from_secs(15),
            "bitmap_wait_timeout"
        );
        assert_eq!(
            c.verify_wait_timeout,
            Duration::from_secs(15),
            "verify_wait_timeout"
        );
    }
}
