//! SendError 错误分类（契约 C-11 逐字变体集）。
//!
//! 全部会话错 = run_send 返回 Err 且流被关闭/放弃；引擎不重连（重连 = 调用方以同
//! session_id 重新 run_send）。手写 Display/Error（零新 dep，thiserror 不在钉版表）。

/// 发送引擎会话错误集（C-11 逐字；变体声明顺序与 C-11 文本一致）。
/// 不派生 PartialEq：`Io`/`CacheIo` 内嵌的 `std::io::Error` 无 PartialEq——测试断言用 `matches!`。
#[derive(Debug)]
pub enum SendError {
    /// 本地 I/O 错（源文件读/state.json 读写等非缓存路径）。
    Io(std::io::Error),
    /// 帧层/JSON 层协议违例（含 FrameTooLarge/UnknownType/BadVersion/BadManifest/越界——带静态描述串）。
    Protocol(&'static str),
    /// bitmap/verify 等待超时（C-8 时序；载荷 = 等待阶段静态描述）。
    Timeout(&'static str),
    /// 单分片退避重试超 retry_max（C-8；按 (file_id, chunk_index) 独立计数）。
    RetriesExhausted { file_id: u8, chunk_index: u32 },
    /// 单文件 VERIFY 失败周期数超 retry_max（C-7）。
    VerifyFailed { file_id: u8 },
    /// 源文件已变且缓存亦无该分片（C-9 暂停语义：恢复源文件后同 session_id 可续跑）。
    SourceLost { file_id: u8, chunk_index: u32 },
    /// cache_root 可用空间不足（C-9 空间守门；先于任何写盘判定）。
    CacheLowSpace { need: u64, avail: u64 },
    /// 镜像缓存 I/O 错（C-9：镜像写失败不自动降级为无缓存续传）。
    CacheIo(std::io::Error),
    /// state.json 损坏/版本不符（C-10：禁静默丢弃）。
    StateCorrupt(&'static str),
}

impl std::fmt::Display for SendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SendError::Io(e) => write!(f, "i/o error: {e}"),
            SendError::Protocol(why) => write!(f, "protocol violation: {why}"),
            SendError::Timeout(stage) => write!(f, "timeout waiting for {stage}"),
            SendError::RetriesExhausted {
                file_id,
                chunk_index,
            } => write!(
                f,
                "retries exhausted for file {file_id} chunk {chunk_index}"
            ),
            SendError::VerifyFailed { file_id } => {
                write!(f, "verify failed for file {file_id}")
            }
            SendError::SourceLost {
                file_id,
                chunk_index,
            } => write!(
                f,
                "source lost for file {file_id} chunk {chunk_index} (cache miss; restore source to resume)"
            ),
            SendError::CacheLowSpace { need, avail } => {
                write!(f, "cache low space: need {need} bytes, avail {avail} bytes")
            }
            SendError::CacheIo(e) => write!(f, "mirror cache i/o error: {e}"),
            SendError::StateCorrupt(why) => write!(f, "state.json corrupt: {why}"),
        }
    }
}

impl std::error::Error for SendError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            // 两个 io 内嵌变体透传源错：Display 只给一行摘要，定位细节靠 source 链
            SendError::Io(e) | SendError::CacheIo(e) => Some(e),
            _ => None,
        }
    }
}

impl From<std::io::Error> for SendError {
    fn from(e: std::io::Error) -> Self {
        SendError::Io(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // 调 source() 需 trait 在 scope（镜像 wire transfer.rs 测试模式）
    use std::error::Error as _;

    /// From<std::io::Error> 映射 Io 变体（C-11/T4 逐字要求）。
    #[test]
    fn from_io_error_maps_to_io_variant() {
        let e: SendError = std::io::Error::other("boom").into();
        assert!(matches!(e, SendError::Io(_)));
    }

    /// 全变体 Display 冒烟（表驱动具名；新增变体漏分支由编译期 match 兜底，
    /// 此测试锁消息非空与 source 链形状）。
    #[test]
    fn display_smoke_all_variants() {
        let cases: Vec<SendError> = vec![
            SendError::Io(std::io::Error::other("x")),
            SendError::Protocol("BadManifest: test"),
            SendError::Timeout("bitmap wait"),
            SendError::RetriesExhausted {
                file_id: 0,
                chunk_index: 3,
            },
            SendError::VerifyFailed { file_id: 1 },
            SendError::SourceLost {
                file_id: 1,
                chunk_index: 7,
            },
            SendError::CacheLowSpace { need: 10, avail: 5 },
            SendError::CacheIo(std::io::Error::other("y")),
            SendError::StateCorrupt("json parse failed"),
        ];
        for e in &cases {
            assert!(!e.to_string().is_empty());
        }
        // source 链：Io/CacheIo 透传源错，其余为 None
        assert!(cases[0].source().is_some());
        assert!(cases[7].source().is_some());
        assert!(cases[2].source().is_none());
    }
}
