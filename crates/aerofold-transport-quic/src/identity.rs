//! 身份与指纹钉扎（U-M2-05 T1；契约矩阵 identity.rs 段）。
//!
//! 信任模型：双端 ephemeral 自签证书，客户端以 SHA-256(对端 end-entity cert DER)
//! == 期望指纹作唯一信任判据（信任锚=票对/sid 信道，与 Noise_XX 严格等价）——
//! 不验链、不验名；指纹为公钥哈希，可记录（G4）。

use std::sync::Arc;

use aerofold_transport::TransportError;
use rcgen::KeyPair;
use rustls::client::danger::{ServerCertVerified, ServerCertVerifier};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, Error as TlsError, SignatureScheme};

/// QUIC 握手 ALPN（契约矩阵逐字）。双端必须同声明，漏设=握手 NoApplicationProtocol（R3-F3）。
pub const ALPN: &str = "aerofold/1";

/// 客户端 connect 时的 server_name（SNI 不参与 pin 验证，仅占 quinn API 位；
/// quinn 0.11 的 server_name 在 connect(addr, name) 传入而非端点配置——R8 勘误行见 plan §8）。
pub const SERVER_NAME: &str = "aerofold";

/// 本端 ephemeral 身份：自签 end-entity 证书 + 私钥 + 预算好的指纹。
pub struct Identity {
    cert_der: CertificateDer<'static>,
    key_der: PrivateKeyDer<'static>,
    fp: [u8; 32],
}

impl std::fmt::Debug for Identity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // 指纹=公钥哈希可记录（G4）；证书 DER/私钥不进 Debug 面
        f.debug_struct("Identity")
            .field("fingerprint", &hex_short(&self.fp))
            .finish()
    }
}

impl Identity {
    /// 生成 ephemeral 自签身份（ECDSA P-256，ring 后端）。
    ///
    /// 每次调用独立密钥对——身份生命周期=进程/会话，无持久化需求（钉扎信任锚在 FPX 信道）。
    pub fn generate() -> Result<Self, TransportError> {
        // 显式钉 P-256 签名算法（plan 钉扎=ECDSA P-256），不用 rcgen 默认选择
        let key_pair = KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256)
            .map_err(|e| TransportError::Handshake(format!("keygen failed: {e}")))?;
        let cert = rcgen::CertificateParams::new(Vec::<String>::new())
            .map_err(|e| TransportError::Handshake(format!("cert params: {e}")))?
            .self_signed(&key_pair)
            .map_err(|e| TransportError::Handshake(format!("self-sign failed: {e}")))?;
        // rcgen serialize_der 产出 PKCS#8 DER，恰为 rustls/quinn 消费形态
        let key_der: PrivateKeyDer<'static> =
            PrivatePkcs8KeyDer::from(key_pair.serialize_der()).into();
        let cert_der = cert.der().clone();
        // 指纹在生成时预算一次（证书不可变）
        let fp = sha256(cert_der.as_ref());
        Ok(Self {
            cert_der,
            key_der,
            fp,
        })
    }

    /// SHA-256(end-entity cert DER)——32B 公钥哈希。
    pub fn fingerprint(&self) -> [u8; 32] {
        self.fp
    }

    /// 证书 DER（同 crate 消费：conn.rs 装配 ServerConfig / 测试喂 verifier）。
    pub(crate) fn cert_der(&self) -> &CertificateDer<'static> {
        &self.cert_der
    }

    /// 私钥 DER（同 crate 消费：conn.rs 装配 ServerConfig）。
    pub(crate) fn key_der(&self) -> &PrivateKeyDer<'static> {
        &self.key_der
    }
}

/// 构造指纹钉扎校验器：比对 SHA-256(peer cert DER) == expected，命中即过；
/// 不验链、不验名（契约矩阵 litmus P10）。
pub fn pin_verifier(expected: [u8; 32]) -> Arc<dyn ServerCertVerifier> {
    Arc::new(PinnedCertVerifier {
        expected,
        provider: rustls::crypto::ring::default_provider(),
    })
}

/// 指纹钉扎 ServerCertVerifier。
///
/// 辅助面（litmus P10 注）：签名验证走 rustls ring 原语透传
/// （`crypto::verify_tls12/13_signature` + provider 的 WebPkiSupportedAlgorithms），
/// supported_verify_schemes=ring 默认集（含 ECDSA_P256_SHA256）——只钉身份，不钉算法面。
#[derive(Debug)]
struct PinnedCertVerifier {
    /// 期望的 end-entity 证书 DER 哈希（公钥哈希，G4 允许记录）
    expected: [u8; 32],
    provider: CryptoProvider,
}

impl ServerCertVerifier for PinnedCertVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, TlsError> {
        // 唯一判据=指纹字节相等；不验链不验名，故 intermediates/server_name/时间全弃
        if sha256(end_entity.as_ref()) == self.expected {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(TlsError::General("pinned fingerprint mismatch".into()))
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, TlsError> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, TlsError> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .mapping
            .iter()
            .map(|(scheme, _)| *scheme)
            .collect()
    }
}

/// ring SHA-256 单次摘要（输出恒 32B，try_into 不可失败）。
fn sha256(data: &[u8]) -> [u8; 32] {
    ring::digest::digest(&ring::digest::SHA256, data)
        .as_ref()
        .try_into()
        .expect("SHA-256 output is always 32 bytes")
}

/// 指纹十六进制短形（Debug 面/日志用，仅 8 字节前缀——防日志膨胀，非 G4 红线）。
fn hex_short(fp: &[u8; 32]) -> String {
    fp[..8].iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::pki_types::{ServerName, UnixTime};

    /// T1 具名测试 1：指纹恒 32B、非全零、两次生成身份不同（ephemeral）。
    #[test]
    fn identity_generate_fingerprint_len() {
        let fp = Identity::generate().expect("generate").fingerprint();
        assert_eq!(fp.len(), 32);
        assert_ne!(fp, [0u8; 32], "fingerprint must not be all-zero");
        let other = Identity::generate().expect("generate again").fingerprint();
        assert_ne!(fp, other, "ephemeral identities must differ");
    }

    /// T1 具名测试 2：pin 校验器对匹配指纹放行；且辅助面 supported_verify_schemes
    /// 为 ring 默认集（含 ECDSA_P256——litmus P10 注）。
    #[test]
    fn pin_verifier_accepts_match() {
        let id = Identity::generate().expect("generate");
        let verifier = pin_verifier(id.fingerprint());
        let name = ServerName::try_from(SERVER_NAME.to_string()).expect("server name");
        let verdict = verifier.verify_server_cert(id.cert_der(), &[], &name, &[], UnixTime::now());
        assert!(verdict.is_ok(), "matching fingerprint must be accepted");
        assert!(
            verifier
                .supported_verify_schemes()
                .contains(&rustls::SignatureScheme::ECDSA_NISTP256_SHA256),
            "ring default scheme set must contain ECDSA_P256_SHA256"
        );
    }

    /// T1 具名测试 3（负向）：指纹不匹配必须拒绝。
    #[test]
    fn pin_verifier_rejects_mismatch() {
        let id = Identity::generate().expect("generate");
        let decoy = Identity::generate().expect("generate decoy");
        let verifier = pin_verifier(decoy.fingerprint());
        let name = ServerName::try_from(SERVER_NAME.to_string()).expect("server name");
        let verdict = verifier.verify_server_cert(id.cert_der(), &[], &name, &[], UnixTime::now());
        assert!(verdict.is_err(), "mismatched fingerprint must be rejected");
    }
}
