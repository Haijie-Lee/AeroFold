//! AeroFold 接收传输引擎（U-R-01；契约真源 = docs/architecture/wire-contract-transfer.md，
//! U-C-02 冻结——本 crate 为其对偶实现，位图权威方在接收端，C-5/C-10）。
//!
//! 全环 = HELLO 消费→本地位图（SQLite 持久化）→BITMAP 上报→CHUNK 接收（crc32c 复算+
//! seek 定位写 .part）→写穿透 ACK（批量 16 条/1s 双触发）→DONE→整文件 BLAKE3 复算→
//! VERIFY→失败清位图重收环；.part+位图宕机恢复（FR-5.9/6.10/6.2）。
//! 引擎不建路（对偶 C-13：run_recv 吃泛型 AsyncRead+AsyncWrite，transport 为调用方职责）；
//! 零日志依赖（GC4：可观测性全走 [`event::RecvEvent`] 事件面）。
//!
//! 模块地图：
//! - [`config`]：RecvConfig 参数（重收环/ACK 批量双触发/复算分段）
//! - [`error`]：RecvError 会话错误集（plan §4 C-7 逐字）
//! - [`event`]：RecvEvent/RecvEventSink 事件面（plan §4 C-6 逐字）
//! - [`report`]：RecvReport 会话结算
//! - [`store`]：RecvStore SQLite 位图持久化（plan §4 C-3 逐字段 DDL）
//! - [`enum_sessions`]：recv root 残留会话枚举+位图导出（UC-04 T1/E2，禁副作用枚举）
//! - [`partfile`]：PartFile .part 定位写入器（plan §4 C-4：seek 写/逐片 flush/转正 rename）
//! - [`session`]：run_recv 会话核心（plan §4 C-5 完整环——对账段 + CHUNK/ACK 批双触发/
//!   DONE/VERIFY 单任务 select! 环 + VERIFY-fail 刷新位图重收环 + F6 转正/恢复幂等）
//! - 帧信封读写 = `aerofold_frameio` crate（U-R-01 T0 收编，双引擎共用）；transfer 编解码
//!   全经 `aerofold_wire`（GC-B2：本 crate 禁自写编解码）

pub mod config;
pub mod enum_sessions;
pub mod error;
pub mod event;
pub mod partfile;
pub mod report;
pub mod session;
pub mod store;

pub use config::RecvConfig;
pub use enum_sessions::{PartFileState, PartSessionSummary, list_part_sessions};
pub use error::RecvError;
pub use event::{RecvEvent, RecvEventSink, VecSink};
pub use partfile::PartFile;
pub use report::RecvReport;
pub use session::run_recv;
pub use store::{FileRow, RecvStore};
