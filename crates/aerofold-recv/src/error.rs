//! RecvError 错误分类（plan §4 C-7 逐字变体集）。
//!
//! 全部会话错 = run_recv 返回 Err 且流被关闭/放弃；引擎不重连（重连 = 调用方以同
//! session_id 重新 run_recv，位图/.part 恢复语义在 store/.part 面）。手写 Display/Error
//! （零新 dep，thiserror 不在钉版表——镜像 send error.rs 模式）。

/// 接收引擎会话错误集（C-7 逐字；变体声明顺序与 C-7 文本一致）。
/// 不派生 PartialEq：`Io`/`StoreError` 内嵌源错无 PartialEq——测试断言用 `matches!`。
#[derive(Debug)]
pub enum RecvError {
    /// 本地 I/O 错（.part 读写/rename/mkdir 等非 SQLite 路径）。
    Io(std::io::Error),
    /// 帧层/JSON 层/会话层协议违例（带静态描述串）。
    Protocol(&'static str),
    /// 等待超时。**reserved**——本版（U-R-01）零触发路径，U-R-02 探针面消费（§9-0 F7）。
    Timeout(&'static str),
    /// 单文件 VERIFY 失败清位图重收环周期数超 retry_max（C-5）。
    VerifyFailed { file_id: u8 },
    /// SQLite 存储层错（位图库读写/建表失败透传；open 阶段建表失败亦归此——禁静默重建）。
    StoreError(rusqlite::Error),
    /// 恢复态判定不符/库内容与契约形态损坏（C-10 对偶判定表；禁静默丢弃，镜像 send）。
    StateCorrupt(&'static str),
}

impl std::fmt::Display for RecvError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RecvError::Io(e) => write!(f, "i/o error: {e}"),
            RecvError::Protocol(why) => write!(f, "protocol violation: {why}"),
            RecvError::Timeout(stage) => write!(f, "timeout waiting for {stage}"),
            RecvError::VerifyFailed { file_id } => {
                write!(f, "verify failed for file {file_id} after retry loop")
            }
            RecvError::StoreError(e) => write!(f, "store error: {e}"),
            RecvError::StateCorrupt(why) => write!(f, "recv state corrupt: {why}"),
        }
    }
}

impl std::error::Error for RecvError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            // 两个内嵌源错变体透传：Display 只给一行摘要，定位细节靠 source 链
            RecvError::Io(e) => Some(e),
            RecvError::StoreError(e) => Some(e),
            _ => None,
        }
    }
}

impl From<std::io::Error> for RecvError {
    fn from(e: std::io::Error) -> Self {
        RecvError::Io(e)
    }
}

impl From<rusqlite::Error> for RecvError {
    fn from(e: rusqlite::Error) -> Self {
        RecvError::StoreError(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // 调 source() 需 trait 在 scope（镜像 send error.rs 测试模式）
    use std::error::Error as _;

    /// From<std::io::Error> 映射 Io 变体（C-7/T1 逐字要求）。
    #[test]
    fn from_io_error_maps_to_io_variant() {
        let e: RecvError = std::io::Error::other("boom").into();
        assert!(matches!(e, RecvError::Io(_)));
    }

    /// From<rusqlite::Error> 映射 StoreError 变体（C-7/T1 逐字要求）。
    #[test]
    fn from_rusqlite_error_maps_to_store_variant() {
        let e: RecvError = rusqlite::Error::InvalidParameterName("x".into()).into();
        assert!(matches!(e, RecvError::StoreError(_)));
    }

    /// 全变体 Display 冒烟（镜像 send display_smoke：新增变体漏分支由编译期 match 兜底，
    /// 此测试锁消息非空与 source 链形状）。
    #[test]
    fn display_smoke_all_variants() {
        let cases: Vec<RecvError> = vec![
            RecvError::Io(std::io::Error::other("x")),
            RecvError::Protocol("bad manifest"),
            RecvError::Timeout("bitmap wait"),
            RecvError::VerifyFailed { file_id: 1 },
            RecvError::StoreError(rusqlite::Error::InvalidParameterName("y".into())),
            RecvError::StateCorrupt("meta mismatch"),
        ];
        for e in &cases {
            assert!(!e.to_string().is_empty());
        }
        // source 链：Io/StoreError 透传源错，其余为 None
        assert!(cases[0].source().is_some());
        assert!(cases[4].source().is_some());
        assert!(cases[5].source().is_none());
    }
}
