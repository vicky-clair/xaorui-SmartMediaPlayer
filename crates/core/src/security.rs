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

    // 剥离 FQDN 末尾点号，防止 `metadata.google.internal.` 绕过（GFR-010）
    let host_lower = host.trim_end_matches('.').to_ascii_lowercase();
    if host_lower == "metadata.google.internal" || host_lower == "metadata" {
        return Err(AppError::SecurityViolation(
            "cloud metadata hostnames are blocked".into(),
        ));
    }

    if let Ok(ip) = host_lower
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

/// 面向用户提交的上游媒体服务器 URL 校验（GFR-010 / ADR-0006 §1）：
/// 在 `validate_server_url` 基础上阻断内部服务主机名（如 `smart-media-transcoder` / `smart-media-player`），
/// 并在生产模式（`allow_loopback == false`）下默认禁止指向回环地址的自 SSRF。
pub fn validate_upstream_server_url(
    raw: &str,
    allow_loopback: bool,
    blocked_internal_hosts: &[&str],
) -> AppResult<Url> {
    let url = validate_server_url(raw)?;
    let host_raw = url
        .host_str()
        .ok_or_else(|| AppError::SecurityViolation("URL must include a hostname".into()))?;
    let host_clean = host_raw
        .trim_end_matches('.')
        .trim_matches(|c| c == '[' || c == ']')
        .to_ascii_lowercase();

    if blocked_internal_hosts
        .iter()
        .any(|h| !h.is_empty() && host_clean == h.trim_end_matches('.').to_ascii_lowercase())
    {
        return Err(AppError::SecurityViolation(
            "internal service hostnames cannot be configured as upstream media servers".into(),
        ));
    }

    if !allow_loopback {
        if host_clean == "localhost" || host_clean == "localhost.localdomain" {
            return Err(AppError::SecurityViolation(
                "loopback addresses are blocked in production (set SMP_ALLOW_LOOPBACK_UPSTREAM=1 to allow)".into(),
            ));
        }
        if let Ok(ip) = host_clean.parse::<IpAddr>() {
            let is_lo = match ip {
                IpAddr::V4(v4) => v4.is_loopback(),
                IpAddr::V6(v6) => {
                    v6.is_loopback()
                        || v6
                            .to_ipv4_mapped()
                            .or_else(|| v6.to_ipv4())
                            .is_some_and(|v4| v4.is_loopback())
                }
            };
            if is_lo {
                return Err(AppError::SecurityViolation(
                    "loopback addresses are blocked in production (set SMP_ALLOW_LOOPBACK_UPSTREAM=1 to allow)".into(),
                ));
            }
        }
    }

    Ok(url)
}

/// 常量时间字符串比较，防范时序侧信道。
pub fn constant_time_eq(a: &str, b: &str) -> bool {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    if ab.len() != bb.len() {
        return false;
    }
    ab.iter()
        .zip(bb.iter())
        .fold(0u8, |acc, (x, y)| acc | (x ^ y))
        == 0
}

/// RFC 2104 标准 HMAC-SHA256，返回小写十六进制摘要（零额外依赖）。
pub fn hmac_sha256_hex(key: &[u8], msg: &[u8]) -> String {
    const BLOCK_SIZE: usize = 64;
    let mut k_block = [0u8; BLOCK_SIZE];
    if key.len() > BLOCK_SIZE {
        let hashed = Sha256::digest(key);
        k_block[..hashed.len()].copy_from_slice(&hashed);
    } else {
        k_block[..key.len()].copy_from_slice(key);
    }

    let mut ipad = [0x36u8; BLOCK_SIZE];
    let mut opad = [0x5cu8; BLOCK_SIZE];
    for i in 0..BLOCK_SIZE {
        ipad[i] ^= k_block[i];
        opad[i] ^= k_block[i];
    }

    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(msg);
    let inner_digest = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_digest);
    let final_digest = outer.finalize();
    final_digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// 判断 IP 是否属于云元数据或未指定地址（不包含 IPv6 链路本地 `fe80::/10`）。
/// 用于 DNS 解析结果严格 fail-all 校验，避免误伤双栈局域网 NAS 返回的 `fe80::` 伴随记录（GFR-011）。
pub fn is_cloud_metadata_or_unspecified_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            let octets = v4.octets();
            // 169.254.0.0/16 (link-local & AWS/GCP/Azure metadata), 100.100.100.200 (Alibaba metadata), 0.0.0.0/8
            (octets[0] == 169 && octets[1] == 254)
                || (octets == [100, 100, 100, 200])
                || octets[0] == 0
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped().or_else(|| v6.to_ipv4()) {
                return is_cloud_metadata_or_unspecified_ip(IpAddr::V4(v4));
            }
            let segs = v6.segments();
            v6.is_unspecified() || (segs[0] == 0xfd00 && segs[1] == 0x0ec2)
        }
    }
}

/// 判断 IP 是否为 IPv6 链路本地地址（`fe80::/10`）。
pub fn is_ipv6_link_local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V6(v6) => (v6.segments()[0] & 0xffc0) == 0xfe80,
        IpAddr::V4(_) => false,
    }
}

/// 综合判断 IP 是否属于被禁用的元数据、未指定或链路本地地址（导出供 `SafeDnsResolver` 与 Samba 预解析复用）。
pub fn is_blocked_metadata_ip(ip: IpAddr) -> bool {
    is_cloud_metadata_or_unspecified_ip(ip) || is_ipv6_link_local(ip)
}

/// 校验服务间共享内部令牌 `SMP_INTERNAL_TOKEN`（GFR-008 / ADR-0006 §4）：
/// 生产默认 Fail-Closed：拒绝缺失、长度 < 16 或命中已知公开占位值；
/// 仅当 `allow_dev == true`（`SMP_ALLOW_DEV_TOKEN=1|true`）时放行开发占位值。
pub fn validate_internal_token(raw: Option<&str>, allow_dev: bool) -> AppResult<String> {
    const PLACEHOLDERS: &[&str] = &[
        "change-me-in-env-file",
        "smp-dev-internal-token",
        "replace-with-strong-random-token",
    ];
    let trimmed = raw.map(str::trim).unwrap_or("");
    let is_placeholder = PLACEHOLDERS.iter().any(|p| trimmed.eq_ignore_ascii_case(p));

    if trimmed.is_empty() || trimmed.len() < 16 || is_placeholder {
        if allow_dev {
            let effective = if trimmed.is_empty() {
                "smp-dev-internal-token".to_string()
            } else {
                trimmed.to_string()
            };
            return Ok(effective);
        }
        return Err(AppError::SecurityViolation(
            "SMP_INTERNAL_TOKEN is missing, too short (<16 chars), or set to a known placeholder; \
             generate a strong token with `openssl rand -hex 32` in .env (or set SMP_ALLOW_DEV_TOKEN=1 for local dev)"
                .into(),
        ));
    }

    Ok(trimmed.to_string())
}

/// 解析并验证后的 Samba (SMB) 连接目标信息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedSmbTarget {
    pub host: String,
    pub port: u16,
    pub share: String,
    pub base_subpath: String,
}

/// 判断 IP 是否为回环地址（含 IPv4-mapped / IPv4-compatible IPv6 形式，如 `::ffff:127.0.0.1`）。
pub fn is_loopback_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback(),
        IpAddr::V6(v6) => {
            v6.is_loopback()
                || v6
                    .to_ipv4_mapped()
                    .map(|v4| v4.is_loopback())
                    .unwrap_or(false)
                || v6.to_ipv4().map(|v4| v4.is_loopback()).unwrap_or(false)
        }
    }
}

/// 严格校验单段文件名白名单（用于 HLS 分片名等路径参数，防 `..` 与 `/` 路径穿越，CQR-002）。
pub fn is_safe_single_filename(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name != "."
        && name != ".."
        && !name.contains("..")
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// 严格校验 Samba 共享地址（格式：smb://host[:port]/share[/subpath]）。
/// 禁止云元数据地址、内嵌账号密码、路径穿越、`;` 命令注入字符及非法控制字符。
pub fn validate_smb_url(raw: &str) -> AppResult<ParsedSmbTarget> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.contains('\0')
        || trimmed.contains('\r')
        || trimmed.contains('\n')
        || trimmed.contains(';')
    {
        return Err(AppError::SecurityViolation(
            "SMB URL contains invalid control or command delimiter characters".into(),
        ));
    }
    if let Some(after_scheme) = trimmed.strip_prefix("smb://") {
        if let Some((_, raw_path)) = after_scheme.split_once('/') {
            let decoded_raw = percent_decode_path(raw_path)?;
            if decoded_raw
                .split(['/', '\\'])
                .any(|seg| seg == "." || seg == ".." || seg.contains('"') || seg.contains(';'))
            {
                return Err(AppError::SecurityViolation(
                    "SMB URL path contains forbidden traversal, quote, or delimiter characters"
                        .into(),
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
    let host_lower = host.trim_end_matches('.').to_ascii_lowercase();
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

    if share == "."
        || share == ".."
        || share.contains('\\')
        || share.contains('"')
        || share.contains(';')
    {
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
    // 兜底屏蔽头值形式（使用递进游标 + 大小写不敏感匹配，确保同一文本内多个同类认证头均被脱敏，GFR-010）
    for header_prefix in [
        "authorization:",
        "x-emby-token:",
        "x-mediabrowser-token:",
        "x-plex-token:",
        "x-internal-token:",
        "x-bridge-token:",
        "x-admin-token:",
        "cookie:",
        "set-cookie:",
    ] {
        let mut cursor = 0usize;
        while cursor < out.len() {
            let lower_tail = out[cursor..].to_ascii_lowercase();
            let Some(rel_pos) = lower_tail.find(header_prefix) else {
                break;
            };
            let val_start = cursor + rel_pos + header_prefix.len();
            let rest = &out[val_start..];
            let end_rel = rest.find(['\r', '\n', '|']).unwrap_or(rest.len());
            out.replace_range(val_start..val_start + end_rel, " REDACTED");
            cursor = val_start + " REDACTED".len();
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
        assert!(validate_server_url("http://metadata.google.internal./computeMetadata").is_err());
        assert!(validate_server_url("http://metadata./latest").is_err());
        assert!(validate_server_url("file:///etc/passwd").is_err());
        assert!(validate_server_url("http://user:pass@192.168.1.2:8096").is_err());

        // 生产模式拦截回环与内部容器自 SSRF
        let blocked = ["smart-media-transcoder", "smart-media-player"];
        assert!(validate_upstream_server_url("http://127.0.0.1:8080", false, &blocked).is_err());
        assert!(
            validate_upstream_server_url("http://[::ffff:127.0.0.1]:8080", false, &blocked)
                .is_err()
        );
        assert!(validate_upstream_server_url("http://localhost:8080", false, &blocked).is_err());
        assert!(validate_upstream_server_url(
            "http://smart-media-transcoder:8081",
            false,
            &blocked
        )
        .is_err());
        assert!(validate_upstream_server_url("http://127.0.0.1:8096", true, &blocked).is_ok());
        assert!(validate_upstream_server_url("http://192.168.9.100:8096", false, &blocked).is_ok());
    }

    #[test]
    fn redact_text_secrets_masks_multiple_occurrences_and_jellyfin_admin_headers() {
        let sample = "req1 Authorization: Basic secret1\nreq2 AUTHORIZATION: Bearer secret2\nX-MediaBrowser-Token: jf-tok-123\nx-admin-token: adm-456\nX-Emby-Token: e1 | X-Emby-Token: e2";
        let masked = redact_text_secrets(sample);
        assert!(!masked.contains("secret1"));
        assert!(!masked.contains("secret2"));
        assert!(!masked.contains("jf-tok-123"));
        assert!(!masked.contains("adm-456"));
        assert!(!masked.contains("e1"));
        assert!(!masked.contains("e2"));
        assert_eq!(masked.matches("REDACTED").count(), 6);
    }

    #[test]
    fn hmac_sha256_matches_rfc4231_vector_1() {
        // RFC 4231 Test Case 1: key = 0x0b * 20, data = "Hi There"
        let key = [0x0bu8; 20];
        let mac = hmac_sha256_hex(&key, b"Hi There");
        assert_eq!(
            mac,
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
        );
    }

    #[test]
    fn validate_internal_token_enforces_fail_closed_and_placeholders() {
        assert!(validate_internal_token(None, false).is_err());
        assert!(validate_internal_token(Some("   "), false).is_err());
        assert!(validate_internal_token(Some("short-15-chars!"), false).is_err());
        assert!(validate_internal_token(Some("change-me-in-env-file"), false).is_err());
        assert!(validate_internal_token(Some("SMP-DEV-INTERNAL-TOKEN"), false).is_err());
        assert!(validate_internal_token(Some("replace-with-strong-random-token"), false).is_err());

        // 开发逃生阀放行空值与占位值
        assert_eq!(
            validate_internal_token(None, true).unwrap(),
            "smp-dev-internal-token"
        );
        assert_eq!(
            validate_internal_token(Some("replace-with-strong-random-token"), true).unwrap(),
            "replace-with-strong-random-token"
        );

        // 合法 32 字符随机令牌通过并自动 trim
        assert_eq!(
            validate_internal_token(Some("  0123456789abcdef0123456789abcdef  "), false).unwrap(),
            "0123456789abcdef0123456789abcdef"
        );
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
        assert!(validate_smb_url("smb://metadata.google.internal./share").is_err());
        assert!(validate_smb_url("smb://192.168.9.165/share/x;!id").is_err());
        assert!(validate_smb_url("http://192.168.9.165/share").is_err());

        // CQR-002: HLS 单段文件名白名单
        assert!(is_safe_single_filename("index.m3u8"));
        assert!(is_safe_single_filename("seg_0001.m4s"));
        assert!(!is_safe_single_filename("../../../jobs"));
        assert!(!is_safe_single_filename(".."));
        assert!(!is_safe_single_filename("a/b.ts"));
    }

    #[test]
    fn redact_url_hides_tokens() {
        let redacted = redact_url("http://192.168.9.165:8077/Videos/1/stream?static=true&api_key=SECRET123&X-Plex-Token=PLEXTOK");
        assert!(!redacted.contains("SECRET123"));
        assert!(!redacted.contains("PLEXTOK"));
        assert!(redacted.contains("REDACTED"));

        let stderr = "http://192.168.9.165:8077/stream?api_key=MYKEY999 | X-Emby-Token: EMBYSECRET | Cookie: smp_admin_session=123.deadbeef | Token=\"ABC123\"";
        let clean = redact_text_secrets(stderr);
        assert!(!clean.contains("MYKEY999"));
        assert!(!clean.contains("EMBYSECRET"));
        assert!(!clean.contains("deadbeef"));
        assert!(!clean.contains("ABC123"));
    }
}
