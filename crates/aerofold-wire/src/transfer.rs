//! AeroFold 客户端↔客户端文件传输协议编解码（U-C-02 T3）。
//!
//! 契约唯一真源 = docs/architecture/wire-contract-transfer.md（C-0..C-14）；本模块符号名/常量值/
//! 校验集与 C-1..C-7 逐字对应。向量 = wire/vectors/transfer-*.json（五件 40 向量，双实现同吃）。
//! 分层纪律：本模块只做编解码与帧层校验——CRC 复算、位图权威判定、会话时序全在引擎层
//! （C-4：crc32c 随帧透传不验，校验责任 = 接收端写入前）。

use serde::Serialize;
use std::collections::HashSet;

/// 帧信封长度上界（C-1 逐字值）：= 32 MiB + 64 KiB = 33_554_432 + 65_536 = 0x0201_0000。
/// len 恰等上界合法，超出即 `FrameTooLarge`，读方必须关闭流。
pub const MAX_FRAME_LEN: u32 = 33_619_968;

/// CHUNK 二进制头长度（C-4）：`[file_id:u8][chunk_index:u32 BE][crc32c:u32 BE]` 恰 9 字节；
/// 分片字节数 = len − 10（len 含 type 字节，C-1）。
pub const CHUNK_HEADER_LEN: usize = 9;

/// transfer 面错误（C-11 协议错的 codec 层形态）。
/// 不派生 PartialEq：`Json` 变体内嵌的 `serde_json::Error` 无 PartialEq——测试断言用 `matches!`。
#[derive(Debug)]
pub enum TransferError {
    /// 帧长超 MAX_FRAME_LEN（C-1；len = 越界值）。
    FrameTooLarge { len: u32 },
    /// 帧长 = 0（C-1 下界：len 最小 1，含 type 字节）。
    LenZero,
    /// type 字节不在 C-2 注册表（0x01..0x06）。
    UnknownType(u8),
    /// 控制帧 `v` 非恰整数 1（C-2；载荷 = 实际值截断到 u8 的报告值，缺失/负数/浮点/域外报 0——判定只看变体）。
    BadVersion(u8),
    /// JSON 层违例（非法 JSON 文本/字段类型错），透传 serde_json 源错保留精确位置信息。
    Json(serde_json::Error),
    /// CHUNK payload 不足 9 字节头（C-4）。
    BadChunkHeader,
    /// HELLO manifest 形态违例（C-3 校验集；载荷 = 违例原因静态描述）。
    BadManifest(&'static str),
    /// 整数域越界（chunk_index/file_id 等超出其线格式域，C-5/C-6 codec 级）。
    IndexOutOfRange,
    /// BITMAP chunks 内 chunk_index 重复（C-5 codec 可判）。
    DuplicateIndex,
    /// 必需 JSON 字段缺失（如 VERIFY 缺 `ok`，E6）。
    MissingField(&'static str),
}

impl std::fmt::Display for TransferError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TransferError::FrameTooLarge { len } => {
                write!(f, "frame len {len} exceeds MAX_FRAME_LEN ({MAX_FRAME_LEN})")
            }
            TransferError::LenZero => write!(f, "frame len = 0 below protocol minimum 1 (C-1)"),
            TransferError::UnknownType(b) => write!(
                f,
                "unknown frame type 0x{b:02x} (C-2 registry = 0x01..0x06)"
            ),
            TransferError::BadVersion(v) => {
                write!(f, "control frame v must be exactly integer 1, got {v}")
            }
            TransferError::Json(e) => write!(f, "control frame JSON layer error: {e}"),
            TransferError::BadChunkHeader => write!(
                f,
                "chunk payload shorter than {CHUNK_HEADER_LEN}-byte header"
            ),
            TransferError::BadManifest(why) => write!(f, "manifest violation: {why}"),
            TransferError::IndexOutOfRange => write!(f, "integer field exceeds its wire domain"),
            TransferError::DuplicateIndex => write!(f, "bitmap chunk_index duplicated"),
            TransferError::MissingField(k) => write!(f, "required JSON field missing: {k}"),
        }
    }
}

impl std::error::Error for TransferError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            // Json 变体透传源错：Display 只给一行摘要，定位细节靠 source 链
            TransferError::Json(e) => Some(e),
            _ => None,
        }
    }
}

/// 帧类型注册表（C-2 全表六行，表外值 = `UnknownType`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameType {
    Hello = 0x01,
    Bitmap = 0x02,
    Chunk = 0x03,
    Ack = 0x04,
    Done = 0x05,
    Verify = 0x06,
}

impl TryFrom<u8> for FrameType {
    type Error = TransferError;

    fn try_from(b: u8) -> Result<Self, TransferError> {
        match b {
            0x01 => Ok(FrameType::Hello),
            0x02 => Ok(FrameType::Bitmap),
            0x03 => Ok(FrameType::Chunk),
            0x04 => Ok(FrameType::Ack),
            0x05 => Ok(FrameType::Done),
            0x06 => Ok(FrameType::Verify),
            _ => Err(TransferError::UnknownType(b)),
        }
    }
}

/// HELLO 会话清单（C-3）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hello {
    pub session_id: String,
    pub chunk_size: u32,
    pub files: Vec<HelloFile>,
}

/// HELLO 单文件条目（C-3）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HelloFile {
    pub file_id: u8,
    pub name: String,
    pub size: u64,
    pub blake3: String,
}

/// BITMAP 权威位图（C-5）：chunks = 稀疏 `[chunk_index, crc32c]` 条目，crc 信息面透传不验；
/// 列出的 = 跳过，未列出且 < 分片总数的 = 待（重）传。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bitmap {
    pub file_id: u8,
    pub contiguous: u32,
    pub chunks: Vec<(u32, u32)>,
}

/// CHUNK 头字段（C-4）：crc32c 透传，编解码层不校验。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChunkHeader {
    pub file_id: u8,
    pub chunk_index: u32,
    pub crc32c: u32,
}

/// ACK 批量回执（C-6）：条目 = `[file_id, chunk_index]`，空批量合法（保活形）。
/// codec 只判 u8/u32 域越界；重复/未知条目的忽略规则在引擎层（C-6）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AckBatch {
    pub acks: Vec<(u8, u32)>,
}

/// DONE 终局声明（C-7，sender→receiver）：本文件当前已知的全部分片已推送完毕。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Done {
    pub file_id: u8,
}

/// VERIFY 终局校验（C-7，receiver→sender）：收齐+DONE 后整文件 BLAKE3 复算结论。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verify {
    pub file_id: u8,
    pub ok: bool,
}

type JsonObject = serde_json::Map<String, serde_json::Value>;

/// 控制帧公共前置（C-2）：payload 必须是 JSON object 且 `v` 恰为整数 1。
/// 用 Value 手工提取而非 derive Deserialize：整数越域要报 `IndexOutOfRange` 而非笼统 serde 错
/// （E3/E5 越界向量），未知字段忽略与键序容忍也由此天然成立（C-2 前向兼容约定）。
fn control_object(payload: &[u8]) -> Result<JsonObject, TransferError> {
    let root: serde_json::Value = serde_json::from_slice(payload).map_err(TransferError::Json)?;
    match root {
        serde_json::Value::Object(map) => {
            check_v1(&map)?;
            Ok(map)
        }
        _ => Err(TransferError::BadManifest(
            "control frame root is not a JSON object",
        )),
    }
}

/// `v` 字段恰为整数 1（C-2）；缺失/负数/浮点（含 1.0）/非 1 一律 BadVersion。
fn check_v1(obj: &JsonObject) -> Result<(), TransferError> {
    let v = obj.get("v").and_then(|x| x.as_u64());
    if v == Some(1) {
        return Ok(());
    }
    // 报告值截断到 u8（域外/缺失报 0）：判定只看变体本身，报告值仅供日志面
    let reported = v.and_then(|n| u8::try_from(n).ok()).unwrap_or(0);
    Err(TransferError::BadVersion(reported))
}

/// 取必需字段；缺失 = MissingField（载荷 = 字段名）。
fn field<'a>(
    obj: &'a JsonObject,
    key: &'static str,
) -> Result<&'a serde_json::Value, TransferError> {
    obj.get(key).ok_or(TransferError::MissingField(key))
}

/// 非负整数字段读取；负数/浮点/非数 = BadManifest（描述串），域裁剪由调用方按字段域负责。
fn as_u64_val(v: &serde_json::Value, what: &'static str) -> Result<u64, TransferError> {
    v.as_u64().ok_or(TransferError::BadManifest(what))
}

/// u8 域必需字段（file_id 类）：越 u8 域 = IndexOutOfRange（C-5/C-6 codec 级）。
fn req_u8(obj: &JsonObject, key: &'static str) -> Result<u8, TransferError> {
    let raw = as_u64_val(
        field(obj, key)?,
        "integer field must be a non-negative integer",
    )?;
    u8::try_from(raw).map_err(|_| TransferError::IndexOutOfRange)
}

/// u32 域必需字段（contiguous 类）：越 u32 域 = IndexOutOfRange。
fn req_u32(obj: &JsonObject, key: &'static str) -> Result<u32, TransferError> {
    let raw = as_u64_val(
        field(obj, key)?,
        "integer field must be a non-negative integer",
    )?;
    u32::try_from(raw).map_err(|_| TransferError::IndexOutOfRange)
}

/// 文件名规则（C-3）：纯文件名——非空；≤ 255 UTF-8 字节（按字节非字符计）；禁 `/` `\` NUL；
/// 禁 Windows 禁用字符 `: < > " | ? *` 与 C0 控制符（0x01-0x1F，协议跨平台落盘保证）；
/// 禁尾随 `.`/空格（Win32 规范化吞除致同名碰撞）；禁 Windows 保留设备名（SEC-01）。
fn validate_name(name: &str) -> Result<(), TransferError> {
    if name.is_empty() {
        return Err(TransferError::BadManifest(
            "hello name must not be empty (C-3)",
        ));
    }
    if name.len() > 255 {
        return Err(TransferError::BadManifest(
            "hello name exceeds 255 UTF-8 bytes",
        ));
    }
    if name.bytes().any(|b| matches!(b, b'/' | b'\\' | 0x00)) {
        return Err(TransferError::BadManifest(
            "hello name contains forbidden char ('/' '\\' NUL)",
        ));
    }
    if name
        .bytes()
        .any(|b| matches!(b, b':' | b'<' | b'>' | b'"' | b'|' | b'?' | b'*') || b < 0x20)
    {
        return Err(TransferError::BadManifest(
            "hello name contains Windows-forbidden or control char (C-3)",
        ));
    }
    if name.ends_with('.') || name.ends_with(' ') {
        return Err(TransferError::BadManifest(
            "hello name ends with dot or space (Win32 normalization hazard, C-3)",
        ));
    }
    if name_is_windows_device(name) {
        return Err(TransferError::BadManifest(
            "hello name is a Windows reserved device name (C-3)",
        ));
    }
    Ok(())
}

/// Windows 保留设备名判定（SEC-01 共享谓词：send manifest 镜像消费同源，防双副本漂移）。
/// 取首个 `.` 前主干 → 去尾随 `.`/空格（`"nul .txt"` 归一为 NUL）→ ASCII 大写 → 比对
/// 保留集 {CON,PRN,AUX,NUL,COM1-9,LPT1-9}（COM10/LPT10 不在集——Microsoft 命名约定
/// 保留集仅单位数序号）。
pub fn name_is_windows_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name);
    // char 数组 Pattern 而非闭包：clippy manual_pattern_char_comparison 在 -D warnings 下为 error（收口三闸必红）
    let stem = stem.trim_end_matches(['.', ' ']);
    matches!(
        stem.to_ascii_uppercase().as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

/// 64 字符小写 hex（C-3 blake3 域）。
fn is_lower_hex64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// 解码 HELLO（C-3 校验集九项全查：v=1 / files 1..=9 / file_id==下标 / chunk_size∈[1MiB,32MiB] /
/// name 无 `/` `\` NUL 且 ≤255B / blake3=64 小写 hex / size≥1 / size≤2^53-1，逐项原因见描述串）。
/// 校验责任单侧在 decode：encode_hello 是纯序列化不做校验（E2 reject 向量即走 decode 拒绝路径）。
pub fn decode_hello(payload: &[u8]) -> Result<Hello, TransferError> {
    let obj = control_object(payload)?;
    let session_id = field(&obj, "session_id")?
        .as_str()
        .ok_or(TransferError::BadManifest(
            "hello session_id must be a string",
        ))?
        .to_owned();
    let chunk_size = as_u64_val(
        field(&obj, "chunk_size")?,
        "hello chunk_size must be a non-negative integer",
    )?;
    if !(1_048_576..=33_554_432).contains(&chunk_size) {
        return Err(TransferError::BadManifest(
            "hello chunk_size outside [1MiB, 32MiB] (C-3/FR-6.1)",
        ));
    }
    let files_arr = field(&obj, "files")?
        .as_array()
        .ok_or(TransferError::BadManifest("hello files must be an array"))?;
    if files_arr.is_empty() || files_arr.len() > 9 {
        return Err(TransferError::BadManifest(
            "hello files length must be 1..=9 (SRS §4.2)",
        ));
    }
    let mut files = Vec::with_capacity(files_arr.len());
    for (i, entry) in files_arr.iter().enumerate() {
        let fobj = entry.as_object().ok_or(TransferError::BadManifest(
            "hello file entry must be an object",
        ))?;
        // file_id 与数组下标在 u64 域比对后再转 u8：越域值先折在等式上（下标 ≤8 恒在 u8 域）
        let file_id = as_u64_val(
            field(fobj, "file_id")?,
            "hello file_id must be a non-negative integer",
        )?;
        if file_id != i as u64 {
            return Err(TransferError::BadManifest(
                "hello file_id must equal array index (C-3)",
            ));
        }
        let name = field(fobj, "name")?
            .as_str()
            .ok_or(TransferError::BadManifest("hello name must be a string"))?;
        validate_name(name)?;
        let size = as_u64_val(
            field(fobj, "size")?,
            "hello size must be a non-negative integer",
        )?;
        if size == 0 {
            return Err(TransferError::BadManifest(
                "hello size must be >= 1 (zero-byte file not carried, C-3)",
            ));
        }
        if size > (1u64 << 53) - 1 {
            return Err(TransferError::BadManifest(
                "hello size exceeds JSON safe integer 2^53-1",
            ));
        }
        let blake3 = field(fobj, "blake3")?
            .as_str()
            .ok_or(TransferError::BadManifest("hello blake3 must be a string"))?;
        if !is_lower_hex64(blake3) {
            return Err(TransferError::BadManifest(
                "hello blake3 must be 64 lowercase hex chars",
            ));
        }
        files.push(HelloFile {
            file_id: file_id as u8, // 等式已判 file_id == i ≤ 8，恒在 u8 域
            name: name.to_owned(),
            size,
            blake3: blake3.to_owned(),
        });
    }
    Ok(Hello {
        session_id,
        chunk_size: chunk_size as u32, // 值域已过 [1MiB,32MiB] 判，恒在 u32 域
        files,
    })
}

/// 编码 HELLO 为紧凑 JSON payload（C-2 serde compact 产出；不校验——校验单侧在 decode）。
pub fn encode_hello(h: &Hello) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "v": 1,
        "session_id": h.session_id,
        "chunk_size": h.chunk_size,
        "files": h.files,
    }))
    .expect("Hello serialize: all fields are JSON-serializable by construction")
}

/// 解码 BITMAP（C-5）：chunk_index 重复 = `DuplicateIndex`，越 u32 域 = `IndexOutOfRange`
/// （域检查先于重复检查——E3 越界向量是 2^32，重复向量是域内值）；越分片总数的会话层判定不在 codec。
pub fn decode_bitmap(payload: &[u8]) -> Result<Bitmap, TransferError> {
    let obj = control_object(payload)?;
    let file_id = req_u8(&obj, "file_id")?;
    let contiguous = req_u32(&obj, "contiguous")?;
    let entries: Vec<(u64, u64)> =
        serde_json::from_value(field(&obj, "chunks")?.clone()).map_err(TransferError::Json)?;
    let mut seen = HashSet::with_capacity(entries.len());
    let mut chunks = Vec::with_capacity(entries.len());
    for (index, crc) in entries {
        let index = u32::try_from(index).map_err(|_| TransferError::IndexOutOfRange)?;
        let crc = u32::try_from(crc).map_err(|_| TransferError::IndexOutOfRange)?;
        if !seen.insert(index) {
            return Err(TransferError::DuplicateIndex);
        }
        chunks.push((index, crc));
    }
    Ok(Bitmap {
        file_id,
        contiguous,
        chunks,
    })
}

/// 编码 BITMAP 为紧凑 JSON payload（对称 decode，不校验）。
pub fn encode_bitmap(b: &Bitmap) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "v": 1,
        "file_id": b.file_id,
        "contiguous": b.contiguous,
        "chunks": b.chunks,
    }))
    .expect("Bitmap serialize: all fields are JSON-serializable by construction")
}

/// 解码 CHUNK（C-4）：payload < 9 字节头 = `BadChunkHeader`；crc32c 仅透传不验。
/// 返回分片切片借用（零拷贝——GB 级流量禁复制，C-2 数据面二进制裁定）；生命周期可省略故省略。
pub fn decode_chunk(payload: &[u8]) -> Result<(ChunkHeader, &[u8]), TransferError> {
    if payload.len() < CHUNK_HEADER_LEN {
        return Err(TransferError::BadChunkHeader);
    }
    let header = ChunkHeader {
        file_id: payload[0],
        chunk_index: u32::from_be_bytes([payload[1], payload[2], payload[3], payload[4]]),
        crc32c: u32::from_be_bytes([payload[5], payload[6], payload[7], payload[8]]),
    };
    Ok((header, &payload[CHUNK_HEADER_LEN..]))
}

/// 编码 CHUNK（C-4）：`[file_id:u8][chunk_index:u32 BE][crc32c:u32 BE][分片字节]`，头后原样拼接。
/// 0 字节分片编解码层允许（E4 note：引擎层不出现）。
pub fn encode_chunk(h: &ChunkHeader, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(CHUNK_HEADER_LEN + payload.len());
    out.push(h.file_id);
    out.extend_from_slice(&h.chunk_index.to_be_bytes());
    out.extend_from_slice(&h.crc32c.to_be_bytes());
    out.extend_from_slice(payload);
    out
}

/// 解码 ACK 批量（C-6）：条目越 u8/u32 域 = `IndexOutOfRange`；空批量合法；
/// 重复/未知条目容忍在引擎层，codec 不拒。
pub fn decode_ack(payload: &[u8]) -> Result<AckBatch, TransferError> {
    let obj = control_object(payload)?;
    let entries: Vec<(u64, u64)> =
        serde_json::from_value(field(&obj, "acks")?.clone()).map_err(TransferError::Json)?;
    let mut acks = Vec::with_capacity(entries.len());
    for (file_id, chunk_index) in entries {
        let file_id = u8::try_from(file_id).map_err(|_| TransferError::IndexOutOfRange)?;
        let chunk_index = u32::try_from(chunk_index).map_err(|_| TransferError::IndexOutOfRange)?;
        acks.push((file_id, chunk_index));
    }
    Ok(AckBatch { acks })
}

/// 编码 ACK 批量为紧凑 JSON payload（对称 decode，不校验）。
pub fn encode_ack(a: &AckBatch) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({ "v": 1, "acks": a.acks }))
        .expect("AckBatch serialize: all fields are JSON-serializable by construction")
}

/// 解码 DONE（C-7）：`{"v":1,"file_id":<u8>}`，未知字段忽略。
pub fn decode_done(payload: &[u8]) -> Result<Done, TransferError> {
    let obj = control_object(payload)?;
    let file_id = req_u8(&obj, "file_id")?;
    Ok(Done { file_id })
}

/// 编码 DONE 为紧凑 JSON payload（对称 decode，不校验）。
pub fn encode_done(d: &Done) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({ "v": 1, "file_id": d.file_id }))
        .expect("Done serialize: all fields are JSON-serializable by construction")
}

/// 解码 VERIFY（C-7）：`ok` 必填——DONE 与 VERIFY 由帧 type 区分，type=0x06 时 ok 缺失即
/// 形态违例 = `MissingField("ok")`（E6 note）。
pub fn decode_verify(payload: &[u8]) -> Result<Verify, TransferError> {
    let obj = control_object(payload)?;
    let file_id = req_u8(&obj, "file_id")?;
    let ok = field(&obj, "ok")?
        .as_bool()
        .ok_or(TransferError::BadManifest("verify ok must be a boolean"))?;
    Ok(Verify { file_id, ok })
}

/// 编码 VERIFY 为紧凑 JSON payload（对称 decode，不校验）。
pub fn encode_verify(v: &Verify) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({ "v": 1, "file_id": v.file_id, "ok": v.ok }))
        .expect("Verify serialize: all fields are JSON-serializable by construction")
}

/// 帧信封编码（C-1）：`[len:u32 BE][type:u8][payload]`，len 计数含 type 字节。
/// 上界先判后分配——超界直接 Err 不产出半成品帧。
pub fn encode_frame(t: FrameType, payload: &[u8]) -> Result<Vec<u8>, TransferError> {
    // usize→u64 加 1 防溢出；>u32::MAX 的 payload 在现实不可达，报告值饱和即可
    let total64 = payload.len() as u64 + 1;
    if total64 > u64::from(MAX_FRAME_LEN) {
        return Err(TransferError::FrameTooLarge {
            len: total64.min(u64::from(u32::MAX)) as u32,
        });
    }
    let total = total64 as u32;
    let mut out = Vec::with_capacity(4 + total as usize);
    out.extend_from_slice(&total.to_be_bytes());
    out.push(t as u8);
    out.extend_from_slice(payload);
    Ok(out)
}

/// 帧信封头解码（C-1）：恰 5 字节 `[len:u32 BE][type:u8]`。判序 = len 下界 → len 上界 → type 查表
/// （len=0 与超上界头即判、body 不读——E4 note；返回 len 供读方分配 body）。
pub fn decode_frame_header(header: &[u8; 5]) -> Result<(u32, FrameType), TransferError> {
    let len = u32::from_be_bytes([header[0], header[1], header[2], header[3]]);
    if len == 0 {
        return Err(TransferError::LenZero);
    }
    if len > MAX_FRAME_LEN {
        return Err(TransferError::FrameTooLarge { len });
    }
    let ftype = FrameType::try_from(header[4])?;
    Ok((len, ftype))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 十六进制串 → 字节（测试专用手写，禁 hex crate——GC12，镜像 lib.rs 既有 decode_hex 模式）。
    fn decode_hex(s: &str) -> Vec<u8> {
        assert_eq!(s.len() % 2, 0, "odd-length hex: {s}");
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("valid hex digit"))
            .collect()
    }

    /// 加载共享向量（镜像 lib.rs 既有 CARGO_MANIFEST_DIR 锚定模式，路径 = `../../wire/vectors/`）。
    fn load_vectors(file: &str) -> Vec<serde_json::Value> {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../wire/vectors/",);
        let raw = std::fs::read_to_string(format!("{path}{file}"))
            .expect("vector file missing: T2 wire/vectors/transfer-*.json 落盘必须先于 T3 测试");
        serde_json::from_str(&raw).expect("vector file is valid JSON array")
    }

    /// 全零 blake3 占位（C-14：accept 向量用格式合法占位值，编解码层不验真值）。
    fn zero_hash() -> String {
        "0".repeat(64)
    }

    fn hello_fixture() -> Hello {
        Hello {
            session_id: "s1".to_owned(),
            chunk_size: 8_388_608,
            files: vec![HelloFile {
                file_id: 0,
                name: "a.bin".to_owned(),
                size: 123,
                blake3: zero_hash(),
            }],
        }
    }

    /// 测试侧解码结果容器（统一值级 round-trip 用）。
    #[derive(Debug, PartialEq, Eq)]
    enum TestFrame {
        Hello(Hello),
        Bitmap(Bitmap),
        Ack(AckBatch),
        Done(Done),
        Verify(Verify),
    }

    /// payload_json 类向量路由器（T3：frame_type 字段 = 解码路由键；1→hello/2→bitmap/4→ack/5→done/6→verify）。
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

    /// transfer-hello.json 十七向量（C-14：accept×6 + reject×11）。
    #[test]
    fn hello_vectors() {
        let vectors = load_vectors("transfer-hello.json");
        assert_eq!(
            vectors.len(),
            17,
            "向量数漂移：C-14 = 17，先改向量再同步两侧实现"
        );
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
                    // reject 变体逐字钉死（C-2/C-3 + E2 note）：防「拒了但拒错原因」的假绿
                    match name {
                        "hello-bad-version-2" => assert!(
                            matches!(err, TransferError::BadVersion(2)),
                            "{name}: {err:?}"
                        ),
                        "hello-ten-files"
                        | "hello-name-with-slash"
                        | "hello-name-drive-colon"
                        | "hello-name-forbidden-star"
                        | "hello-name-control-char"
                        | "hello-name-reserved-con"
                        | "hello-name-reserved-con-ext"
                        | "hello-name-trailing-dot"
                        | "hello-name-trailing-space"
                        | "hello-name-empty" => {
                            assert!(
                                matches!(err, TransferError::BadManifest(_)),
                                "{name}: {err:?}"
                            )
                        }
                        other => panic!("{other}: reject 向量未登记变体断言"),
                    }
                }
                other => panic!("{name}: unknown expect = {other}"),
            }
        }
    }

    /// SEC-01 拒则边界族（向量外的细化面）：合法近界名 accept、归一保留名/空名 reject。
    #[test]
    fn validate_name_sec01_boundaries() {
        let ok = |n: &str| {
            if let Err(e) = validate_name(n) {
                panic!("{n:?} 应合法，got {e:?}");
            }
        };
        // 合法面（误杀即红）
        ok("报告 最终版 (2).txt");
        ok(".env.local");
        ok("COM10.txt");
        ok("LPT10.txt");
        ok("contact.txt");
        ok("console.txt");
        ok("a".repeat(255).as_str());
        // 拒则面
        let rej = |n: &str| {
            assert!(
                matches!(validate_name(n), Err(TransferError::BadManifest(_))),
                "{n:?} 应拒"
            )
        };
        rej("");
        rej("C:evil.dll");
        rej("a<b");
        rej("a|b");
        rej("a\u{1f}b");
        rej("evil.");
        rej("evil ");
        rej(".");
        rej("..");
        rej("CON");
        rej("con.txt");
        rej("nul .txt"); // 主干尾随空格归一后命中 NUL
        rej("LPT9");
    }

    /// transfer-bitmap.json 六向量（C-14：accept×3 + reject×3），accept 附字段抽验。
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
                    // 稀疏位图字段逐条比对（C-5 语义：chunks = [chunk_index, crc32c]，crc 透传含 0 值）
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
                        "bitmap-bad-version-2" => assert!(
                            matches!(err, TransferError::BadVersion(2)),
                            "{name}: {err:?}"
                        ),
                        "bitmap-duplicate-index" => assert!(
                            matches!(err, TransferError::DuplicateIndex),
                            "{name}: {err:?}"
                        ),
                        "bitmap-index-out-of-range" => {
                            assert!(
                                matches!(err, TransferError::IndexOutOfRange),
                                "{name}: {err:?}"
                            )
                        }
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
                    let (len, ft) = decode_frame_header(&header).unwrap_or_else(|e| {
                        panic!("{name}: envelope header expect accept, got {e}")
                    });
                    assert_eq!(ft, FrameType::Chunk, "{name}: hex 类全为 CHUNK");
                    // len 计数含 type 字节（C-1）：len = 全帧字节数 − 4
                    assert_eq!(len as usize, bytes.len() - 4, "{name}: len 语义");
                    let body = &bytes[5..len as usize + 4]; // 5 + (len-1) = 声明 body 末（len 含 type 字节）
                    let (h, data) = decode_chunk(body)
                        .unwrap_or_else(|e| panic!("{name}: expect accept, got {e}"));
                    // 帧级 round-trip（二进制帧确定性）：encode_frame∘encode_chunk 逐字节复原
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
                    // 信封头合法（len=9、type=CHUNK），拒在 body：声明 8B < 9B 头 = BadChunkHeader
                    let (len, ft) = decode_frame_header(&header)
                        .expect("envelope header legal for this vector");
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

    /// transfer-ack.json 五向量（C-14：accept×3 + reject×2），accept 附条目抽验。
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
                    // 条目抽验（C-6：条目 = [file_id, chunk_index]，空批量 = 保活形合法）
                    let expect_acks: Vec<(u8, u32)> = match name {
                        "ack-empty-batch" => vec![],
                        "ack-single" => vec![(0, 12)],
                        "ack-batch-16" => (0..16).map(|i| (0, i)).collect(),
                        other => panic!("{other}: accept 向量未登记条目抽验"),
                    };
                    match &decoded {
                        TestFrame::Ack(a) => assert_eq!(a.acks, expect_acks, "{name}: ack 条目"),
                        other => {
                            panic!("{name}: frame_type 4 must route to AckBatch, got {other:?}")
                        }
                    }
                    assert_eq!(decoded.round_trip(), decoded, "{name}: accept round-trip");
                }
                "reject" => {
                    let err = decode_control_routed(frame_type, payload)
                        .err()
                        .unwrap_or_else(|| panic!("{name}: expect reject"));
                    match name {
                        "ack-bad-version-2" => assert!(
                            matches!(err, TransferError::BadVersion(2)),
                            "{name}: {err:?}"
                        ),
                        "ack-index-out-of-range" => {
                            assert!(
                                matches!(err, TransferError::IndexOutOfRange),
                                "{name}: {err:?}"
                            )
                        }
                        other => panic!("{other}: reject 向量未登记变体断言"),
                    }
                }
                other => panic!("{name}: unknown expect = {other}"),
            }
        }
    }

    /// transfer-verify-done.json 六向量（C-14：accept×4 + reject×2；frame_type 5/6 双路由——E6 两用例）。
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
                    // 路由/字段抽验：DONE 与 VERIFY 同形 payload 按 type 判定不同（E6 note）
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
                        "verify-bad-version-2" => assert!(
                            matches!(err, TransferError::BadVersion(2)),
                            "{name}: {err:?}"
                        ),
                        // ok 必填：type=0x06 下缺 ok = 形态违例（E6 note，MissingField）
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

    /// 帧信封边界（C-1）：MAX 恰等合法 / MAX+1 双侧拒 / len=0 拒。
    #[test]
    fn frame_envelope_bounds() {
        // 恰等 MAX：encode 产出 [MAX BE][type][payload]，len 计数含 type 字节
        let payload = vec![0u8; MAX_FRAME_LEN as usize - 1];
        let frame = encode_frame(FrameType::Chunk, &payload).expect("len == MAX is legal (C-1)");
        assert_eq!(frame.len(), MAX_FRAME_LEN as usize + 4);
        let mut header = [0u8; 5];
        header[..4].copy_from_slice(&MAX_FRAME_LEN.to_be_bytes());
        header[4] = 0x03;
        let (len, ft) = decode_frame_header(&header).expect("len == MAX is legal (C-1)");
        assert_eq!((len, ft), (MAX_FRAME_LEN, FrameType::Chunk));

        // MAX+1：encode 拒（上界先判后分配，不产出半成品）+ decode 拒（头 5 字节即判）
        let over = vec![0u8; MAX_FRAME_LEN as usize];
        assert!(
            matches!(encode_frame(FrameType::Chunk, &over), Err(TransferError::FrameTooLarge { len }) if len == MAX_FRAME_LEN + 1),
            "MAX+1 must be FrameTooLarge"
        );
        let mut header = [0u8; 5];
        header[..4].copy_from_slice(&(MAX_FRAME_LEN + 1).to_be_bytes());
        header[4] = 0x03;
        assert!(
            matches!(decode_frame_header(&header), Err(TransferError::FrameTooLarge { len }) if len == MAX_FRAME_LEN + 1),
            "MAX+1 must be FrameTooLarge"
        );

        // len=0：C-1 下界（len 最小 1 含 type 字节）
        assert!(matches!(
            decode_frame_header(&[0, 0, 0, 0, 0x03]),
            Err(TransferError::LenZero)
        ));
    }

    /// type 注册表（C-2 全表六行）：0x01..0x06 在表，表外值 = UnknownType。
    #[test]
    fn frame_type_registry() {
        let table = [
            (0x01u8, FrameType::Hello),
            (0x02, FrameType::Bitmap),
            (0x03, FrameType::Chunk),
            (0x04, FrameType::Ack),
            (0x05, FrameType::Done),
            (0x06, FrameType::Verify),
        ];
        for (b, ft) in table {
            // TransferError 无 PartialEq（Json 变体），Result 级断言用 matches! 而非 assert_eq
            assert!(
                matches!(FrameType::try_from(b), Ok(got) if got == ft),
                "0x{b:02x} registry miss"
            );
        }
        for b in [0x00u8, 0x07, 0xff] {
            assert!(matches!(FrameType::try_from(b), Err(TransferError::UnknownType(x)) if x == b));
        }
    }

    /// C-3 校验集向量外边界：chunk_size 四界 / name 255|256B / blake3 形态 / size=0 / file_id≠下标。
    /// encode 无校验（纯序列化），越界值经 encode→decode 走拒绝路径——与 E2 reject 向量同路。
    #[test]
    fn hello_validation_bounds() {
        // chunk_size：恰 1MiB 过 / 1MiB−1 拒 / 恰 32MiB 过 / 32MiB+1 拒（FR-6.1 闭区间）
        for (chunk_size, ok) in [
            (1_048_576u32, true),
            (1_048_575, false),
            (33_554_432, true),
            (33_554_433, false),
        ] {
            let mut h = hello_fixture();
            h.chunk_size = chunk_size;
            assert_eq!(
                decode_hello(&encode_hello(&h)).is_ok(),
                ok,
                "chunk_size={chunk_size}"
            );
        }
        // name：恰 255B 过 / 256B 拒（长度按 UTF-8 字节计，C-3）
        let mut h = hello_fixture();
        h.files[0].name = "a".repeat(255);
        assert!(
            decode_hello(&encode_hello(&h)).is_ok(),
            "name=255B must pass"
        );
        h.files[0].name = "a".repeat(256);
        assert!(
            matches!(
                decode_hello(&encode_hello(&h)),
                Err(TransferError::BadManifest(_))
            ),
            "name=256B must reject"
        );
        // blake3 非小写 hex 三形态拒：大写 / 63 字符 / 非 hex 字符
        for bad in ["A".repeat(64), "0".repeat(63), "g".repeat(64)] {
            let mut h = hello_fixture();
            h.files[0].blake3 = bad.clone();
            assert!(
                matches!(
                    decode_hello(&encode_hello(&h)),
                    Err(TransferError::BadManifest(_))
                ),
                "blake3={bad:?} must reject"
            );
        }
        // size=0 拒（零字节文件不承运，C-3）
        let mut h = hello_fixture();
        h.files[0].size = 0;
        assert!(matches!(
            decode_hello(&encode_hello(&h)),
            Err(TransferError::BadManifest(_))
        ));
        // file_id ≠ 数组下标拒（C-3）
        let mut h = hello_fixture();
        h.files[0].file_id = 1;
        assert!(matches!(
            decode_hello(&encode_hello(&h)),
            Err(TransferError::BadManifest(_))
        ));
    }

    /// 控制帧公共约定（C-2）：未知字段忽略 / 键序容忍 / v 恰整数 1（缺失/浮点均 BadVersion）。
    #[test]
    fn control_frame_common_conventions() {
        // 未知字段忽略 + 键序乱序容忍（读方必须容忍任意合法 JSON 空白与键序）
        let tolerant = format!(
            r#"{{"files":[{{"size":1,"name":"a","blake3":"{}","file_id":0}}],"chunk_size":1048576,"extra":true,"session_id":"s","v":1}}"#,
            zero_hash()
        );
        assert!(
            decode_hello(tolerant.as_bytes()).is_ok(),
            "unknown fields + key order must be tolerated (C-2)"
        );
        let verify_extra = br#"{"v":1,"file_id":0,"ok":true,"future":[]}"#;
        assert_eq!(
            decode_verify(verify_extra).unwrap(),
            Verify {
                file_id: 0,
                ok: true
            }
        );

        // v 缺失 → BadVersion（C-2：v 必须恰为整数 1）
        let no_v = br#"{"file_id":0}"#;
        assert!(matches!(
            decode_done(no_v),
            Err(TransferError::BadVersion(_))
        ));
        // v 浮点 1.0 → 非「恰整数」→ BadVersion
        let float_v = br#"{"v":1.0,"file_id":0}"#;
        assert!(matches!(
            decode_done(float_v),
            Err(TransferError::BadVersion(_))
        ));
    }
}
