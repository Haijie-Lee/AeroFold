//! PartFile .part 定位写入器（plan §4 C-4）。
//!
//! 文件面 = `<root>/<session_san>/f{file_id}.part`：handle 常驻本体的 seek 定位写 +
//! 逐片 sync_data + 转正 rename。落盘序契约（C-4 钉死）：`.part write+sync_data →
//! SQLite insert+commit → ACK`——本模块承载前半（write_chunk 的 sync_data 即 ACK
//! 前置条件的 .part 半边，SQLite 半边在 store.record_chunk）；崩溃窗口任一点断电，失步方向
//! 单向安全（.part 有数据而位图无 → 重启后不在位图 → send 重传覆写同偏移幂等，
//! FR-6.8 对偶），doc 钉此不变量。会话目录净化复用 [`crate::store::sanitize_session`]
//! （C-9 同源规则，禁两处各写一份防漂移）。

use std::fs::{self, File, OpenOptions};
use std::io::{self, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use crate::error::RecvError;
use crate::store::sanitize_session;

/// 单个接收中文件的 .part 写入器（held handle：每分片一次 seek+write，禁反复开关 fd）。
pub struct PartFile {
    file: File,
    part_path: PathBuf,
}

impl PartFile {
    /// .part 路径构造唯一落位点：`<root>/<session_san>/f{file_id}.part`（T4 小扩）。
    /// 引擎的复算读锚与恢复存在性判定经此构造，禁引擎侧复制命名格式（防漂移——
    /// 同 [`crate::store::sanitize_session`] 复用纪律）；净化失败（空串）= StateCorrupt。
    pub fn path_of(root: &Path, session_id: &str, file_id: u8) -> Result<PathBuf, RecvError> {
        let san = sanitize_session(session_id)?;
        Ok(root.join(san).join(format!("f{file_id}.part")))
    }

    /// 打开（或恢复重开）.part：`<root>/<san>/f{file_id}.part`（plan T2 逐字签名）。
    /// **create+write、不 truncate**——恢复态重开时 .part 已有已收分片（位图外洞区），
    /// 截断即毁恢复面（FR-5.9/6.10）；洞区语义由 seek 定位写天然保证（未写偏移保持 0，
    /// 重传覆写同偏移幂等）。净化失败（空串）= StateCorrupt；目录/文件创建失败 = Io。
    // clippy::suspicious_open_options 恰以「create+write 未配 truncate」为疑点——本处
    // 非 truncate 是恢复语义的本体而非疏漏，allow 带此钉定（见上注释）。
    #[allow(clippy::suspicious_open_options)]
    pub fn open(root: &Path, session_id: &str, file_id: u8) -> Result<Self, RecvError> {
        let part_path = Self::path_of(root, session_id, file_id)?;
        // mkdir 先于 open：OpenOptions 不会自建缺失父目录（与 store::open 同形态）
        fs::create_dir_all(
            part_path
                .parent()
                .expect(".part path always has a parent directory"),
        )?;
        let file = OpenOptions::new()
            .create(true)
            .write(true)
            .open(&part_path)?;
        Ok(PartFile { file, part_path })
    }

    /// 定位写一个分片（C-4 落盘序前半）：seek idx×chunk_size → write_all → sync_data。
    /// 返回 = .part 半边已 fsync 落盘；ACK 还须等 SQLite commit（引擎层 C-5 序），
    /// doc 钉：**ACK 前置条件 = .part sync_data + SQLite commit 双落**（synchronous=FULL
    /// 只钉 SQLite 半边，sync_data 钉 .part 半边——File::flush 对文件是文档化 no-op，
    /// 真冲刷只能 sync_data；每分片一次 fsync 相对每片的 SQLite commit 代价可忽略）。
    /// chunk_size 由调用点传入而非 open
    /// 持有：偏移语义锚在引擎单源（HELLO.chunk_size），PartFile 不必知会话参数。
    /// 乱序 idx 合法（BITMAP 差集补传天然乱序）；同偏移重写 = 覆写幂等（C-4）。
    pub fn write_chunk(&mut self, idx: u32, chunk_size: u64, bytes: &[u8]) -> io::Result<()> {
        let offset = u64::from(idx) * chunk_size;
        self.file.seek(SeekFrom::Start(offset))?;
        self.file.write_all(bytes)?;
        // File::flush 对文件是文档化 no-op——ACK 前置的 .part 半边必须真 fsync；
        // sync_data 不追元数据，每分片一次的代价相对 SQLite commit 可忽略
        self.file.sync_data()
    }

    /// 转正（C-4：全文件 VERIFY ok 后）——同目录 rename .part → final_name。
    /// 覆盖裁定（U-R-01）：目标存在且源在 = 直接 rename 覆盖（Windows = MoveFileEx
    /// MOVEFILE_REPLACE_EXISTING，POSIX = rename(2)，两侧均原子替换既有文件）；
    /// 「先删再 rename」反而引入删后崩的最终文件丢失窗口，不取。转正序 = 先本
    /// rename 后 store.set_verified（C-5 主导，T4 对账）：rename 后 verified 前
    /// 崩溃 → 恢复路径按 verified=0 且 .part 已失（rename 消费了它）以最终名在
    /// 事实续判，单向安全。final_name 来自 HELLO files[].name：wire decode 为协议层
    /// 第一闸（C-3 拒则集），本函数首行纯名闸为纵深第二闸（SEC-01）——旧注释「同
    /// 目录拼接即安全」的断言在 Windows 盘符前缀名下不成立（join 整替基路径），
    /// 故立硬闸不依赖上游。
    pub fn finalize(self, final_name: &str) -> io::Result<()> {
        // SEC-01 纯名闸（纵深第二闸，先于一切副作用）：final_name 必须恰为单个
        // Component::Normal——`..`/根/Windows 盘符前缀（join 整替基路径形态）一律
        // InvalidInput。wire decode 是协议层第一闸，本闸不依赖上游兜底。
        let pure = matches!(
            std::path::Path::new(final_name)
                .components()
                .collect::<Vec<_>>()
                .as_slice(),
            [std::path::Component::Normal(_)]
        );
        if !pure {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "final_name must be a single pure file name",
            ));
        }
        let Self { file, part_path } = self;
        // rename 前钉数据块（断电序：rename 元数据若先落而数据页未落，最终文件被
        // verified 判真却是撕裂内容）；write_chunk 已逐片 sync_data，此保 finalize
        // 单独调用亦完整
        file.sync_data()?;
        drop(file); // 先关 handle 再 rename：Windows 持打开句柄 rename 依赖 share-delete 放行，关后跨平台最稳
        let target = part_path
            .parent()
            .expect(".part path always has a parent directory")
            .join(final_name);
        fs::rename(&part_path, &target)
    }

    /// .part 路径访问器（T4 BLAKE3 流式复算的读锚 + 测试断言面）。
    pub fn path(&self) -> &Path {
        &self.part_path
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("afrecv-t2-part-{}-{}", std::process::id(), tag));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn read_all(p: &Path) -> Vec<u8> {
        fs::read(p).unwrap()
    }

    /// seek 定位写两段、乱序（idx 5 先写、idx 0 后写）：数据区读回正确、洞区
    /// （idx 1..5）全 0、文件长 = 最高写入偏移末（C-4 稀疏形态；乱序合法面）。
    #[test]
    fn seek_write_out_of_order_holes_are_zero() {
        let root = temp_dir("seek");
        let chunk: Vec<u8> = (0..16u8).collect();
        let mut pf = PartFile::open(&root, "sess-seek", 0).unwrap();
        pf.write_chunk(5, 16, &chunk).unwrap();
        pf.write_chunk(0, 16, &chunk).unwrap();
        let bytes = read_all(pf.path());
        assert_eq!(bytes.len(), 6 * 16, "文件长由最高偏移决定（idx5 末字节）");
        assert_eq!(&bytes[0..16], &chunk[..], "idx0 数据区");
        assert!(bytes[16..80].iter().all(|&b| b == 0), "洞区 idx1..5 全 0");
        assert_eq!(&bytes[80..96], &chunk[..], "idx5 数据区");
        drop(pf);
        let _ = fs::remove_dir_all(&root);
    }

    /// finalize：.part 消失、最终名在同目录出现、内容逐字节原样（C-4 原子转正面）。
    #[test]
    fn finalize_renames_part_to_final_name() {
        let root = temp_dir("finalize");
        let mut pf = PartFile::open(&root, "sess-fin", 2).unwrap();
        pf.write_chunk(0, 8, b"01234567").unwrap();
        let part = pf.path().to_path_buf();
        pf.finalize("result.bin").unwrap();
        assert!(!part.exists(), ".part 必须被 rename 消费");
        assert_eq!(
            read_all(&root.join("sess-fin").join("result.bin")),
            b"01234567",
            "转正内容原样"
        );
        let _ = fs::remove_dir_all(&root);
    }

    /// 重复 finalize 幂等（文件面）：同 .part 位二次 open→write→finalize 同最终名 =
    /// 覆盖 rename 成功、目标为最新内容（U-R-01 覆盖裁定：目标存在且源在 = std
    /// rename REPLACE 语义；恢复幂等全语义 verified 联动在 T4 引擎层测）。
    #[test]
    fn re_finalize_over_existing_target_is_idempotent() {
        let root = temp_dir("re-finalize");
        let mut pf = PartFile::open(&root, "sess-refin", 0).unwrap();
        pf.write_chunk(0, 4, b"aaaa").unwrap();
        pf.finalize("out.bin").unwrap();
        // 模拟恢复重开：同 session/file_id 的 .part 再度出现并二次转正
        let mut pf2 = PartFile::open(&root, "sess-refin", 0).unwrap();
        pf2.write_chunk(0, 4, b"bbbb").unwrap();
        pf2.finalize("out.bin").unwrap(); // 目标已存在——覆盖 rename 必须成功
        assert_eq!(
            read_all(&root.join("sess-refin").join("out.bin")),
            b"bbbb",
            "覆盖后目标 = 最新内容"
        );
        let _ = fs::remove_dir_all(&root);
    }

    /// 崩溃窗口文件面（C-4 三断点之首断点：.part 已写、commit/ACK 未及即断电）：
    /// drop 不 finalize → .part 原样在盘且已写分片可读回 → 重开同偏移覆写幂等
    /// （FR-6.8 对偶的文件半边；位图半边与引擎恢复判定在 T4）。
    #[test]
    fn crash_window_part_persists_and_reopen_overwrite_is_idempotent() {
        let root = temp_dir("crash");
        let part = {
            let mut pf = PartFile::open(&root, "sess-crash", 1).unwrap();
            pf.write_chunk(1, 8, b"existing").unwrap();
            pf.path().to_path_buf()
        }; // 此处 drop = 崩溃窗口：无 finalize
        assert!(part.exists(), "崩溃窗口后 .part 必须原样保留（FR-5.9）");
        assert_eq!(read_all(&part)[8..16], *b"existing", "已写分片读回");
        // 恢复：重开覆写同偏移（重传路径），内容幂等替换
        let mut pf = PartFile::open(&root, "sess-crash", 1).unwrap();
        pf.write_chunk(1, 8, b"retrans ").unwrap();
        assert_eq!(read_all(&part)[8..16], *b"retrans ");
        let _ = fs::remove_dir_all(&root);
    }

    /// open 复用 store 同源 sanitize（C-9/F9）：穿越串落 root/evilx 下、root 外零
    /// 泄漏；文件名形态 `f{file_id}.part`（path() 访问器钉形）。
    #[test]
    fn open_sanitizes_session_and_names_part_file() {
        let root = temp_dir("san");
        let pf = PartFile::open(&root, "../../evil/..\\x", 3).unwrap();
        let want = root.join("evilx").join("f3.part");
        assert_eq!(pf.path(), want.as_path(), ".part = <root>/<san>/f<id>.part");
        assert!(want.exists(), "open 即建文件（create）");
        assert!(
            !root
                .parent()
                .unwrap()
                .join("evilx")
                .join("f3.part")
                .exists(),
            "no escape above root"
        );
        drop(pf);
        let _ = fs::remove_dir_all(&root);
    }

    /// path_of 与 open 落点恒等 + 净化同源（T4 引擎复算读锚/恢复存在性判定共用此构造，
    /// F9 面不因新入口回漏）。
    #[test]
    fn path_of_matches_open_target_and_sanitizes() {
        let root = temp_dir("path-of");
        let pf = PartFile::open(&root, "../../evil/..\\x", 7).unwrap();
        assert_eq!(
            pf.path(),
            PartFile::path_of(&root, "../../evil/..\\x", 7)
                .unwrap()
                .as_path(),
            "path_of 与 open 落点恒等"
        );
        assert!(
            matches!(
                PartFile::path_of(&root, "../..", 0),
                Err(RecvError::StateCorrupt(_))
            ),
            "净化失败同源 StateCorrupt"
        );
        drop(pf);
        let _ = fs::remove_dir_all(&root);
    }

    /// SEC-01 纯名闸（纵深第二闸）：非纯名（父目录段/根/前缀）= InvalidInput 且 .part 不被
    /// 消费（闸在函数首行，先于 sync_data/drop(file)）。`..` 在现码下 rename 到目录报错
    /// 但 ErrorKind 非 InvalidInput——RED 锚跨平台确定。
    #[test]
    fn finalize_rejects_non_pure_name_and_keeps_part() {
        let root = temp_dir("fin-gate");
        let mut pf = PartFile::open(&root, "sess-gate", 0).unwrap();
        pf.write_chunk(0, 4, b"data").unwrap();
        let part = pf.path().to_path_buf();
        let err = pf.finalize("..").unwrap_err();
        assert_eq!(
            err.kind(),
            io::ErrorKind::InvalidInput,
            "非纯名必须 InvalidInput"
        );
        assert!(part.exists(), ".part 不得被消费");
        let _ = fs::remove_dir_all(&root);
    }

    /// 盘符前缀名 = 非纯名（Windows join 整替穿越形态；GREEN 期断言——禁作物理 RED：
    /// 现码在 Windows 会真把 .part rename 出会话目录制造游离文件）。
    #[cfg(windows)]
    #[test]
    fn finalize_rejects_drive_prefixed_name() {
        let root = temp_dir("fin-gate-drive");
        let mut pf = PartFile::open(&root, "sess-gated", 0).unwrap();
        pf.write_chunk(0, 4, b"data").unwrap();
        let part = pf.path().to_path_buf();
        let err = pf.finalize("C:evil.txt").unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        assert!(part.exists());
        let _ = fs::remove_dir_all(&root);
    }
}
