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

    if let Ok(ip) = host
        .trim_matches(|c| c == '[' || c == ']')
        .parse::<IpAddr>()
    {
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
            // 先对 IPv4-mapped（::ffff:169.254.169.254）与 IPv4-compatible（::169.254.169.254）地址归一化再按 IPv4 规则校验
            if let Some(v4) = v6.to_ipv4_mapped().or_else(|| v6.to_ipv4()) {
                return is_blocked_metadata_ip(IpAddr::V4(v4));
            }
            let segs = v6.segments();
            // fe80::/10 link-local or unspecified :: or fd00:ec2::254
            (segs[0] & 0xffc0) == 0xfe80
                || v6.is_unspecified()
                || (segs[0] == 0xfd00 && segs[1] == 0x0ec2)
        }
    }
}

/// 解析并验证后的 Samba (SMB) 连接目标信息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedSmbTarget {
    pub host: String,
    pub port: u16,
    pub share: String,
    pub base_subpath: String,
}

/// 严格校验 Samba 共享地址（格式：smb://host[:port]/share[/subpath]）。
/// 禁止云元数据地址、内嵌账号密码、路径穿越及非法控制字符。
pub fn validate_smb_url(raw: &str) -> AppResult<ParsedSmbTarget> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.contains('\0') || trimmed.contains('\r') || trimmed.contains('\n') {
        return Err(AppError::SecurityViolation(
            "SMB URL contains invalid control characters".into(),
        ));
    }
    if let Some(after_scheme) = trimmed.strip_prefix("smb://") {
        if let Some((_, raw_path)) = after_scheme.split_once('/') {
            let decoded_raw = percent_decode_path(raw_path)?;
            if decoded_raw
                .split(['/', '\\'])
                .any(|seg| seg == "." || seg == ".." || seg.contains('"'))
            {
                return Err(AppError::SecurityViolation(
                    "SMB URL path contains forbidden traversal or quote characters".into(),
                ));
            }
        }
    }

    let url = Url::parse(trimmed)
        .map_err(|e| AppError::SecurityViolation(format!("invalid SMB URL: {e}")))?;

    if url.scheme() != "smb" {
        return Err(AppError::SecurityViolation(format!(
            "unsupported SMB URL scheme '{}'; expected 'smb'",
            url.scheme()
        )));
    }

    if !url.username().is_empty() || url.password().is_some() {
        return Err(AppError::SecurityViolation(
            "SMB URLs must not embed credentials in userinfo".into(),
        ));
    }

    let host = url
        .host_str()
        .ok_or_else(|| AppError::SecurityViolation("SMB URL must include a hostname".into()))?;
    let host_lower = host.to_ascii_lowercase();
    if host_lower == "metadata.google.internal" || host_lower == "metadata" {
        return Err(AppError::SecurityViolation(
            "cloud metadata hostnames are blocked".into(),
        ));
    }
    if let Ok(ip) = host
        .trim_matches(|c| c == '[' || c == ']')
        .parse::<IpAddr>()
    {
        if is_blocked_metadata_ip(ip) {
            return Err(AppError::SecurityViolation(
                "link-local or cloud metadata IP addresses are blocked".into(),
            ));
        }
    }

    let decoded_path = percent_decode_path(url.path())?;
    let mut segments = decoded_path
        .trim_matches('/')
        .split('/')
        .filter(|s| !s.is_empty());

    let share = segments
        .next()
        .ok_or_else(|| {
            AppError::SecurityViolation(
                "SMB URL must specify a share name (e.g. smb://192.168.1.10/Movies)".into(),
            )
        })?
        .to_string();

    if share == "." || share == ".." || share.contains('\\') || share.contains('"') {
        return Err(AppError::SecurityViolation("invalid SMB share name".into()));
    }

    let mut sub_parts = Vec::new();
    for seg in segments {
        if seg == "." || seg == ".." || seg.contains('\\') || seg.contains('"') {
            return Err(AppError::SecurityViolation(
                "SMB subpath contains forbidden traversal or quote characters".into(),
            ));
        }
        sub_parts.push(seg);
    }

    Ok(ParsedSmbTarget {
        host: host.trim_matches(|c| c == '[' || c == ']').to_string(),
        port: url.port().unwrap_or(445),
        share,
        base_subpath: sub_parts.join("/"),
    })
}

fn percent_decode_path(input: &str) -> AppResult<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex_str = std::str::from_utf8(&bytes[i + 1..i + 3])
                .map_err(|_| AppError::SecurityViolation("invalid percent encoding".into()))?;
            let val = u8::from_str_radix(hex_str, 16)
                .map_err(|_| AppError::SecurityViolation("invalid percent encoding".into()))?;
            out.push(val);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out)
        .map_err(|_| AppError::SecurityViolation("SMB path is not valid UTF-8".into()))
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
            if kl.contains("token")
                || kl.contains("key")
                || kl.contains("pass")
                || kl.contains("auth")
            {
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

/// 对任意日志或 FFmpeg stderr 诊断文本中的 URL 查询凭据与敏感请求头执行脱敏，避免令牌落库或外泄。
pub fn redact_text_secrets(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for (idx, tok) in input.split(' ').enumerate() {
        if idx > 0 {
            out.push(' ');
        }
        let trimmed = tok.trim_matches(|c: char| matches!(c, '\'' | '"' | '(' | ')' | ',' | ';'));
        if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            let redacted = redact_url(trimmed);
            out.push_str(&tok.replace(trimmed, &redacted));
            continue;
        }
        let lower = tok.to_ascii_lowercase();
        if let Some(eq_pos) = tok.find('=') {
            let key_lower = lower[..eq_pos]
                .trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-');
            if key_lower.contains("token")
                || key_lower.contains("key")
                || key_lower.contains("pass")
                || key_lower.contains("auth")
                || key_lower.contains("secret")
            {
                out.push_str(&tok[..=eq_pos]);
                out.push_str("REDACTED");
                continue;
            }
        }
        out.push_str(tok);
    }
    // 兜底屏蔽头值形式（如 Authorization: Basic xxx / X-Emby-Token: xxx）
    for header_prefix in [
        "Authorization:",
        "authorization:",
        "X-Emby-Token:",
        "x-emby-token:",
        "X-Plex-Token:",
        "x-plex-token:",
        "X-Internal-Token:",
        "x-internal-token:",
        "X-Bridge-Token:",
        "x-bridge-token:",
    ] {
        while let Some(pos) = out.find(header_prefix) {
            let val_start = pos + header_prefix.len();
            let rest = &out[val_start..];
            let end_rel = rest.find(['\r', '\n', '|']).unwrap_or(rest.len());
            if rest[..end_rel].trim() == "REDACTED" {
                break;
            }
            out.replace_range(val_start..val_start + end_rel, " REDACTED");
        }
    }
    out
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
        assert!(validate_server_url("http://[::ffff:169.254.169.254]/latest/meta-data").is_err());
        assert!(validate_server_url("http://[::ffff:a9fe:a9fe]/latest/meta-data").is_err());
        assert!(validate_server_url("http://[::ffff:100.100.100.200]/latest").is_err());
        assert!(validate_server_url("http://[::169.254.169.254]/latest").is_err());
        assert!(validate_server_url("file:///etc/passwd").is_err());
        assert!(validate_server_url("http://user:pass@192.168.1.2:8096").is_err());
    }

    #[test]
    fn validate_smb_url_allows_lan_and_blocks_unsafe() {
        let parsed = validate_smb_url("smb://192.168.9.165/Movies/Sci-Fi").unwrap();
        assert_eq!(parsed.host, "192.168.9.165");
        assert_eq!(parsed.port, 445);
        assert_eq!(parsed.share, "Movies");
        assert_eq!(parsed.base_subpath, "Sci-Fi");

        assert!(validate_smb_url("smb://192.168.9.165").is_err());
        assert!(validate_smb_url("smb://user:pass@192.168.9.165/share").is_err());
        assert!(validate_smb_url("smb://169.254.169.254/share").is_err());
        assert!(validate_smb_url("smb://[::ffff:169.254.169.254]/share").is_err());
        assert!(validate_smb_url("smb://192.168.9.165/share/../etc").is_err());
        assert!(validate_smb_url("http://192.168.9.165/share").is_err());
    }

    #[test]
    fn redact_url_hides_tokens() {
        let redacted = redact_url("http://192.168.9.165:8077/Videos/1/stream?static=true&api_key=SECRET123&X-Plex-Token=PLEXTOK");
        assert!(!redacted.contains("SECRET123"));
        assert!(!redacted.contains("PLEXTOK"));
        assert!(redacted.contains("REDACTED"));

        let stderr = "http://192.168.9.165:8077/stream?api_key=MYKEY999 | X-Emby-Token: EMBYSECRET | Token=\"ABC123\"";
        let clean = redact_text_secrets(stderr);
        assert!(!clean.contains("MYKEY999"));
        assert!(!clean.contains("EMBYSECRET"));
        assert!(!clean.contains("ABC123"));
    }
}
