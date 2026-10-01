//! GC-B 向量双吃（plan §2 GC-B/GC-B2）：aerofold-recv 测试直吃 `wire/vectors/transfer-*.json`
//! 五件 40 向量（CARGO_MANIFEST_DIR 锚定，镜像 aerofold-wire transfer.rs 测试形态——
//! recv 侧断言与 wire/send 同源，向量变更未同步实现即本面测试红）。**GC-B2 零自有编解码**：
//! 本文件全部断言经 `aerofold_wire::transfer` 公共面执行，本 crate 禁自写 transfer 编解码。
//!
//! 向量清单（C-14 冻结）：hello 17 / bitmap 6 / chunk 6 / ack 5 / verify-done 6 = 40；
//! payload_json 类按 `frame_type` 字段路由（1→decode_hello / 2→decode_bitmap /
//! 4→decode_ack / 5→decode_done / 6→decode_verify），hex 类走帧信封 + decode_chunk。

use aerofold_wire::transfer::{
    decode_ack, decode_bitmap, decode_chunk, decode_done, decode_frame_header, decode_hello,
    decode_verify, encode_ack, encode_bitmap, encode_chunk, encode_done, encode_frame,
    encode_hello, encode_verify, AckBatch, Bitmap, Done, FrameType, Hello, TransferError, Verify,
    MAX_FRAME_LEN,
};

/// 加载共享向量（镜像 wire lib.rs CARGO_MANIFEST_DIR 锚定模式，路径 = `../../wire/vectors/`）。
fn load_vectors(file: &str) -> Vec<serde_json::Value> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../wire/vectors/");
    let raw = std::fs::read_to_string(format!("{path}{file}"))
        .expect("vector file missing: wire/vectors/transfer-*.json 落盘必须先于本测试");
    serde_json::from_str(&raw).expect("vector file is valid JSON array")
}

/// 十六进制串 → 字节（测试专用手写，禁 hex crate——GC12，镜像 wire 测试模式）。
fn decode_hex(s: &str) -> Vec<u8> {
    assert_eq!(s.len() % 2, 0, "odd-length hex: {s}");
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("valid hex digit"))
        .collect()
}

/// 测试侧解码结果容器（统一值级 round-trip 用；镜像 wire 测试形态）。
#[derive(Debug, PartialEq, Eq)]
enum TestFrame {
    Hello(Hello),
    Bitmap(Bitmap),
    Ack(AckBatch),
    Done(Done),
    Verify(Verify),
}

/// payload_json 类向量路由器（frame_type 字段 = 解码路由键；1/2/4/5/6 五路）。
fn decode_control_routed(frame_type: u64, payload: &[u8]) -> Result<TestFrame, TransferError> {
    match frame_type {
        1 => decode_hello(payload).map(TestFrame::Hello),
        2 => decode_bitmap(payload).map(TestFrame::Bitmap),
        4 => decode_ack(payload).map(TestFrame::Ack),
        5 => decode_done(payload).map(TestFrame::Done),
        6 => decode_verify(payload).map(TestFrame::Verify),
        other => panic!("vector frame_type out of routing table (1/2/4/5/6): {other}"),
    }
}

impl TestFrame {
    /// 值级 round-trip：re-encode → re-decode（键序/空白容忍，C-2——不做字节比对）。
    fn round_trip(&self) -> TestFrame {
        let bytes = match self {
            TestFrame::Hello(h) => encode_hello(h),
            TestFrame::Bitmap(b) => encode_bitmap(b),
            TestFrame::Ack(a) => encode_ack(a),
            TestFrame::Done(d) => encode_done(d),
            TestFrame::Verify(v) => encode_verify(v),
        };
        let frame_type = match self {
            TestFrame::Hello(_) => 1,
            TestFrame::Bitmap(_) => 2,
            TestFrame::Ack(_) => 4,
            TestFrame::Done(_) => 5,
            TestFrame::Verify(_) => 6,
        };
        decode_control_routed(frame_type, &bytes)
            .expect("re-encode of accepted frame must re-decode")
    }
}

/// transfer-hello.json 十七向量（C-14：accept×6 + reject×11；reject 变体逐字钉死防假绿）。
#[test]
fn hello_vectors() {
    let vectors = load_vectors("transfer-hello.json");
    assert_eq!(vectors.len(), 17, "向量数漂移：C-14 = 17");
    for v in &vectors {
        let name = v["name"].as_str().unwrap();
        let payload = v["payload_json"].as_str().unwrap().as_bytes();
        let frame_type = v["frame_type"].as_u64().unwrap();
        match v["expect"].as_str().unwrap() {
            "accept" => {
                let decoded = decode_control_routed(frame_type, payload)
                    .unwrap_or_else(|e| panic!("{name}: expect accept, got {e}"));
                assert_eq!(decoded.round_trip(), decoded, "{name}: accept round-trip");
            }
            "reject" => {
                let err = decode_control_routed(frame_type, payload)
                    .err()
                    .unwrap_or_else(|| panic!("{name}: expect reject"));
                match name {
                    "hello-bad-version-2" => {
                        assert!(
                            matches!(err, TransferError::BadVersion(2)),
                            "{name}: {err:?}"
                        )
                    }
                    "hello-ten-files"
                    | "hello-name-with-slash"
                    | "hello-name-drive-colon"
                    | "hello-name-forbidden-star"
                    | "hello-name-control-char"
                    | "hello-name-reserved-con"
                    | "hello-name-reserved-con-ext"
                    | "hello-name-trailing-dot"
                    | "hello-name-trailing-space"
                    | "hello-name-empty" => assert!(
                        matches!(err, TransferError::BadManifest(_)),
                        "{name}: {err:?}"
                    ),
                    other => panic!("{other}: reject 向量未登记变体断言"),
                }
            }
            other => panic!("{name}: unknown expect = {other}"),
        }
    }
}

/// transfer-bitmap.json 六向量（C-14：accept×3 + reject×3），accept 附字段抽验——
/// recv 为 BITMAP 权威方（C-5），本面向量即 recv 上报载荷的冻结契约。
#[test]
fn bitmap_vectors() {
    let vectors = load_vectors("transfer-bitmap.json");
    assert_eq!(vectors.len(), 6, "向量数漂移：C-14 = 6");
    for v in &vectors {
        let name = v["name"].as_str().unwrap();
        let payload = v["payload_json"].as_str().unwrap().as_bytes();
        let frame_type = v["frame_type"].as_u64().unwrap();
        match v["expect"].as_str().unwrap() {
            "accept" => {
                let decoded = decode_control_routed(frame_type, payload)
                    .unwrap_or_else(|e| panic!("{name}: expect accept, got {e}"));
                let expect = match name {
                    "bitmap-empty-fresh" => Bitmap {
                        file_id: 0,
                        contiguous: 0,
                        chunks: vec![],
                    },
                    "bitmap-sparse-with-contiguous" => Bitmap {
                        file_id: 0,
                        contiguous: 2,
                        chunks: vec![(0, 2_882_400_001), (1, 1_234_567_890), (5, 42)],
                    },
                    "bitmap-zero-crc-entry" => Bitmap {
                        file_id: 3,
                        contiguous: 1,
                        chunks: vec![(0, 0)],
                    },
                    other => panic!("{other}: accept 向量未登记字段抽验"),
                };
                match &decoded {
                    TestFrame::Bitmap(b) => assert_eq!(b, &expect, "{name}: 字段抽验"),
                    other => panic!("{name}: frame_type 2 must route to Bitmap, got {other:?}"),
                }
                assert_eq!(decoded.round_trip(), decoded, "{name}: accept round-trip");
            }
            "reject" => {
                let err = decode_control_routed(frame_type, payload)
                    .err()
                    .unwrap_or_else(|| panic!("{name}: expect reject"));
                match name {
                    "bitmap-bad-version-2" => {
                        assert!(
                            matches!(err, TransferError::BadVersion(2)),
                            "{name}: {err:?}"
                        )
                    }
                    "bitmap-duplicate-index" => assert!(
                        matches!(err, TransferError::DuplicateIndex),
                        "{name}: {err:?}"
                    ),
                    "bitmap-index-out-of-range" => assert!(
                        matches!(err, TransferError::IndexOutOfRange),
                        "{name}: {err:?}"
                    ),
                    other => panic!("{other}: reject 向量未登记变体断言"),
                }
            }
            other => panic!("{name}: unknown expect = {other}"),
        }
    }
}

/// transfer-chunk.json 六向量（C-14：accept×3 + reject×3；hex 类走帧信封 + decode_chunk）。
#[test]
fn chunk_vectors() {
    let vectors = load_vectors("transfer-chunk.json");
    assert_eq!(vectors.len(), 6, "向量数漂移：C-14 = 6");
    for v in &vectors {
        let name = v["name"].as_str().unwrap();
        let bytes = decode_hex(v["hex"].as_str().unwrap());
        // E4 自验约定：len=0 / 超上界两向量只含 5 字节头——头即判错、body 不读（C-1）
        let header: [u8; 5] = bytes[..5].try_into().expect("hex 向量至少含 5 字节头");
        match (v["expect"].as_str().unwrap(), name) {
            ("accept", _) => {
                let (len, ft) = decode_frame_header(&header)
                    .unwrap_or_else(|e| panic!("{name}: envelope header expect accept, got {e}"));
                assert_eq!(ft, FrameType::Chunk, "{name}: hex 类全为 CHUNK");
                assert_eq!(
                    len as usize,
                    bytes.len() - 4,
                    "{name}: len 语义（含 type 字节）"
                );
                let body = &bytes[5..len as usize + 4];
                let (h, data) =
                    decode_chunk(body).unwrap_or_else(|e| panic!("{name}: expect accept, got {e}"));
                let rebuilt = encode_frame(FrameType::Chunk, &encode_chunk(&h, data))
                    .expect("legal frame re-encode");
                assert_eq!(rebuilt, bytes, "{name}: frame round-trip");
            }
            ("reject", "chunk-len-zero") => {
                assert!(
                    matches!(decode_frame_header(&header), Err(TransferError::LenZero)),
                    "{name}"
                );
            }
            ("reject", "chunk-len-over-max") => {
                assert!(
                    matches!(decode_frame_header(&header), Err(TransferError::FrameTooLarge { len }) if len == MAX_FRAME_LEN + 1),
                    "{name}"
                );
            }
            ("reject", "chunk-truncated-header-8b") => {
                let (len, ft) =
                    decode_frame_header(&header).expect("envelope header legal for this vector");
                assert_eq!(ft, FrameType::Chunk);
                let body = &bytes[5..len as usize + 4];
                assert!(
                    matches!(decode_chunk(body), Err(TransferError::BadChunkHeader)),
                    "{name}"
                );
            }
            (other, name) => panic!("unlisted vector: {name} expect={other}"),
        }
    }
}

/// transfer-ack.json 五向量（C-14：accept×3 + reject×2），accept 附条目抽验——
/// ACK = recv 写穿透回执（C-6），本面向量即 recv 回执载荷的冻结契约。
#[test]
fn ack_vectors() {
    let vectors = load_vectors("transfer-ack.json");
    assert_eq!(vectors.len(), 5, "向量数漂移：C-14 = 5");
    for v in &vectors {
        let name = v["name"].as_str().unwrap();
        let payload = v["payload_json"].as_str().unwrap().as_bytes();
        let frame_type = v["frame_type"].as_u64().unwrap();
        match v["expect"].as_str().unwrap() {
            "accept" => {
                let decoded = decode_control_routed(frame_type, payload)
                    .unwrap_or_else(|e| panic!("{name}: expect accept, got {e}"));
                let expect_acks: Vec<(u8, u32)> = match name {
                    "ack-empty-batch" => vec![],
                    "ack-single" => vec![(0, 12)],
                    "ack-batch-16" => (0..16).map(|i| (0, i)).collect(),
                    other => panic!("{other}: accept 向量未登记条目抽验"),
                };
                match &decoded {
                    TestFrame::Ack(a) => assert_eq!(a.acks, expect_acks, "{name}: ack 条目"),
                    other => panic!("{name}: frame_type 4 must route to AckBatch, got {other:?}"),
                }
                assert_eq!(decoded.round_trip(), decoded, "{name}: accept round-trip");
            }
            "reject" => {
                let err = decode_control_routed(frame_type, payload)
                    .err()
                    .unwrap_or_else(|| panic!("{name}: expect reject"));
                match name {
                    "ack-bad-version-2" => {
                        assert!(
                            matches!(err, TransferError::BadVersion(2)),
                            "{name}: {err:?}"
                        )
                    }
                    "ack-index-out-of-range" => assert!(
                        matches!(err, TransferError::IndexOutOfRange),
                        "{name}: {err:?}"
                    ),
                    other => panic!("{other}: reject 向量未登记变体断言"),
                }
            }
            other => panic!("{name}: unknown expect = {other}"),
        }
    }
}

/// transfer-verify-done.json 六向量（C-14：accept×4 + reject×2；frame_type 5/6 双路由——E6）。
#[test]
fn verify_done_vectors() {
    let vectors = load_vectors("transfer-verify-done.json");
    assert_eq!(vectors.len(), 6, "向量数漂移：C-14 = 6");
    for v in &vectors {
        let name = v["name"].as_str().unwrap();
        let payload = v["payload_json"].as_str().unwrap().as_bytes();
        let frame_type = v["frame_type"].as_u64().unwrap();
        match v["expect"].as_str().unwrap() {
            "accept" => {
                let decoded = decode_control_routed(frame_type, payload)
                    .unwrap_or_else(|e| panic!("{name}: expect accept, got {e}"));
                let expect_frame = match name {
                    "done-normal" => TestFrame::Done(Done { file_id: 0 }),
                    "verify-ok-true" => TestFrame::Verify(Verify {
                        file_id: 0,
                        ok: true,
                    }),
                    "verify-ok-false" => TestFrame::Verify(Verify {
                        file_id: 2,
                        ok: false,
                    }),
                    "verify-key-order-tolerant" => TestFrame::Verify(Verify {
                        file_id: 1,
                        ok: true,
                    }),
                    other => panic!("{other}: accept 向量未登记抽验"),
                };
                assert_eq!(decoded, expect_frame, "{name}: 路由/字段抽验");
                assert_eq!(decoded.round_trip(), decoded, "{name}: accept round-trip");
            }
            "reject" => {
                let err = decode_control_routed(frame_type, payload)
                    .err()
                    .unwrap_or_else(|| panic!("{name}: expect reject"));
                match name {
                    "verify-bad-version-2" => {
                        assert!(
                            matches!(err, TransferError::BadVersion(2)),
                            "{name}: {err:?}"
                        )
                    }
                    "verify-missing-ok" => assert!(
                        matches!(err, TransferError::MissingField("ok")),
                        "{name}: {err:?}"
                    ),
                    other => panic!("{other}: reject 向量未登记变体断言"),
                }
            }
            other => panic!("{name}: unknown expect = {other}"),
        }
    }
}

/// 向量账目总锚（GC-B 计数证据）：五件恰 40 向量——上游向量增删未同步本面即红。
#[test]
fn vector_inventory_counts_40() {
    let counts: Vec<(&str, usize)> = [
        "transfer-hello.json",
        "transfer-bitmap.json",
        "transfer-chunk.json",
        "transfer-ack.json",
        "transfer-verify-done.json",
    ]
    .iter()
    .map(|f| (*f, load_vectors(f).len()))
    .collect();
    assert_eq!(
        counts,
        vec![
            ("transfer-hello.json", 17),
            ("transfer-bitmap.json", 6),
            ("transfer-chunk.json", 6),
            ("transfer-ack.json", 5),
            ("transfer-verify-done.json", 6),
        ]
    );
    assert_eq!(
        counts.iter().map(|(_, n)| n).sum::<usize>(),
        40,
        "C-14 = 40"
    );
}
