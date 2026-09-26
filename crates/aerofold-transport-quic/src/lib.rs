//! AeroFold QUIC 打洞 fast-path（U-M2-05）。
//! T0 骨架：仅模块声明（litmus P3——空模块同建提交，cargo build 即绿；模块实现由 T1-T3 填充）。

pub mod conn;
pub mod controller;
pub mod freeze;
pub mod identity;
pub mod punch;
pub mod score;
pub mod testutil;
