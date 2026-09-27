//! SendReport 会话结算（plan T6 逐字字段集）。
//!
//! 计数语义（T7）：逐事件累计——chunks_confirmed/bytes_confirmed 随 ChunkConfirmed（含
//! VERIFY 周期内的重传再确认），retransmits 随 Retrying（仅超时退避重发，VERIFY 周期不计），
//! from_cache 随 ServedFromCache；events_dropped 为 C-12 保留字段：现行事件面 = sink 直调
//! （不丢事件），恒 0——字段留在位以防未来切队列式 sink 时破坏调用方字段兼容。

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
