//! SendReport 会话结算（plan T6 逐字字段集）。
//!
//! `events_dropped` 为 C-12 保留字段：现行事件面 = sink 直调（不丢事件），恒 0——字段留在位
//! 以防未来切队列式 sink 时破坏调用方字段兼容。

/// 一次 run_send 的会话结算（plan T6 逐字字段名与序）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SendReport {
    /// 清单文件数。
    pub files: usize,
    /// 写穿透确认的分片总数（C-6 ACK 计数）。
    pub chunks_confirmed: u64,
    /// 确认分片的字节总量。
    pub bytes_confirmed: u64,
    /// 退避重传触发次数（C-8）。
    pub retransmits: u64,
    /// 从镜像缓存取用的分片数（C-9 ServedFromCache 计数）。
    pub from_cache: u64,
    /// 事件丢弃数（C-12 保留字段，直调 sink 恒 0）。
    pub events_dropped: u64,
}

impl SendReport {
    /// T6 占位结算（全零）：对账段完成即返回本值。**T7 合入推送/ACK 环时删除本函数**，
    /// 改为真实计数返回（plan R-8 防字面执行者遗留）。
    pub fn stub() -> Self {
        SendReport {
            files: 0,
            chunks_confirmed: 0,
            bytes_confirmed: 0,
            retransmits: 0,
            from_cache: 0,
            events_dropped: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// stub 全零（T7 删除前的契约锁：对账段不得伪造任何计数）。
    #[test]
    fn stub_is_all_zero() {
        let r = SendReport::stub();
        assert_eq!(
            r,
            SendReport {
                files: 0,
                chunks_confirmed: 0,
                bytes_confirmed: 0,
                retransmits: 0,
                from_cache: 0,
                events_dropped: 0,
            }
        );
    }
}
