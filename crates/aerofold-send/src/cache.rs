//! MirrorCache 镜像缓存（契约 C-9/FR-6.17）。
//!
//! 目录布局：`<cache_root>/<session_id_san>/f<file_id>/<chunk_index 八位十进制零填充>.bin`
//! 与 `<cache_root>/<session_id_san>/state.json`。镜像写失败 = CacheIo（C-12：不自动降级为
//! 无缓存续传）；空间守门 = fs2 `available_space`（R-6 跨平台实证面）。缓存错误全部走
//! `CacheIo`（显式 map_err——`?` 的 From 会误落 `Io` 变体，C-11 语义面分离）。

use std::fs;
use std::path::{Path, PathBuf};

use crate::error::SendError;

/// 发送端镜像缓存（C-9；会话目录 = root 下 san 化后的 session_id 一级目录）。
#[derive(Debug, Clone)]
pub struct MirrorCache {
    root: PathBuf,
    session_id_san: String,
}

impl MirrorCache {
    /// 构建并 mkdir -p 会话目录（plan T5 逐字签名）。
    ///
    /// san 化 = session_id 剔除 `[A-Za-z0-9_-]` 外字符（C-9 防路径穿越——服务端 id 是不透明串，
    /// `..`/`/`/`:` 等一概不得进入文件系统路径）；san 化后为空则拒（空目录名会把 state.json
    /// 落到 cache_root 根，破坏 C-9 布局不变量，防御性拒绝而非静默降级）。
    pub fn new(root: &Path, session_id: &str) -> Result<Self, SendError> {
        let session_id_san = sanitize_session_id(session_id);
        if session_id_san.is_empty() {
            return Err(SendError::CacheIo(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "session id sanitizes to empty (no [A-Za-z0-9_-] chars)",
            )));
        }
        let cache = MirrorCache {
            root: root.to_path_buf(),
            session_id_san,
        };
        fs::create_dir_all(cache.session_dir()).map_err(SendError::CacheIo)?;
        Ok(cache)
    }

    /// 空间守门（C-9）：cache_root 可用空间 < need → `CacheLowSpace{need, avail}`。
    /// 入参即 C-9「需求字节」；核减公式（清单总字节 − mirrored_bytes()）在 T6 会话层组装。
    pub fn ensure_space(&self, need_bytes: u64) -> Result<(), SendError> {
        let avail = fs2::available_space(&self.root).map_err(SendError::CacheIo)?;
        if avail < need_bytes {
            return Err(SendError::CacheLowSpace {
                need: need_bytes,
                avail,
            });
        }
        Ok(())
    }

    /// 已镜像分片字节总和（遍历 `f*` 目录下 `*.bin`）——供断点恢复核减需求，防 C-9 双计。
    pub fn mirrored_bytes(&self) -> Result<u64, SendError> {
        let mut total = 0u64;
        for fdir in Self::f_dirs(&self.session_dir())? {
            total += bin_bytes_in(&fdir)?;
        }
        Ok(total)
    }

    /// 镜像单分片（C-9 首读时机由 T7 会话层驱动）：写 `<name>.tmp` 后 rename 覆盖，
    /// 保证读者（重传路径）永远看到整片而非半截。
    pub fn mirror_chunk(
        &self,
        file_id: u8,
        chunk_index: u32,
        bytes: &[u8],
    ) -> Result<(), SendError> {
        let fdir = self.session_dir().join(format!("f{file_id}"));
        // 幂等 mkdir：断点恢复/清理后重写路径上不依赖调用方记忆「目录是否已建」
        fs::create_dir_all(&fdir).map_err(SendError::CacheIo)?;
        let target = fdir.join(format!("{chunk_index:08}.bin"));
        let tmp = fdir.join(format!("{chunk_index:08}.bin.tmp"));
        fs::write(&tmp, bytes).map_err(SendError::CacheIo)?;
        fs::rename(&tmp, &target).map_err(SendError::CacheIo)?;
        Ok(())
    }

    /// 读镜像分片：无 = `Ok(None)`（该分片从未发送——C-9 SourceLost 判定的「缓存亦无」臂）。
    pub fn read_chunk(&self, file_id: u8, chunk_index: u32) -> Result<Option<Vec<u8>>, SendError> {
        let target = self
            .session_dir()
            .join(format!("f{file_id}"))
            .join(format!("{chunk_index:08}.bin"));
        match fs::read(&target) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(SendError::CacheIo(e)),
        }
    }

    /// 终态清理（C-9）：删除 `f*` 镜像目录，保留 state.json（FR-6.17 位图元数据）。
    /// 例外三变体（SourceLost/CacheLowSpace/StateCorrupt）与 abandoned 不调用本方法——
    /// 发不发 TerminalCleaned 事件由 T7 会话层裁定（本层零事件依赖）。
    pub fn cleanup_terminal(&self) -> Result<(), SendError> {
        for fdir in Self::f_dirs(&self.session_dir())? {
            fs::remove_dir_all(&fdir).map_err(SendError::CacheIo)?;
        }
        Ok(())
    }

    /// 会话目录 `<root>/<session_id_san>`。
    pub fn session_dir(&self) -> PathBuf {
        self.root.join(&self.session_id_san)
    }

    /// 会话态文件路径（C-10 布局锚点）。
    pub fn state_path(&self) -> PathBuf {
        self.session_dir().join("state.json")
    }

    /// 会话目录下全部 `f*` 子目录（名字以 'f' 起头且确为目录——与 mirror_chunk 的产物形态
    /// 互为镜像）；会话目录不存在 = 空集（cleanup/mirrored_bytes 的幂等边）。
    /// pub(crate)：cache_gov 扫描/清扫复用同一目录形态判定（T3），禁双副本漂移。
    /// 并发容错边（T3 审查 1）：迭代项在列出后被并发清扫删走（Unix ENOENT / Windows
    /// delete-pending 即 ACCESS_DENIED）= NotFound/PermissionDenied 跳过/截断，禁按
    /// CacheIo 上抛停摆。
    pub(crate) fn f_dirs(session_dir: &Path) -> Result<Vec<PathBuf>, SendError> {
        let rd = match fs::read_dir(session_dir) {
            Ok(rd) => rd,
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied
                ) =>
            {
                return Ok(Vec::new());
            }
            Err(e) => return Err(SendError::CacheIo(e)),
        };
        let mut dirs = Vec::new();
        for entry in rd {
            let entry = match entry {
                Ok(e) => e,
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied
                    ) =>
                {
                    break;
                }
                Err(e) => return Err(SendError::CacheIo(e)),
            };
            let p = entry.path();
            let ft = match entry.file_type() {
                Ok(ft) => ft,
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied
                    ) =>
                {
                    continue;
                }
                Err(e) => return Err(SendError::CacheIo(e)),
            };
            let is_f_dir = ft.is_dir() && entry.file_name().to_string_lossy().starts_with('f');
            if is_f_dir {
                dirs.push(p);
            }
        }
        Ok(dirs)
    }
}

/// session_id san 化（C-9 防路径穿越）：剔除 `[A-Za-z0-9_-]` 外字符——服务端 id 是不
/// 透明串，`..`/`/`/`:` 等一概不得进入文件系统路径。pub(crate) 供 MirrorCache::new 与
/// cache_gov 驱逐路径两处复用（T3；过滤幂等，重复 san 化同值），壳外零暴露。
pub(crate) fn sanitize_session_id(session_id: &str) -> String {
    session_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect()
}

/// `f*` 目录内 `*.bin` 字节和——镜像字节口径唯一落位点（cache.rs:59 原逻辑原样迁址）：
/// 只计 `.bin`，崩在 tmp+rename 之间的半截不占口径。pub(crate) 供 cache_gov 的 cap 口径
/// 与 freed 统计复用（T3），禁双副本漂移。
/// 并发容错边（T3 审查 1）：f* 目录被并发清扫删走（Unix ENOENT / Windows delete-pending
/// 即 ACCESS_DENIED）= 空集；分片在列出后被删 = 跳过不计——字节已随目录消失，禁按
/// CacheIo 上抛停摆。
pub(crate) fn bin_bytes_in(fdir: &Path) -> Result<u64, SendError> {
    let rd = match fs::read_dir(fdir) {
        Ok(rd) => rd,
        Err(e)
            if matches!(
                e.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied
            ) =>
        {
            return Ok(0);
        }
        Err(e) => return Err(SendError::CacheIo(e)),
    };
    let mut total = 0u64;
    for entry in rd {
        let entry = match entry {
            Ok(e) => e,
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied
                ) =>
            {
                break;
            }
            Err(e) => return Err(SendError::CacheIo(e)),
        };
        let p = entry.path();
        // p.is_file() 对已消失路径自然返 false（统计型幂等），无 NotFound 出口
        if p.extension().map(|e| e == "bin").unwrap_or(false) && p.is_file() {
            match entry.metadata() {
                Ok(m) => total += m.len(),
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied
                    ) => {}
                Err(e) => return Err(SendError::CacheIo(e)),
            }
        }
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 隔离临时 cache root（进程 id + 用例 tag 防并行互踩）；首调先清残留。
    fn temp_root(tag: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("afsend-t5-cache-{}-{}", std::process::id(), tag));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    /// san 化：`a/b:c` → `abc`（C-9 剔除 `[A-Za-z0-9_-]` 外字符；`:` 在 Windows 是非法
    /// 文件名字符、`/` 是分隔符，两者都必须消失），且会话目录已 mkdir、state_path 锚点正确。
    #[test]
    fn sanitize_strips_disallowed_chars() {
        let root = temp_root("sanitize");
        let cache = MirrorCache::new(&root, "a/b:c").unwrap();
        let sd = cache.session_dir();
        assert_eq!(sd.file_name().unwrap().to_str().unwrap(), "abc");
        assert!(sd.is_dir(), "new() must mkdir -p the session dir");
        assert_eq!(cache.state_path(), sd.join("state.json"));
        let _ = fs::remove_dir_all(&root);
    }

    /// san 化后为空（纯 `///`）→ 拒绝（防御 C-9 布局不变量被空目录名击穿）。
    #[test]
    fn sanitize_to_empty_is_rejected() {
        let root = temp_root("sanitize-empty");
        assert!(matches!(
            MirrorCache::new(&root, "///"),
            Err(SendError::CacheIo(_))
        ));
        let _ = fs::remove_dir_all(&root);
    }

    /// mirror/read round-trip：写入落 `f0/00000005.bin` 精确路径、无 tmp 残留、读回等值；
    /// 未发送分片读 = None。
    #[test]
    fn mirror_read_round_trip() {
        let root = temp_root("round-trip");
        let cache = MirrorCache::new(&root, "sess1").unwrap();
        cache.mirror_chunk(0, 5, b"hello").unwrap();
        let target = root.join("sess1").join("f0").join("00000005.bin");
        assert_eq!(fs::read(&target).unwrap(), b"hello");
        assert!(!root.join("sess1/f0/00000005.bin.tmp").exists());
        assert_eq!(cache.read_chunk(0, 5).unwrap(), Some(b"hello".to_vec()));
        assert_eq!(cache.read_chunk(1, 0).unwrap(), None);
        let _ = fs::remove_dir_all(&root);
    }

    /// mirrored_bytes 求和：两文件多分片累计，`.tmp` 不计；cleanup 后归零。
    #[test]
    fn mirrored_bytes_sums_bin_files() {
        let root = temp_root("mirrored-bytes");
        let cache = MirrorCache::new(&root, "sess2").unwrap();
        cache.mirror_chunk(0, 0, &[0u8; 100]).unwrap();
        cache.mirror_chunk(0, 1, &[0u8; 30]).unwrap();
        cache.mirror_chunk(2, 0, &[0u8; 19]).unwrap();
        assert_eq!(cache.mirrored_bytes().unwrap(), 149);
        cache.cleanup_terminal().unwrap();
        assert_eq!(cache.mirrored_bytes().unwrap(), 0);
        let _ = fs::remove_dir_all(&root);
    }

    /// 终态清理（C-9）：`f*` 全删、state.json 原样保留。
    #[test]
    fn cleanup_removes_chunks_keeps_state() {
        let root = temp_root("cleanup");
        let cache = MirrorCache::new(&root, "sess3").unwrap();
        cache.mirror_chunk(0, 0, b"aa").unwrap();
        cache.mirror_chunk(7, 12345, b"bb").unwrap();
        fs::write(cache.state_path(), b"{}").unwrap();

        cache.cleanup_terminal().unwrap();

        assert!(!root.join("sess3/f0").exists());
        assert!(!root.join("sess3/f7").exists());
        assert_eq!(
            fs::read(cache.state_path()).unwrap(),
            b"{}",
            "state.json must survive"
        );
        // 幂等边：清理后再 cleanup / mirrored_bytes 不报错
        cache.cleanup_terminal().unwrap();
        assert_eq!(cache.mirrored_bytes().unwrap(), 0);
        let _ = fs::remove_dir_all(&root);
    }

    /// 空间守门（R-6）：`u64::MAX` 需求必超任何真实盘 → CacheLowSpace{need = u64::MAX}，
    /// 不依赖真实盘满；零需求恒过（avail < 0 为永假式）。
    #[test]
    fn ensure_space_triggers_low_space_on_u64_max() {
        let root = temp_root("low-space");
        let cache = MirrorCache::new(&root, "sess4").unwrap();
        let err = cache.ensure_space(u64::MAX).unwrap_err();
        assert!(
            matches!(err, SendError::CacheLowSpace { need: u64::MAX, .. }),
            "got {err:?}"
        );
        assert!(cache.ensure_space(0).is_ok());
        let _ = fs::remove_dir_all(&root);
    }
}
