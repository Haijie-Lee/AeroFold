//! AeroFold wire 契约 Rust 侧编解码（relay 面 U-M2-02 T6；transfer 面 U-C-02）。
//!
//! 契约唯一真源 = docs/architecture/wire-contract-relay.md（§3.4 CREDIT 帧 / §3.5 close code 注册表）；
//! transfer 面真源 = docs/architecture/wire-contract-transfer.md（U-C-02，C-0..C-14）。
//! Go↔Rust 防漂移机制（R3/V1）= 共享向量 `wire/vectors/*.json` 双吃：本 crate 测试直读
//! `../../wire/vectors/`（CARGO_MANIFEST_DIR 锚定），向量变更未同步两侧实现即测试红。

pub mod transfer;

/// CREDIT 帧定长（§3.4：WS BINARY 恰 8 字节 = `[0x01][credit:u56 big-endian]`；
/// G5 帧区分不变量：relay→client 方向恰 8 字节 ⇔ CREDIT）。
pub const CREDIT_FRAME_LEN: usize = 8;

/// u56 编码域上限（2^56-1）：帧布局只给 credit 留 7 字节，超出即高位截断——
/// encode 以 Result 拒绝而非静默截断（plan T6 钉形「返回 Result 防截断」）。
const U56_MAX: u64 = (1 << 56) - 1;

/// wire 面错误（本 crate 内最小自由定义；T7 `TransportError::Credit` 需要时可直接包装）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WireError {
    /// 长度 != 8：G5 判别面要求 relay→client 恰 8 字节才可能是 CREDIT。
    BadCreditLen,
    /// 版本字节 != 0x01：CREDIT 帧 v1 冻结（§3.4），非 1 即异版拒绝。
    BadCreditVersion,
    /// encode 输入 > 2^56-1，超出 u56 编码域。
    CreditOutOfRange,
    /// u16 不在 close code 注册表（§3.5 = 4000-4008）。
    UnknownCloseCode(u16),
}

impl std::fmt::Display for WireError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WireError::BadCreditLen => write!(f, "credit frame length != {CREDIT_FRAME_LEN}"),
            WireError::BadCreditVersion => write!(f, "credit frame version byte != 0x01"),
            WireError::CreditOutOfRange => {
                write!(f, "credit value exceeds u56 encoding domain (2^56-1)")
            }
            WireError::UnknownCloseCode(code) => {
                write!(f, "unknown close code {code} (registry = 4000-4008)")
            }
        }
    }
}

impl std::error::Error for WireError {}

/// 解码 CREDIT 帧：`[ver:u8=0x01][credit:u56 big-endian]` → credit 值
/// （语义 = 本次新增可发送字节数，非累计——§3.4）。
pub fn decode_credit(frame: &[u8]) -> Result<u64, WireError> {
    if frame.len() != CREDIT_FRAME_LEN {
        // 长度先判：G5 的 8 字节 ⇔ CREDIT 判别依赖此不变量
        return Err(WireError::BadCreditLen);
    }
    if frame[0] != 0x01 {
        return Err(WireError::BadCreditVersion);
    }
    let mut credit: u64 = 0;
    for &b in &frame[1..] {
        // 大端 7 字节拼装；7 字节上界天然 ≤ u56，无需域校验
        credit = (credit << 8) | u64::from(b);
    }
    Ok(credit)
}

/// 编码 CREDIT 帧：credit > 2^56-1 → Err（防高位截断，plan T6 钉形 Result 签名）。
pub fn encode_credit(credit: u64) -> Result<[u8; CREDIT_FRAME_LEN], WireError> {
    if credit > U56_MAX {
        return Err(WireError::CreditOutOfRange);
    }
    let mut frame = [0u8; CREDIT_FRAME_LEN];
    frame[0] = 0x01; // ver = 1（v1 冻结）
    for (i, byte) in frame[1..].iter_mut().enumerate() {
        // 帧内大端：frame[1] 权重 2^48 … frame[7] 权重 2^0
        *byte = (credit >> (8 * (6 - i))) as u8;
    }
    Ok(frame)
}

/// relay→client WS close code 注册表（§3.5 全表九行，含 4008）。
/// client→relay 仅允许 1000/1001，不入本表。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u16)]
pub enum CloseCode {
    /// 客户端超信用发送
    CreditOverflow = 4000,
    /// 会话池滞留且 ≥ STALL_S 零排空（双腿同关；15s 恒先于保活 30s）
    SlowConsumer = 4001,
    /// 对端腿断（含对端被 CGNAT 切）
    PeerGone = 4002,
    /// ticket exp 到期 / sid 未知或已 GC / 进程重启后重挂
    SessionExpired = 4003,
    /// 验签/claims 失败
    TicketInvalid = 4004,
    /// max_attach 耗尽（Hub 检查）
    SlotConflict = 4005,
    /// host 等待对端超时
    WaitPeerTimeout = 4006,
    /// 优雅停机
    ServerShutdown = 4007,
    /// 腿保活判死（入站断流 ≥30s）
    KeepaliveTimeout = 4008,
}

impl CloseCode {
    /// 注册表专名（与 closecodes.json `name` 字段、Go 侧常量名逐字一致——日志只记名不记值，G4）。
    pub const fn name(self) -> &'static str {
        match self {
            CloseCode::CreditOverflow => "CREDIT_OVERFLOW",
            CloseCode::SlowConsumer => "SLOW_CONSUMER",
            CloseCode::PeerGone => "PEER_GONE",
            CloseCode::SessionExpired => "SESSION_EXPIRED",
            CloseCode::TicketInvalid => "TICKET_INVALID",
            CloseCode::SlotConflict => "SLOT_CONFLICT",
            CloseCode::WaitPeerTimeout => "WAIT_PEER_TIMEOUT",
            CloseCode::ServerShutdown => "SERVER_SHUTDOWN",
            CloseCode::KeepaliveTimeout => "KEEPALIVE_TIMEOUT",
        }
    }

    /// u16 大端 2 字节小写 hex（§3.5：4000 → "0fa0"；与 closecodes.json `hex` 字段同构）。
    pub fn hex(self) -> String {
        format!("{:04x}", u16::from(self))
    }
}

impl From<CloseCode> for u16 {
    fn from(cc: CloseCode) -> u16 {
        cc as u16
    }
}

impl TryFrom<u16> for CloseCode {
    type Error = WireError;

    fn try_from(code: u16) -> Result<Self, WireError> {
        match code {
            4000 => Ok(CloseCode::CreditOverflow),
            4001 => Ok(CloseCode::SlowConsumer),
            4002 => Ok(CloseCode::PeerGone),
            4003 => Ok(CloseCode::SessionExpired),
            4004 => Ok(CloseCode::TicketInvalid),
            4005 => Ok(CloseCode::SlotConflict),
            4006 => Ok(CloseCode::WaitPeerTimeout),
            4007 => Ok(CloseCode::ServerShutdown),
            4008 => Ok(CloseCode::KeepaliveTimeout),
            _ => Err(WireError::UnknownCloseCode(code)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 十六进制串 → 字节（测试专用，避免为向量再引 hex 依赖）。
    fn decode_hex(s: &str) -> Vec<u8> {
        assert_eq!(s.len() % 2, 0, "odd-length hex: {s}");
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("valid hex digit"))
            .collect()
    }

    /// 加载 T1 共享向量。路径锚定 CARGO_MANIFEST_DIR 而非相对 cwd——
    /// cargo test 的 cwd 实现为 crate 根，但显式锚定后不受调用目录影响，
    /// `../../wire/vectors/` 与 plan T6 的向量路径逐字对应。
    fn load_vectors(file: &str) -> Vec<serde_json::Value> {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../wire/vectors/",);
        let raw = std::fs::read_to_string(format!("{path}{file}"))
            .expect("vector file missing: T1 wire/vectors/ 落盘必须先于 T6 测试");
        serde_json::from_str(&raw).expect("vector file is valid JSON array")
    }

    /// credit.json 逐向量 accept/reject（含 accept 向量的 encode round-trip）。
    /// 向量数与名单逐字 = T1 落盘（plan T6 验证期望：credit = 6）。
    #[test]
    fn credit_vectors_accept_and_reject() {
        let vectors = load_vectors("credit.json");
        assert_eq!(
            vectors.len(),
            6,
            "credit.json 向量数漂移：契约 = 6，先改向量再同步两侧"
        );

        let names: Vec<&str> = vectors
            .iter()
            .map(|v| v["name"].as_str().expect("vector has name"))
            .collect();
        assert_eq!(
            names,
            [
                "credit-v1-zero",
                "credit-burst-4096kb",
                "credit-initial-2mib",
                "credit-u56-max",
                "credit-wrong-version",
                "credit-truncated-7b",
            ],
            "向量名单漂移：T1 契约逐字"
        );

        for v in &vectors {
            let name = v["name"].as_str().unwrap();
            let bytes = decode_hex(v["hex"].as_str().unwrap());
            match v["expect"].as_str().unwrap() {
                "accept" => {
                    let credit = decode_credit(&bytes)
                        .unwrap_or_else(|e| panic!("{name}: expect accept, got {e}"));
                    // round-trip：accept 域内的值必须可由 encode_credit 复原逐字同帧
                    assert_eq!(
                        encode_credit(credit).unwrap(),
                        bytes[..],
                        "{name}: encode round-trip"
                    );
                }
                "reject" => {
                    assert!(decode_credit(&bytes).is_err(), "{name}: expect reject");
                }
                other => panic!("{name}: unknown expect = {other}"),
            }
        }
    }

    /// plan §3.4 逐字值钉断：4096KB → 0x400000、首灌 2MiB → 0x200000（R2-RB3）、u56 上限、零授予合法。
    #[test]
    fn credit_named_values_verbatim() {
        let vectors = load_vectors("credit.json");
        let find = |name: &str| -> u64 {
            let v = vectors.iter().find(|v| v["name"] == name).unwrap();
            decode_credit(&decode_hex(v["hex"].as_str().unwrap())).unwrap()
        };
        assert_eq!(
            find("credit-v1-zero"),
            0,
            "0 值授予合法（授予泵下限 0，R2-RB13）"
        );
        assert_eq!(find("credit-burst-4096kb"), 4_194_304);
        assert_eq!(find("credit-initial-2mib"), 2_097_152);
        assert_eq!(find("credit-u56-max"), 72_057_594_037_927_935); // 2^56-1
    }

    /// 编码域上界行为：恰 2^56-1 可编码，+1 起拒绝（Result 防截断）。
    #[test]
    fn encode_credit_rejects_above_u56_domain() {
        assert_eq!(
            encode_credit(72_057_594_037_927_935),
            Ok([0x01, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff])
        );
        assert_eq!(
            encode_credit(72_057_594_037_927_936),
            Err(WireError::CreditOutOfRange),
            "2^56 起必须 Err——静默截断 = 信用凭空放大"
        );
        assert_eq!(encode_credit(u64::MAX), Err(WireError::CreditOutOfRange));
    }

    /// 向量未覆盖的结构性补充：超长（9B）同拒——G5 长度不变量是「恰 8」非「≥8」。
    #[test]
    fn decode_credit_rejects_9_bytes() {
        let overlong = [0x01, 0, 0, 0, 0, 0, 0x40, 0x00, 0x00];
        assert_eq!(decode_credit(&overlong), Err(WireError::BadCreditLen));
    }

    /// closecodes.json 全表 round-trip：code↔name↔hex 三向比对（plan T6 验证期望）。
    /// 行数逐字 = 9（§3.5 全表含 4008——R2-RB14）。
    #[test]
    fn closecode_registry_round_trip_three_way() {
        let vectors = load_vectors("closecodes.json");
        assert_eq!(
            vectors.len(),
            9,
            "closecodes.json 行数漂移：§3.5 全表 = 9（含 4008）"
        );

        for v in &vectors {
            let code =
                u16::try_from(v["code"].as_u64().expect("vector has code")).expect("u16 code");
            let name = v["name"].as_str().expect("vector has name");
            let hex = v["hex"].as_str().expect("vector has hex");
            let cc = CloseCode::try_from(code)
                .unwrap_or_else(|e| panic!("code {code} not in registry: {e}"));
            assert_eq!(cc.name(), name, "code {code}: name 三向失配");
            assert_eq!(cc.hex(), hex, "code {code}: hex 三向失配");
            assert_eq!(
                u16::from(cc),
                code,
                "code {code}: variant→code round-trip 失配"
            );
        }
    }

    /// 注册表完备性独立于向量文件：九行专名逐一在案（向量丢失时本测试仍守底）。
    #[test]
    fn closecode_registry_complete_verbatim() {
        let registry = [
            (CloseCode::CreditOverflow, 4000, "CREDIT_OVERFLOW"),
            (CloseCode::SlowConsumer, 4001, "SLOW_CONSUMER"),
            (CloseCode::PeerGone, 4002, "PEER_GONE"),
            (CloseCode::SessionExpired, 4003, "SESSION_EXPIRED"),
            (CloseCode::TicketInvalid, 4004, "TICKET_INVALID"),
            (CloseCode::SlotConflict, 4005, "SLOT_CONFLICT"),
            (CloseCode::WaitPeerTimeout, 4006, "WAIT_PEER_TIMEOUT"),
            (CloseCode::ServerShutdown, 4007, "SERVER_SHUTDOWN"),
            (CloseCode::KeepaliveTimeout, 4008, "KEEPALIVE_TIMEOUT"),
        ];
        for (cc, code, name) in registry {
            assert_eq!(u16::from(cc), code);
            assert_eq!(cc.name(), name);
            assert_eq!(
                cc.hex(),
                format!("{code:04x}"),
                "{name}: hex 必须是 4 位小写零填充"
            );
            assert_eq!(
                CloseCode::try_from(code),
                Ok(cc),
                "{name}: TryFrom round-trip"
            );
        }
    }

    /// 表外 u16 一律拒绝：3999/4009 邻界、1000（client→relay 合法值）不在 relay 注册表。
    #[test]
    fn closecode_unknown_rejected() {
        assert_eq!(
            CloseCode::try_from(3999),
            Err(WireError::UnknownCloseCode(3999))
        );
        assert_eq!(
            CloseCode::try_from(4009),
            Err(WireError::UnknownCloseCode(4009))
        );
        assert_eq!(
            CloseCode::try_from(1000),
            Err(WireError::UnknownCloseCode(1000))
        );
    }
}
