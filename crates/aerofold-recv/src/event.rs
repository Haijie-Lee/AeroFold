//! RecvEvent 事件面 + RecvEventSink（plan §4 C-6 逐字 + §9-0 F10 钉定）。
//!
//! 引擎零日志依赖（GC4）：一切可观测性走本事件面。sink 直调（同步 `on_event`），
//! 通知语义——sink 实现必须非阻塞（阻塞即拖慢接收环，属调用方实现责任）。
//! G4 载荷纪律：session_id 只以前 8 字符入载荷（脱敏口径）；文件名可入载荷
//! （C-3 name 接收侧校验在先，不再构成注入面）。

/// 接收引擎事件集（C-6 逐字；变体声明顺序与 C-6 文本一致）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecvEvent {
    /// 会话启动（HELLO 消费后）：files = 清单文件数，total_bytes = 清单总字节。
    SessionStarted { files: usize, total_bytes: u64 },
    /// 单文件进度（分片写穿透落库后）：acked_in_file = 该文件已确认分片数，
    /// total_in_file = 分片总数。
    FileProgress {
        file_id: u8,
        acked_in_file: u64,
        total_in_file: u64,
    },
    /// 单文件 VERIFY 通过并完成转正（.part rename + verified=1 两步序之后）。
    FileVerified { file_id: u8 },
    /// 非致命协议注记（如 crc 错分片被丢弃不发 ACK；致命违例走 [`RecvError::Protocol`]）。
    ProtocolNote(&'static str),
    /// 会话终态：files_verified = 通过校验并转正的文件数，bytes_total = 全部确认字节。
    SessionDone {
        files_verified: usize,
        bytes_total: u64,
    },
}

/// 事件汇（C-6 逐字签名：`Send` 上界 + 同步 `on_event`，镜像 send EventSink 模式）。
pub trait RecvEventSink: Send {
    fn on_event(&mut self, ev: RecvEvent);
}

/// 测试/采集用内存 sink（镜像 send VecSink 逐字形态：元组结构 pub Vec 字段，事件按发送序落表）。
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct VecSink(pub Vec<RecvEvent>);

impl VecSink {
    pub fn new() -> Self {
        VecSink(Vec::new())
    }
}

impl RecvEventSink for VecSink {
    fn on_event(&mut self, ev: RecvEvent) {
        self.0.push(ev);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// VecSink 按发送序收集事件（顺序断言——T3/T4/T5 集成测试依赖此序语义）。
    #[test]
    fn vec_sink_collects_in_order() {
        let mut sink = VecSink::new();
        sink.on_event(RecvEvent::SessionStarted {
            files: 1,
            total_bytes: 3,
        });
        sink.on_event(RecvEvent::FileProgress {
            file_id: 0,
            acked_in_file: 1,
            total_in_file: 2,
        });
        sink.on_event(RecvEvent::FileVerified { file_id: 0 });
        sink.on_event(RecvEvent::SessionDone {
            files_verified: 1,
            bytes_total: 3,
        });
        assert_eq!(
            sink.0,
            vec![
                RecvEvent::SessionStarted {
                    files: 1,
                    total_bytes: 3
                },
                RecvEvent::FileProgress {
                    file_id: 0,
                    acked_in_file: 1,
                    total_in_file: 2
                },
                RecvEvent::FileVerified { file_id: 0 },
                RecvEvent::SessionDone {
                    files_verified: 1,
                    bytes_total: 3
                },
            ]
        );
    }
}
