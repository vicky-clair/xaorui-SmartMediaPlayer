//! 安全工具集：AES-256-GCM 凭据加密保险箱、SSRF URL 校验与日志脱敏。

use aes_gcm::{
    aead::{Aead, KeyInit},
    Aes256Gcm, Nonce,
};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use rand::RngCore;
use sha2::{Digest, Sha256};
use std::net::IpAddr;
use url::Url;

use crate::error::{AppError, AppResult};

/// 基于 AES-256-GCM 的媒体服务器令牌加解密工具，用于 SQLite 密文持久化。
#[derive(Clone)]
pub struct SecretVault {
    cipher: Aes256Gcm,
}

impl SecretVault {
    /// 通过原始主密钥材料派生 32 字节 AES-256 密钥。
    pub fn from_raw_key(key_material: &[u8]) -> Self {
        let mut hasher = Sha256::new();
        hasher.update(key_material);
        let derived = hasher.finalize();
        let cipher = Aes256Gcm::new_from_slice(&derived).expect("SHA-256 produces 32-byte key");
        Self { cipher }
    }

    pub fn encrypt(&self, plaintext: &str) -> AppResult<String> {
        let mut nonce_bytes = [0u8; 12];
        rand::thread_rng().fill_bytes(&mut nonce_bytes);
        let nonce = Nonce::from_slice(&nonce_bytes);
        let ciphertext = self
            .cipher
            .encrypt(nonce, plaintext.as_bytes())
            .map_err(|_| AppError::Internal("failed to encrypt secret".into()))?;
        let mut combined = Vec::with_capacity(12 + ciphertext.len());
        combined.extend_from_slice(&nonce_bytes);
        combined.extend_from_slice(&ciphertext);
        Ok(format!("v1:{}", B64.encode(combined)))
    }

    pub fn decrypt(&self, encoded: &str) -> AppResult<String> {
        let payload = encoded
            .strip_prefix("v1:")
            .ok_or_else(|| AppError::Storage("unsupported secret ciphertext format".into()))?;
        let combined = B64
            .decode(payload)
            .map_err(|_| AppError::Storage("corrupted secret encoding".into()))?;
        if combined.len() <= 12 {
            return Err(AppError::Storage("corrupted secret payload".into()));
        }
        let (nonce_bytes, ciphertext) = combined.split_at(12);
        let nonce = Nonce::from_slice(nonce_bytes);
        let plaintext = self
            .cipher
            .decrypt(nonce, ciphertext)
            .map_err(|_| AppError::Storage("failed to decrypt stored credential".into()))?;
        String::from_utf8(plaintext)
            .map_err(|_| AppError::Storage("decrypted credential is not valid UTF-8".into()))
    }
}

/// 校验用户输入的媒体服务器地址，防范 SSRF 与非法协议。
/// 允许局域网/本机 HTTP/HTTPS 地址，禁止 file://、云元数据地址以及 URL 内嵌账号密码。
pub fn validate_server_url(raw: &str) -> AppResult<Url> {
    let trimmed = raw.trim().trim_end_matches('/');
    let url = Url::parse(trimmed)
        .map_err(|e| AppError::SecurityViolation(format!("invalid server URL: {e}")))?;

    match url.scheme() {
        "http" | "https" => {}
        scheme => {
            return Err(AppError::SecurityViolation(format!(
                "unsupported URL scheme '{scheme}'; only http and https are allowed"
            )));
        }
    }

    if !url.username().is_empty() || url.password().is_some() {
        return Err(AppError::SecurityViolation(
            "URLs must not embed credentials in userinfo".into(),
        ));
    }

    let host = url
        .host_str()
        .ok_or_else(|| AppError::SecurityViolation("URL must include a hostname".into()))?;

    let host_lower = host.to_ascii_lowercase();
    if host_lower == "metadata.google.internal" || host_lower == "metadata" {
        return Err(AppError::SecurityViolation(
            "cloud metadata hostnames are blocked".into(),
        ));
    }

    if let Ok(ip) = host.trim_matches(|c| c == '[' || c == ']').parse::<IpAddr>() {
        if is_blocked_metadata_ip(ip) {
            return Err(AppError::SecurityViolation(
                "link-local or cloud metadata IP addresses are blocked".into(),
            ));
        }
    }

    Ok(url)
}

fn is_blocked_metadata_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let octets = v4.octets();
            // 169.254.0.0/16 (link-local & AWS/GCP/Azure metadata), 100.100.100.200 (Alibaba metadata), 0.0.0.0/8
            (octets[0] == 169 && octets[1] == 254)
                || (octets == [100, 100, 100, 200])
                || octets[0] == 0
        }
        IpAddr::V6(v6) => {
            let segs = v6.segments();
            // fe80::/10 link-local or unspecified :: or fd00:ec2::254
            (segs[0] & 0xffc0) == 0xfe80 || v6.is_unspecified() || (segs[0] == 0xfd00 && segs[1] == 0x0ec2)
        }
    }
}

/// 在写入日志前对 URL 中的敏感查询参数（token/key/pass/auth）进行脱敏替换。
pub fn redact_url(raw: &str) -> String {
    let Ok(mut url) = Url::parse(raw) else {
        return "<invalid-url>".to_string();
    };
    let pairs: Vec<(String, String)> = url
        .query_pairs()
        .map(|(k, v)| {
            let kl = k.to_ascii_lowercase();
            if kl.contains("token") || kl.contains("key") || kl.contains("pass") || kl.contains("auth") {
                (k.into_owned(), "REDACTED".to_string())
            } else {
                (k.into_owned(), v.into_owned())
            }
        })
        .collect();
    if pairs.is_empty() {
        url.set_query(None);
    } else {
        url.query_pairs_mut().clear().extend_pairs(pairs);
    }
    url.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vault_roundtrip() {
        let vault = SecretVault::from_raw_key(b"test-master-key-123");
        let enc = vault.encrypt("super-secret-token").unwrap();
        assert_ne!(enc, "super-secret-token");
        assert!(enc.starts_with("v1:"));
        let dec = vault.decrypt(&enc).unwrap();
        assert_eq!(dec, "super-secret-token");
    }

    #[test]
    fn validate_url_allows_lan_blocks_metadata() {
        assert!(validate_server_url("http://192.168.9.165:8077").is_ok());
        assert!(validate_server_url("https://plex.local:32400").is_ok());
        assert!(validate_server_url("http://169.254.169.254/latest/meta-data").is_err());
        assert!(validate_server_url("file:///etc/passwd").is_err());
        assert!(validate_server_url("http://user:pass@192.168.1.2:8096").is_err());
    }

    #[test]
    fn redact_url_hides_tokens() {
        let redacted = redact_url("http://192.168.9.165:8077/Videos/1/stream?static=true&api_key=SECRET123&X-Plex-Token=PLEXTOK");
        assert!(!redacted.contains("SECRET123"));
        assert!(!redacted.contains("PLEXTOK"));
        assert!(redacted.contains("REDACTED"));
    }
}
