//! SendEvent 事件面 + EventSink（契约 C-12 逐字）。
//!
//! 引擎零日志依赖（GC4）：一切可观测性走本事件面。sink 直调（同步 `on_event`），
//! 通知语义——sink 实现必须非阻塞（阻塞即拖慢发送环，属调用方实现责任）；
//! `SendReport.events_dropped` 为保留字段恒 0（直调不丢事件，T7 session 层落地）。

/// 发送引擎事件集（C-12 逐字；变体声明顺序与 C-12 文本一致）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendEvent {
    /// 会话启动（HELLO 发出后）：files = 清单文件数，total_bytes = 清单总字节。
    SessionStarted { files: usize, total_bytes: u64 },
    /// 单分片写穿透确认（C-6）：acked_in_file = 该文件已确认分片数，total_in_file = 分片总数。
    ChunkConfirmed {
        file_id: u8,
        chunk_index: u32,
        acked_in_file: u64,
        total_in_file: u64,
    },
    /// 单文件 DONE 已发（C-7；全分片已推送完毕）。
    FileDone { file_id: u8 },
    /// 单分片退避重传（C-8）：attempt 从 1 起，delay_ms = 本轮等待 `min(2^(n-1), 30)` 秒。
    Retrying {
        file_id: u8,
        chunk_index: u32,
        attempt: u32,
        delay_ms: u64,
    },
    /// 断点恢复（C-10）：skipped_chunks = |acked ∩ 对端 BITMAP| 预填计数。
    ResumedFromState { skipped_chunks: u64 },
    /// 分片从镜像缓存取到（C-9 重传取源路径，源文件已变）。
    ServedFromCache { file_id: u8, chunk_index: u32 },
    /// 非致命协议注记（如 C-5 时序外的 BITMAP 被忽略；致命违例走 SendError::Protocol）。
    ProtocolNote(&'static str),
    /// 终态镜像清理完成（C-9）：kept_state = state.json 是否保留（恒 true——例外三变体
    /// SourceLost/CacheLowSpace/StateCorrupt 不清理、不发本事件，abandoned 同）。
    TerminalCleaned { kept_state: bool },
}

/// 事件汇（C-12/T4 逐字签名：`Send` 上界 + 同步 `on_event`）。
/// 调用方注入实现（模式镜像 client/src-tauri/src/presence.rs EventSink）。
pub trait EventSink: Send {
    fn on_event(&mut self, ev: SendEvent);
}

/// 测试/采集用内存 sink（C-12/T4 逐字形态：元组结构 pub Vec 字段，事件按发送序落表）。
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct VecSink(pub Vec<SendEvent>);

impl VecSink {
    pub fn new() -> Self {
        VecSink(Vec::new())
    }
}

impl EventSink for VecSink {
    fn on_event(&mut self, ev: SendEvent) {
        self.0.push(ev);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// VecSink 按发送序收集事件（顺序断言——T7 集成测试依赖此序语义）。
    #[test]
    fn vec_sink_collects_in_order() {
        let mut sink = VecSink::new();
        sink.on_event(SendEvent::SessionStarted {
            files: 1,
            total_bytes: 3,
        });
        sink.on_event(SendEvent::FileDone { file_id: 0 });
        sink.on_event(SendEvent::TerminalCleaned { kept_state: true });
        assert_eq!(
            sink.0,
            vec![
                SendEvent::SessionStarted {
                    files: 1,
                    total_bytes: 3
                },
                SendEvent::FileDone { file_id: 0 },
                SendEvent::TerminalCleaned { kept_state: true },
            ]
        );
    }
}
