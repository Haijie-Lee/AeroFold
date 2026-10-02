//! 设备身份持久化（U-C-01 T6，C-10）：identity.json = 唯一身份源。
//! 三分支语义（C-10 锁定）：不存在=Ok(None)（调用方走注册链）；存在且合法=Ok(Some)；
//! 存在但损坏=Err 显式报错——**禁静默重建**（身份静默丢失不可接受：device_id 变更
//! 即对端视角换机，历史会话/白名单关系全部失联）。
//! 落盘格式（C-10 键名逐字）：`{version:1, device_id, secret_key_b64, token, server,
//! registered_at}`；secret_key_b64 = ed25519 种子（32B）base64 **标准带填充**。

use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine as _;
use ed25519_dalek::SigningKey;
use serde::{Deserialize, Serialize};

/// 身份文件名（dir 由壳层注入：AEROFOLD_IDENTITY_DIR env 优先，否则 app_data_dir/aerofold）。
pub const IDENTITY_FILE: &str = "identity.json";

/// 私钥字节长度（ed25519 种子）。
const SEED_LEN: usize = 32;

#[derive(Debug)]
pub enum IdentityError {
    /// 目录/文件 IO 失败（读写路径问题，非内容问题）。
    Io(std::io::Error),
    /// 文件存在但内容不合法：JSON 坏/版本不符/base64 坏/种子非 32B/device_id 空。
    /// 加载路径遇此必须上抛（C-10 三分支），禁回退到 generate。
    Corrupt(String),
    /// 序列化失败（仅写路径；全字符串字段下实际不可达，防御面）。
    Serde(serde_json::Error),
}

impl std::fmt::Display for IdentityError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            IdentityError::Io(e) => write!(f, "identity io: {e}"),
            IdentityError::Corrupt(why) => write!(f, "identity file corrupt: {why}"),
            IdentityError::Serde(e) => write!(f, "identity serde: {e}"),
        }
    }
}

impl std::error::Error for IdentityError {}

impl From<std::io::Error> for IdentityError {
    fn from(e: std::io::Error) -> Self {
        IdentityError::Io(e)
    }
}

impl From<serde_json::Error> for IdentityError {
    fn from(e: serde_json::Error) -> Self {
        IdentityError::Serde(e)
    }
}

/// 运行时身份（内存态：种子为原始 32 字节；token = C-1 换票所得 device_token）。
#[derive(Debug, Clone)]
pub struct Identity {
    pub device_id: String,
    pub secret_key: [u8; SEED_LEN],
    pub token: String,
    pub server: String,
    /// 注册完成时刻（unix 秒；仅留痕，无定时语义）。
    pub registered_at: u64,
}

/// 落盘投影（C-10 键名逐字；与运行时结构分离——序列化面只暴露 b64 种子）。
#[derive(Serialize, Deserialize)]
struct IdentityFile {
    version: u32,
    device_id: String,
    secret_key_b64: String,
    token: String,
    server: String,
    registered_at: u64,
}

/// 生成新身份种子态：device_id/token/server 为空，由注册链（C-1）回填后才可 save
/// ——空字段身份落盘会在 load 时判 Corrupt，结构性堵住「生成了但没注册」的半态。
pub fn generate() -> Identity {
    // rand 0.8 OsRng（C-9/R-6 组合实测解析成功）；SigningKey::generate 需 rand_core
    // feature（C-9 已钉）——禁用非 CSPRNG 备选
    let mut rng = rand::rngs::OsRng;
    let signing = SigningKey::generate(&mut rng);
    Identity {
        device_id: String::new(),
        secret_key: signing.to_bytes(),
        token: String::new(),
        server: String::new(),
        registered_at: unix_now(),
    }
}

impl Identity {
    /// 公钥导出：raw 32B 公钥 base64 标准带填充（C-1 注册体 public_key 形态；
    /// learnings：GNU 工具链拒无填充——STANDARD 引擎恒带填充，禁改 Raw 引擎）。
    pub fn public_key_b64(&self) -> String {
        let signing = SigningKey::from_bytes(&self.secret_key);
        B64.encode(signing.verifying_key().as_bytes())
    }

    /// 持久化：dir 不存在则建；unix 0600（身份文件=私钥等价物）。Windows 注记：
    /// 无 chmod 等价面，0600 语义由用户目录默认 ACL 承担（C-10 注记位）。
    /// SEC-C4 原子写（SEC-06，审查轮加固）：tmp 同目录、创建即 0600（unix
    /// OpenOptions.mode——无 0644 窗口）、数据块 sync_all 后再 rename 替换既有件
    /// （同卷 rename 两平台原子，std rename 带 REPLACE 语义）——直写的两撕裂向量
    /// 就此闭合：①并发/中断读到半份 JSON（rename 原子替换）②断电重放零长终件
    /// （NTFS 无 ext4 data=ordered 之惠，rename 返回≠数据落盘，故先 fsync）。
    /// 并发 save = 后写者整份胜出：单进程仅 token 域可变（rest.rs refresh），
    /// 落败 token 是仍有效的 10min JWT，401 自愈刷新——无锁 RMW 裁定良性。
    pub fn save(&self, dir: &Path) -> Result<(), IdentityError> {
        fs::create_dir_all(dir)?;
        let file = IdentityFile {
            version: 1,
            device_id: self.device_id.clone(),
            secret_key_b64: B64.encode(self.secret_key),
            token: self.token.clone(),
            server: self.server.clone(),
            registered_at: self.registered_at,
        };
        let json = serde_json::to_string_pretty(&file)?;
        let path = dir.join(IDENTITY_FILE);
        let tmp = dir.join(format!("{IDENTITY_FILE}.tmp"));
        #[cfg(unix)]
        let opts = {
            use std::os::unix::fs::OpenOptionsExt as _;
            let mut o = OpenOptions::new();
            o.write(true).create(true).truncate(true).mode(0o600);
            o
        };
        #[cfg(not(unix))]
        let opts = {
            let mut o = OpenOptions::new();
            o.write(true).create(true).truncate(true);
            o
        };
        let mut f = opts.open(&tmp)?;
        f.write_all(json.as_bytes())?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, &path)?;
        Ok(())
    }
}

/// 三分支加载（C-10 逐字）：不存在=Ok(None)/合法=Ok(Some)/损坏=Err(Corrupt)。
/// 损坏判定 = JSON 不可解析、version != 1、secret_key_b64 非 base64 或非 32B、
/// device_id 为空——任一命中即 Err，**调用方禁捕获后重建**。
pub fn load_or_none(dir: &Path) -> Result<Option<Identity>, IdentityError> {
    let path = dir.join(IDENTITY_FILE);
    if !path.exists() {
        return Ok(None);
    }
    let raw = fs::read(&path)?;
    let text =
        String::from_utf8(raw).map_err(|_| IdentityError::Corrupt("not utf-8".to_string()))?;
    let file: IdentityFile = serde_json::from_str(&text)
        .map_err(|e| IdentityError::Corrupt(format!("bad json: {e}")))?;
    if file.version != 1 {
        return Err(IdentityError::Corrupt(format!(
            "unsupported version {}",
            file.version
        )));
    }
    if file.device_id.is_empty() {
        return Err(IdentityError::Corrupt("empty device_id".to_string()));
    }
    let secret_key = decode_seed(&file.secret_key_b64)?;
    Ok(Some(Identity {
        device_id: file.device_id,
        secret_key,
        token: file.token,
        server: file.server,
        registered_at: file.registered_at,
    }))
}

/// 种子解码：base64 标准填充 + 恰 32B，两段校验分开报（排障可辨）。
fn decode_seed(b64: &str) -> Result<[u8; SEED_LEN], IdentityError> {
    let raw = B64
        .decode(b64)
        .map_err(|e| IdentityError::Corrupt(format!("bad secret_key_b64: {e}")))?;
    let seed: [u8; SEED_LEN] = raw
        .try_into()
        .map_err(|raw: Vec<u8>| IdentityError::Corrupt(format!("seed len {}", raw.len())))?;
    Ok(seed)
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 隔离临时目录（禁新 dev 依赖——手卷唯一后缀 + best-effort 清理）。
    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!(
            "aerofold-identity-test-{tag}-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn sample_identity() -> Identity {
        Identity {
            device_id: "dev_abcdefghijklmnopqrstuvwxyz".to_string(),
            secret_key: [9u8; SEED_LEN],
            token: "tok".to_string(),
            server: "https://example.test".to_string(),
            registered_at: 1_726_000_000,
        }
    }

    /// ① 种子→公钥确定性：同种子两次导出恒等 + base64 标准填充形态恰 44 字符
    /// （32B → ceil(32/3)*4 = 44，填充 '=' 在位）。
    #[test]
    fn seed_to_public_key_deterministic() {
        let a = Identity {
            secret_key: [7u8; SEED_LEN],
            ..sample_identity()
        };
        let b = Identity {
            secret_key: [7u8; SEED_LEN],
            ..sample_identity()
        };
        let pk = a.public_key_b64();
        assert_eq!(pk, b.public_key_b64(), "同种子公钥必须确定");
        assert_eq!(pk.len(), 44, "base64std(32B) = 44 字符含填充");
        assert!(
            pk.ends_with('=') && !pk.ends_with("=="),
            "32B 恰余 1 字节 → 单 '=' 填充"
        );
    }

    /// ② save/load 回环：五字段逐一相等（种子字节级）。
    #[test]
    fn save_load_roundtrip() {
        let dir = temp_dir("roundtrip");
        let id = sample_identity();
        id.save(&dir).unwrap();
        let loaded = load_or_none(&dir).unwrap().expect("save 后必须 Some");
        assert_eq!(loaded.device_id, id.device_id);
        assert_eq!(loaded.secret_key, id.secret_key);
        assert_eq!(loaded.token, id.token);
        assert_eq!(loaded.server, id.server);
        assert_eq!(loaded.registered_at, id.registered_at);
        fs::remove_dir_all(&dir).ok();
    }

    /// ②b SEC-C4 原子写形态：save 后无 .tmp 残留（rename 消费）、双写幂等
    /// （覆写既有件成功且终件可回读——并发 save 后写胜出面的最小钉）。
    #[test]
    fn save_atomic_no_tmp_residue_and_idempotent() {
        let dir = temp_dir("atomic");
        let id = sample_identity();
        id.save(&dir).unwrap();
        assert!(
            !dir.join(format!("{IDENTITY_FILE}.tmp")).exists(),
            "tmp 必须被 rename 消费，残留即撕裂窗复现面"
        );
        id.save(&dir).unwrap();
        assert!(
            load_or_none(&dir).unwrap().is_some(),
            "覆写后终件必须可回读（后写整份胜出）"
        );
        fs::remove_dir_all(&dir).ok();
    }

    /// ③ 损坏文件 → Err(Corrupt) 显式报错（三分支负向）；**文件内容未被改写**
    /// （禁静默重建的结构性证据：load 路径无写副作用）。
    #[test]
    fn corrupt_file_explicit_error_no_rewrite() {
        let dir = temp_dir("corrupt");
        let garbage = b"{{{ not json at all";
        fs::write(dir.join(IDENTITY_FILE), garbage).unwrap();
        let err = load_or_none(&dir).unwrap_err();
        assert!(
            matches!(err, IdentityError::Corrupt(_)),
            "want Corrupt, got {err:?}"
        );
        let after = fs::read(dir.join(IDENTITY_FILE)).unwrap();
        assert_eq!(after, garbage.to_vec(), "损坏文件禁止被改写（负向锚）");
        fs::remove_dir_all(&dir).ok();
    }

    /// ③b 损坏形态细分：JSON 合法但版本不符 / 种子非 32B / device_id 空，均 Corrupt。
    #[test]
    fn corrupt_variants() {
        let dir = temp_dir("variants");
        for (tag, body) in [
            (
                "bad version",
                r#"{"version":2,"device_id":"dev_x","secret_key_b64":"CQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQk=","token":"t","server":"s","registered_at":0}"#,
            ),
            (
                "short seed",
                r#"{"version":1,"device_id":"dev_x","secret_key_b64":"CQ==","token":"t","server":"s","registered_at":0}"#,
            ),
            (
                "empty device",
                r#"{"version":1,"device_id":"","secret_key_b64":"CQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQkJCQk=","token":"t","server":"s","registered_at":0}"#,
            ),
        ] {
            fs::write(dir.join(IDENTITY_FILE), body).unwrap();
            let err = load_or_none(&dir).unwrap_err();
            assert!(
                matches!(err, IdentityError::Corrupt(_)),
                "{tag}: want Corrupt, got {err:?}"
            );
        }
        fs::remove_dir_all(&dir).ok();
    }

    /// ④ 不存在 → Ok(None)（三分支正向；目录本身可不存在）。
    #[test]
    fn missing_file_ok_none() {
        let dir = temp_dir("missing/inner");
        assert!(load_or_none(&dir).unwrap().is_none());
        fs::remove_dir_all(temp_parent(&dir)).ok();
    }

    fn temp_parent(p: &Path) -> std::path::PathBuf {
        p.ancestors().nth(1).unwrap().to_path_buf()
    }
}
