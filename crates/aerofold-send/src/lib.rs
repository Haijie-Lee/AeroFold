//! AeroFold 发送传输引擎（U-C-02；契约真源 = docs/architecture/wire-contract-transfer.md）。
//!
//! 全环 = HELLO→位图对账→窗口化分片推送→写穿透 ACK→指数退避重试→FR-6.17 镜像缓存。
//! 引擎不建路（C-13：transport 为既有 crate 职责，run_send 吃泛型 AsyncRead+AsyncWrite）；
//! 零日志依赖（GC4：可观测性全走 [`event::SendEvent`] 事件面）。
//!
//! 模块地图：
//! - [`config`]：SendConfig 参数（窗口/退避/超时/分片大小）
//! - [`error`]：SendError 会话错误集（C-11 逐字）
//! - [`event`]：SendEvent/EventSink 事件面（C-12 逐字）
//! - [`manifest`]：FileEntry/build_manifest 源文件清单快照（C-3 发送侧）
//! - [`state`]：SessionState/state.json 持久化（C-10）
//! - [`cache`]：MirrorCache 镜像缓存（C-9）
//! - [`cache_gov`]：镜像缓存生命周期治理（TTL 扫描/容量 LRU/空间压力驱逐，T3 件②）
//! - [`session`]：SendSession/run_send 会话核心（C-8 阶段序全环：对账→窗口化推送→写穿透
//!   ACK→指数退避重传→DONE/VERIFY 终局环）
//! - C-1 帧信封异步读写助手 = `aerofold_frameio` crate（U-R-01 收编自本 crate，双 crate
//!   共用；本 crate 经下方 pub use 转出口保持既有符号路径不变）
//! - [`report`]：SendReport 会话结算

pub mod cache;
pub mod cache_gov;
pub mod config;
pub mod error;
pub mod event;
pub mod manifest;
pub mod report;
pub mod session;
pub mod state;

pub use aerofold_frameio::{read_frame, write_frame};
pub use cache::MirrorCache;
pub use config::SendConfig;
pub use error::SendError;
pub use event::{EventSink, SendEvent, VecSink};
pub use manifest::{build_manifest, FileEntry};
pub use report::SendReport;
pub use session::{run_send, SendSession};
pub use state::{FileState, SessionState};
