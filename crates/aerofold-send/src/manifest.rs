//! 发送清单构建（契约 C-3 校验集的发送侧形态）。
//!
//! 与 wire 层 decode_hello 的关系：wire 层校验的是线上 HELLO 的接收视角；本模块在
//! 本地把源文件快照成同构清单（file_id/name/size/blake3），使两端校验集逐字同源。

use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::time::UNIX_EPOCH;

use crate::error::SendError;

use aerofold_wire::transfer::name_is_windows_device;

/// blake3 流式哈希缓冲（plan T4 逐字 64KiB：GB 级文件禁整读进内存）。
const HASH_BUF_BYTES: usize = 64 * 1024;

/// 清单文件数上界（C-3/SRS §4.2 闭区间 1..=9）。
const MAX_FILES: usize = 9;

/// 发送侧单文件条目（plan T4 逐字字段集）。
/// `source` 仅本地使用（不入线上 HELLO）；`source_mtime_ms` 为建清单时的源快照（C-9 源变判定键之一）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    pub file_id: u8,
    pub name: String,
    pub size: u64,
    pub blake3: [u8; 32],
    pub source: PathBuf,
    pub source_mtime_ms: u64,
}

/// 由本地路径构建发送清单（plan T4 逐字签名）。
///
/// 校验/快照集：文件数 1..=9（C-3）；chunk_size ∈ [1MiB, 32MiB]（C-3 闭区间——`chunk_size`
/// 由签名钉定，在此消费使参数非哑参且 fail-fast 于构建期）；name 取 `file_name`（拒 None/
/// 非 UTF-8/超 255 UTF-8 字节；PathBuf::file_name 天然无本平台分隔符，仍按 C-3 显式拒
/// `/` `\` NUL 兜跨平台）；size ≥ 1（零字节文件不承载，与 wire decode_hello 同判）；
/// size/mtime 为构建时快照（mtime_ms = SystemTime 到 UNIX_EPOCH 的毫秒数）。
pub fn build_manifest(paths: &[PathBuf], chunk_size: u32) -> Result<Vec<FileEntry>, SendError> {
    if paths.is_empty() {
        return Err(SendError::Protocol(
            "BadManifest: file count must be 1..=9 (C-3/SRS §4.2), got 0",
        ));
    }
    if paths.len() > MAX_FILES {
        return Err(SendError::Protocol(
            "BadManifest: file count must be 1..=9 (C-3/SRS §4.2), got over 9",
        ));
    }
    // C-3：chunk_size 闭区间 [1_048_576, 33_554_432]
    if !(1_048_576..=33_554_432).contains(&chunk_size) {
        return Err(SendError::Protocol(
            "BadManifest: chunk_size outside [1MiB, 32MiB] (C-3)",
        ));
    }

    let mut entries = Vec::with_capacity(paths.len());
    for (i, path) in paths.iter().enumerate() {
        // file_id = 数组下标（C-3；count ≤ 9 故 u8 域必不越界）
        let file_id = i as u8;

        // name 检查零 fs 依赖：None/非 UTF-8 在任何路径形态下先拒，再谈读文件
        let raw_name = match path.file_name() {
            Some(n) => n,
            None => {
                return Err(SendError::Protocol(
                    "BadManifest: path has no file name (root/`..` tail)",
                ))
            }
        };
        let name = match raw_name.to_str() {
            Some(s) => s,
            None => return Err(SendError::Protocol("BadManifest: file name is not UTF-8")),
        };
        // C-3 镜像判定（wire validate_name 同判同源）：≤ 255 UTF-8 字节，按字节非字符计
        if name.len() > 255 {
            return Err(SendError::Protocol(
                "BadManifest: file name exceeds 255 UTF-8 bytes",
            ));
        }
        // C-3 显式分隔符/NUL 兜底（Windows 上 `\` 已被 file_name 剥掉；Unix 上不会，需显式拒）
        if name.contains('/') || name.contains('\\') || name.contains('\0') {
            return Err(SendError::Protocol(
                "BadManifest: file name contains path separator or NUL",
            ));
        }
        // C-3 镜像判定（wire validate_name 同判同源，SEC-01 扩展集）：Windows 禁用字符
        // 与 C0 控制符——POSIX 发送端文件系统可造出此类名字，Windows 接收端落盘必炸，
        // 建清单期 fail-fast 优于对端会话期拒收
        if name
            .bytes()
            .any(|b| matches!(b, b':' | b'<' | b'>' | b'"' | b'|' | b'?' | b'*') || b < 0x20)
        {
            return Err(SendError::Protocol(
                "BadManifest: file name contains Windows-forbidden or control char (C-3)",
            ));
        }
        if name.ends_with('.') || name.ends_with(' ') {
            return Err(SendError::Protocol(
                "BadManifest: file name ends with dot or space (C-3)",
            ));
        }
        // 保留设备名共享谓词（wire 导出同源，防双副本漂移）
        if name_is_windows_device(name) {
            return Err(SendError::Protocol(
                "BadManifest: file name is a Windows reserved device name (C-3)",
            ));
        }

        // size/mtime 快照：建清单时刻的源状态（C-9 重传源变判定的基准键）
        let meta = fs::metadata(path)?;
        let size = meta.len();
        // C-3 镜像判定（wire decode_hello 同判）：零字节文件不承载，建清单期 fail-fast
        //（会话层 chunk_count/chunk_len 均以 size ≥ 1 为前提，见 session.rs）
        if size == 0 {
            return Err(SendError::Protocol(
                "BadManifest: file size must be >= 1 (zero-byte file not carried, C-3)",
            ));
        }
        let mtime = meta.modified()?;
        // 毫秒快照；mtime 早于纪元属时钟异常环境，显式拒而非回绕成巨值
        let source_mtime_ms = mtime
            .duration_since(UNIX_EPOCH)
            .map_err(|_| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "source mtime before UNIX epoch",
                )
            })?
            .as_millis() as u64;

        // 流式 blake3（FR-6.7）：64KiB 环形读取，峰值内存 = 缓冲大小与文件大小无关
        let mut file = fs::File::open(path)?;
        let mut hasher = blake3::Hasher::new();
        let mut buf = vec![0u8; HASH_BUF_BYTES];
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
        let mut blake3 = [0u8; 32];
        blake3.copy_from_slice(hasher.finalize().as_bytes());

        entries.push(FileEntry {
            file_id,
            name: name.to_string(),
            size,
            blake3,
            source: path.clone(),
            source_mtime_ms,
        });
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::time::SystemTime;

    /// 隔离临时目录（进程 id + 用例 tag 防并行互踩）；首调先清残留。
    fn temp_dir(tag: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("afsend-t4-manifest-{}-{}", std::process::id(), tag));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn write_file(dir: &Path, name: &str, content: &[u8]) -> PathBuf {
        let p = dir.join(name);
        fs::write(&p, content).unwrap();
        p
    }

    /// 哈希正确性：流式 64KiB 结果对照库内已知向量（"abc"/跨缓冲 150KB 模式流）——
    /// blake3 one-shot 与 streaming 必须同值；GC12 禁外部进程/禁 hex crate，全程数组比对。
    /// 零字节文件在此改向为断言拒绝（终审 Fix-2：C-3 镜像判定 size≥1，见下方用例）。
    #[test]
    fn build_manifest_hashes_match_known_vectors() {
        let dir = temp_dir("hash-vectors");
        let abc = write_file(&dir, "abc.bin", b"abc");
        // 150_000 > 64KiB：逼出读循环 ≥ 3 圈（64Ki + 64Ki + 21_808B 尾包）
        let big: Vec<u8> = (0..150_000u32).map(|i| (i % 251) as u8).collect();
        let big_path = write_file(&dir, "big.bin", &big);

        let manifest = build_manifest(&[abc.clone(), big_path.clone()], 1_048_576)
            .expect("2 files within bounds");
        let cases: Vec<(&PathBuf, &[u8])> = vec![(&abc, b"abc"), (&big_path, &big)];
        for (entry, (_, content)) in manifest.iter().zip(cases) {
            assert_eq!(entry.blake3, *blake3::hash(content).as_bytes());
        }
        let _ = fs::remove_dir_all(&dir);
    }

    /// 零字节文件拒（终审 Fix-2：C-3 镜像判定，与 wire decode_hello「zero-byte file not
    /// carried」同判同源）——既有空文件建清单用例改向：断言 BadManifest 拒绝。
    #[test]
    fn build_manifest_rejects_zero_byte_file() {
        let dir = temp_dir("zero-byte");
        let empty = write_file(&dir, "empty.bin", b"");
        assert!(matches!(
            build_manifest(&[empty], 1_048_576),
            Err(SendError::Protocol(
                "BadManifest: file size must be >= 1 (zero-byte file not carried, C-3)"
            ))
        ));
        let _ = fs::remove_dir_all(&dir);
    }

    /// name 长度 C-3 镜像判定（与 wire validate_name 同判同源：≤ 255 UTF-8 字节，按字节
    /// 非字符计）。恰 255B 过名字门——后续 fs NotFound 证明越过（Err(Io) 而非 Protocol，
    /// 手法同 count 用例：名字检查零 fs 依赖、路径无需真实存在；255B 真名建文件在 Windows
    /// 长路径限制下不可移植）；256B 与「128 字符 × 2 字节 = 256B」字节计反例均拒。
    #[test]
    fn build_manifest_name_length_boundary_255_bytes() {
        assert!(matches!(
            build_manifest(&[PathBuf::from("a".repeat(255))], 8_388_608),
            Err(SendError::Io(_))
        ));
        assert!(matches!(
            build_manifest(&[PathBuf::from("a".repeat(256))], 8_388_608),
            Err(SendError::Protocol(
                "BadManifest: file name exceeds 255 UTF-8 bytes"
            ))
        ));
        assert!(matches!(
            build_manifest(&[PathBuf::from("é".repeat(128))], 8_388_608),
            Err(SendError::Protocol(
                "BadManifest: file name exceeds 255 UTF-8 bytes"
            ))
        ));
    }

    /// 快照字段：file_id = 下标、name = file_name、size = 字节数、mtime_ms = 元数据毫秒。
    /// chunk_size 取 C-3 上界 32MiB 兼作边界 accept 用例。
    #[test]
    fn build_manifest_snapshots_index_name_size_mtime() {
        let dir = temp_dir("snapshot");
        let a = write_file(&dir, "a.bin", b"hello");
        let b = write_file(&dir, "b.bin", &[0u8; 200_000]);

        let manifest = build_manifest(&[a.clone(), b.clone()], 33_554_432).unwrap();
        assert_eq!(manifest.len(), 2);
        assert_eq!(manifest[0].file_id, 0);
        assert_eq!(manifest[1].file_id, 1);
        assert_eq!(manifest[0].name, "a.bin");
        assert_eq!(manifest[1].name, "b.bin");
        assert_eq!(manifest[0].size, 5);
        assert_eq!(manifest[1].size, 200_000);
        assert_eq!(manifest[0].source, a);
        // 快照 = 同一元数据源：再读一次 mtime 应与条目毫秒值一致（文件未被改动）
        let expect_ms = a
            .metadata()
            .unwrap()
            .modified()
            .unwrap()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64;
        assert_eq!(manifest[0].source_mtime_ms, expect_ms);
        assert!(
            manifest[0].source_mtime_ms
                <= SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_millis() as u64
        );
        let _ = fs::remove_dir_all(&dir);
    }

    /// 文件数越界拒（表驱动：0 与 10 双向；C-3 闭区间 1..=9）。计数检查先于任何 fs 访问，
    /// 故路径无需真实存在。
    #[test]
    fn build_manifest_rejects_count_out_of_bounds() {
        let one = PathBuf::from("x.bin");
        assert!(matches!(
            build_manifest(&[], 8_388_608),
            Err(SendError::Protocol(_))
        ));
        let ten: Vec<PathBuf> = (0..10)
            .map(|i| PathBuf::from(format!("f{i}.bin")))
            .collect();
        assert!(matches!(
            build_manifest(&ten, 8_388_608),
            Err(SendError::Protocol(_))
        ));
        // 下界内 1 件、上界内 9 件通过计数检查（后续 fs 错误才可能出现——此处只验计数面：
        // 用不存在路径得到的 Io(NotFound) 恰好证明越过了计数/名字检查）
        assert!(matches!(
            build_manifest(&[one], 8_388_608),
            Err(SendError::Io(_))
        ));
        let nine: Vec<PathBuf> = (0..9).map(|i| PathBuf::from(format!("f{i}.bin"))).collect();
        assert!(matches!(
            build_manifest(&nine, 8_388_608),
            Err(SendError::Io(_))
        ));
    }

    /// name 拒绝面：根路径 file_name = None；C-3 chunk_size 越界双端拒。
    #[test]
    fn build_manifest_rejects_name_none_and_bad_chunk_size() {
        let root = PathBuf::from("/");
        assert!(matches!(
            build_manifest(&[root], 8_388_608),
            Err(SendError::Protocol(_))
        ));
        let p = PathBuf::from("a.bin");
        assert!(matches!(
            build_manifest(&[p], 1_048_575),
            Err(SendError::Protocol(_))
        ));
        let p2 = PathBuf::from("a.bin");
        assert!(matches!(
            build_manifest(&[p2], 33_554_433),
            Err(SendError::Protocol(_))
        ));
    }

    /// 非 UTF-8 文件名拒（Windows 专属构造：孤立代理项 U+D800 的宽字符路径；
    /// 名字检查先于 fs，故文件无需存在）。
    #[cfg(windows)]
    #[test]
    fn build_manifest_rejects_non_utf8_name() {
        use std::os::windows::ffi::OsStringExt;
        let os = std::ffi::OsString::from_wide(&[0xD800, 0x0061, 0x002E, 0x0062, 0x0069, 0x006E]);
        let p = PathBuf::from(os);
        assert!(matches!(
            build_manifest(&[p], 8_388_608),
            Err(SendError::Protocol(_))
        ));
    }

    /// SEC-01 镜像同步（wire validate_name 同判同源扩展集）：禁用字符/控制符/尾随点空格/
    /// 保留设备名建清单期 fail-fast；COM10/CJK/前导点边界不误伤（越过名字门 = Io NotFound）。
    #[test]
    fn build_manifest_name_windows_safety_mirror() {
        let rej = |n: &str, msg: &'static str| {
            assert!(
                matches!(build_manifest(&[PathBuf::from(n)], 8_388_608), Err(SendError::Protocol(m)) if m == msg),
                "{n:?} 应拒为 {msg}"
            )
        };
        // 冒号用例必须用 "ab:cd.txt" 而非 "C:evil.dll"：Windows 上 file_name() 会剥掉单字母
        // 盘符前缀（"C:evil.dll" → "evil.dll"），冒号根本到不了名字门 → 实现后仍 Io = 永久假 RED；
        // 双字母主干不成盘符前缀，两平台 file_name 均保留完整串。盘符前缀拒则由 wire 层
        // 字符串级用例钉死（T1 向量 hello-name-drive-colon + 单测 rej("C:evil.dll")，不径 Path 解析）。
        rej(
            "ab:cd.txt",
            "BadManifest: file name contains Windows-forbidden or control char (C-3)",
        );
        rej(
            "a*b.txt",
            "BadManifest: file name contains Windows-forbidden or control char (C-3)",
        );
        rej(
            "a\u{1}b",
            "BadManifest: file name contains Windows-forbidden or control char (C-3)",
        );
        rej(
            "evil.",
            "BadManifest: file name ends with dot or space (C-3)",
        );
        rej(
            "evil ",
            "BadManifest: file name ends with dot or space (C-3)",
        );
        rej(
            "CON",
            "BadManifest: file name is a Windows reserved device name (C-3)",
        );
        rej(
            "con.txt",
            "BadManifest: file name is a Windows reserved device name (C-3)",
        );
        for good in ["COM10.txt", "报告.txt", ".env.local", "contact.txt"] {
            assert!(
                matches!(
                    build_manifest(&[PathBuf::from(good)], 8_388_608),
                    Err(SendError::Io(_))
                ),
                "{good:?} 应越过名字门（Err=Io NotFound）"
            );
        }
    }
}
