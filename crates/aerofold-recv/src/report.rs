//! RecvReport 会话结算（plan §4 C-5 run_recv 返回值 / §9-0 F10 钉定字段集）。
//!
//! 字段语义（T4 落地口径）：计数全部按"一次 run_recv 生命周期"累计——VERIFY 失败
//! 重收环内重复收到的分片同时计入 chunks_acked（再确认）与 retransmits_seen（对端
//! 重传面）；bytes_total 只按分片载荷字节计（不含帧信封/协议头）；store 保留不计入
//! （库文件不是结算对象）。

/// 一次 run_recv 的会话结算（字段名与序 = F10 逐字）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecvReport {
    /// 通过整文件校验并完成转正的文件数。
    pub files_verified: usize,
    /// 接收并写穿透确认的分片载荷字节总量。
    pub bytes_total: u64,
    /// 写穿透确认的分片总数（含 VERIFY 失败环内的重传再确认）。
    pub chunks_acked: u64,
    /// 重复/重传分片计数（位图已列分片再到达、crc 错后重传补齐等）。
    pub retransmits_seen: u64,
}
