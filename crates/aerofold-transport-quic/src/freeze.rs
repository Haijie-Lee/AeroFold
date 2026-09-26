//! 冻结晋升控制帧（U-M2-05 T3；契约矩阵 freeze.rs 段）。
//!
//! 线格式 9B：1B type + u64BE count（count=stream 0 应用字节自计数，R1-F5 口径——
//! 禁用 relay 的密文域 ConnStats 作冻结计数依据）。走 QUIC 控制流 stream 1；
//! host 恒为发起方、guest 只 ACK（R2-F-R2A-2：角色确定性=无发起竞态）。
//! T4 quicprobe 的 FREEZE/ACK 编解码与计数比较逻辑从本模块导入复用（litmus P18——探针内零复制实现）。

/// FREEZE 帧类型字节：host→guest 晋升发起（停顿点冻结）。
pub const FREEZE: u8 = 0x01;

/// FREEZE_ACK 帧类型字节：guest 回执（count 原样 echo）。
pub const FREEZE_ACK: u8 = 0x02;

/// 帧长恒 9B（1B type + 8B count u64BE）。
pub const FRAME_LEN: usize = 9;

/// 单条控制帧。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FreezeFrame {
    pub kind: u8,
    pub count: u64,
}

/// 解码失败：长度不符或 type 字节出域。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Malformed;

/// 编码：1B type + u64BE count（线序全大端 BE）。
pub fn encode_frame(f: &FreezeFrame) -> [u8; FRAME_LEN] {
    let mut out = [0u8; FRAME_LEN];
    out[0] = f.kind;
    out[1..9].copy_from_slice(&f.count.to_be_bytes());
    out
}

/// 解码：长度必须恰 9B 且 type ∈ {FREEZE, FREEZE_ACK}，否则 Malformed。
pub fn decode_frame(buf: &[u8]) -> Result<FreezeFrame, Malformed> {
    if buf.len() != FRAME_LEN {
        return Err(Malformed);
    }
    let kind = match buf[0] {
        FREEZE | FREEZE_ACK => buf[0],
        _ => return Err(Malformed),
    };
    // 切片长度已由 FRAME_LEN 检查钉死，try_into 不可失败
    let count = u64::from_be_bytes(buf[1..9].try_into().expect("9-1=8 bytes"));
    Ok(FreezeFrame { kind, count })
}

/// 计数比对判据（litmus P18 单源）：host 校验 ACK echo == last_seq、
/// guest 校验 drain 后自计 bytes_in == count，两侧同走此谓词，T4 探针导入复用。
pub fn counts_match(freeze_count: u64, observed: u64) -> bool {
    freeze_count == observed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 线字节序钉死：1B type 在前 + u64BE count；往返逐字节相等。
    #[test]
    fn freeze_frame_roundtrip() {
        let f = FreezeFrame {
            kind: FREEZE,
            count: 0x0102030405060708,
        };
        let bytes = encode_frame(&f);
        assert_eq!(bytes.len(), 9);
        assert_eq!(bytes[0], 0x01);
        assert_eq!(&bytes[1..9], &0x0102030405060708u64.to_be_bytes());
        assert_eq!(decode_frame(&bytes), Ok(f));

        let ack = FreezeFrame {
            kind: FREEZE_ACK,
            count: 131072,
        };
        assert_eq!(decode_frame(&encode_frame(&ack)), Ok(ack));
        assert!(counts_match(131072, 131072));
        assert!(!counts_match(131072, 131071));
    }

    /// 负向：<9B / 超长 / 非法 type → Malformed。
    #[test]
    fn freeze_frame_rejects_bad() {
        let full = encode_frame(&FreezeFrame {
            kind: FREEZE,
            count: 1,
        });
        assert_eq!(decode_frame(&full[..8]), Err(Malformed));
        let mut overlong = full.to_vec();
        overlong.push(0);
        assert_eq!(decode_frame(&overlong), Err(Malformed));
        let mut bad_kind = full;
        bad_kind[0] = 0x03;
        assert_eq!(decode_frame(&bad_kind), Err(Malformed));
    }

    /// T6 具名测试（②对称用例·表驱动）：KI-019 对称冻结后两侧判定同走 counts_match——
    /// host 向（FREEZE last_seq vs ACK echo / guest_seq vs host drain）与 guest 向
    /// （FREEZE count vs guest drain / guest_seq vs host echo）四形态 + 零计数边界。
    #[test]
    fn counts_match_symmetric_roles() {
        let cases = [
            ("host_freeze_echo_ok", 131072, 131072, true),
            ("host_freeze_echo_mismatch", 131072, 131071, false),
            ("guest_drain_ok", 4096, 4096, true),
            ("guest_drain_mismatch", 4096, 4097, false),
            ("host_symmetric_drain_ok", 8192, 8192, true),
            ("host_symmetric_drain_mismatch", 8192, 8191, false),
            ("guest_seq_echo_ok", 2048, 2048, true),
            ("guest_seq_echo_mismatch", 2048, 4096, false),
            ("zero_count_symmetric", 0, 0, true),
        ];
        for (name, freeze_count, observed, expect) in cases {
            assert_eq!(
                counts_match(freeze_count, observed),
                expect,
                "case {name}: counts_match({freeze_count}, {observed}) must be {expect}"
            );
        }
    }
}
