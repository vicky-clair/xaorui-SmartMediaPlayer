//! SmartMediaPlayer 核心领域层（smp-core）：
//! 汇总厂商无关领域模型、统一错误码、AES-256-GCM 凭据密文保险箱与 SSRF URL/SMB 安全校验。

pub mod error;
pub mod models;
pub mod security;

pub use error::{AppError, AppResult, ErrorResponse};
pub use models::*;
pub use security::{
    redact_text_secrets, redact_url, validate_server_url, validate_smb_url, ParsedSmbTarget,
    SecretVault,
};
