//! 受限路径沙箱本地媒体文件管理器（ADR-0002）。
//! 仅允许访问环境变量 SMP_MEDIA_ROOTS 显式配置的媒体根目录，严格拦截路径穿越、符号链接逃逸与根目录删除。

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use smp_core::{AppError, AppResult};
use std::path::{Component, Path, PathBuf};
use tracing::info;

#[derive(Debug, Clone, Serialize)]
pub struct MediaRootInfo {
    pub id: String,
    pub name: String,
    pub exists: bool,
    pub writable: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileEntryKind {
    Folder,
    Video,
    Audio,
    Subtitle,
    Image,
    Other,
}

#[derive(Debug, Clone, Serialize)]
pub struct FileEntryInfo {
    pub name: String,
    pub rel_path: String,
    pub is_dir: bool,
    pub size_bytes: u64,
    pub modified_at: Option<DateTime<Utc>>,
    pub kind: FileEntryKind,
    pub extension: Option<String>,
    pub stream_url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FileListResponse {
    pub root_id: String,
    pub root_name: String,
    pub current_path: String,
    pub parent_path: Option<String>,
    pub entries: Vec<FileEntryInfo>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct MkdirRequest {
    pub root_id: String,
    #[serde(default)]
    pub parent_path: String,
    pub name: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RenameRequest {
    pub root_id: String,
    pub path: String,
    pub new_name: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct MoveRequest {
    pub root_id: String,
    pub path: String,
    #[serde(default)]
    pub target_dir: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DeleteEntryRequest {
    pub root_id: String,
    pub path: String,
    #[serde(default)]
    pub confirm: bool,
}

#[derive(Debug, Clone)]
struct RootConfig {
    id: String,
    name: String,
    path: PathBuf,
}

/// 严格沙箱隔离的本地媒体目录管理器。
/// 禁止路径穿越（..）、绝对路径、反斜杠、符号链接逃逸，并禁止删除或重命名配置的根目录本身。
#[derive(Clone)]
pub struct FileManager {
    roots: Vec<RootConfig>,
}

impl FileManager {
    pub fn from_paths(paths: Vec<PathBuf>) -> Self {
        let mut roots = Vec::new();
        for (idx, p) in paths.into_iter().enumerate() {
            if p.as_os_str().is_empty() {
                continue;
            }
            let base_name = p
                .file_name()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("media")
                .to_string();
            let slug: String = base_name
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                        c.to_ascii_lowercase()
                    } else {
                        '-'
                    }
                })
                .collect();
            let id = if idx == 0 && !slug.is_empty() {
                slug
            } else {
                format!(
                    "{}-{}",
                    if slug.is_empty() { "root" } else { &slug },
                    idx + 1
                )
            };
            roots.push(RootConfig {
                id,
                name: base_name,
                path: p,
            });
        }
        Self { roots }
    }

    pub fn from_env() -> Self {
        let raw = std::env::var("SMP_MEDIA_ROOTS").unwrap_or_else(|_| "/app/media".to_string());
        let paths: Vec<PathBuf> = raw
            .split(',')
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .collect();
        Self::from_paths(paths)
    }

    pub fn list_roots(&self) -> Vec<MediaRootInfo> {
        self.roots
            .iter()
            .map(|r| {
                let exists = r.path.is_dir();
                let writable = exists
                    && std::fs::metadata(&r.path)
                        .map(|m| !m.permissions().readonly())
                        .unwrap_or(false);
                MediaRootInfo {
                    id: r.id.clone(),
                    name: r.name.clone(),
                    exists,
                    writable,
                }
            })
            .collect()
    }

    fn find_root(&self, root_id: &str) -> AppResult<&RootConfig> {
        self.roots
            .iter()
            .find(|r| r.id == root_id)
            .ok_or_else(|| AppError::NotFound(format!("media root '{root_id}' not found")))
    }

    fn canonical_root(root: &RootConfig) -> AppResult<PathBuf> {
        if !root.path.is_dir() {
            return Err(AppError::NotFound(format!(
                "media root '{}' is not mounted or does not exist",
                root.name
            )));
        }
        std::fs::canonicalize(&root.path)
            .map_err(|e| AppError::Storage(format!("failed to resolve media root: {e}")))
    }

    fn normalize_rel_path(raw: &str) -> AppResult<PathBuf> {
        if raw.contains('\0') || raw.contains('\\') {
            return Err(AppError::BadRequest("invalid characters in path".into()));
        }
        let trimmed = raw.trim().trim_matches('/');
        if trimmed.is_empty() {
            return Ok(PathBuf::new());
        }
        let mut clean = PathBuf::new();
        for comp in Path::new(trimmed).components() {
            match comp {
                Component::Normal(seg) => {
                    let s = seg.to_string_lossy();
                    if s.is_empty() || s == "." || s == ".." {
                        return Err(AppError::BadRequest("invalid path component".into()));
                    }
                    clean.push(seg);
                }
                Component::CurDir => {}
                Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                    return Err(AppError::BadRequest(
                        "path traversal or absolute paths are forbidden".into(),
                    ));
                }
            }
        }
        Ok(clean)
    }

    fn validate_single_name(name: &str) -> AppResult<String> {
        let trimmed = name.trim();
        if trimmed.is_empty() || trimmed.len() > 200 {
            return Err(AppError::BadRequest("invalid file or folder name".into()));
        }
        if trimmed == "."
            || trimmed == ".."
            || trimmed.contains('/')
            || trimmed.contains('\\')
            || trimmed.contains('\0')
        {
            return Err(AppError::BadRequest(
                "name must not contain path separators or traversal segments".into(),
            ));
        }
        Ok(trimmed.to_string())
    }

    /// Resolves an existing path inside the jailed root and guarantees no symlink escape.
    pub fn resolve_existing(&self, root_id: &str, rel_path: &str) -> AppResult<(PathBuf, String)> {
        let root = self.find_root(root_id)?;
        let canon_root = Self::canonical_root(root)?;
        let rel = Self::normalize_rel_path(rel_path)?;
        let joined = canon_root.join(&rel);
        let canon_target = std::fs::canonicalize(&joined)
            .map_err(|_| AppError::NotFound("requested path does not exist".into()))?;
        if !canon_target.starts_with(&canon_root) {
            return Err(AppError::BadRequest(
                "access denied: target escapes configured media root".into(),
            ));
        }
        let normalized_str = rel.to_string_lossy().replace('\\', "/");
        Ok((canon_target, normalized_str))
    }

    pub async fn list_dir(&self, root_id: &str, rel_path: &str) -> AppResult<FileListResponse> {
        let root = self.find_root(root_id)?;
        let (target_dir, current_path) = self.resolve_existing(root_id, rel_path)?;
        if !target_dir.is_dir() {
            return Err(AppError::BadRequest(
                "target path is not a directory".into(),
            ));
        }

        let parent_path = if current_path.is_empty() {
            None
        } else {
            let p = Path::new(&current_path)
                .parent()
                .map(|x| x.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default();
            Some(p)
        };

        let mut rd = tokio::fs::read_dir(&target_dir)
            .await
            .map_err(|e| AppError::Storage(format!("failed to read directory: {e}")))?;
        let mut entries = Vec::new();
        while let Some(ent) = rd
            .next_entry()
            .await
            .map_err(|e| AppError::Storage(format!("failed reading directory entry: {e}")))?
        {
            let name = ent.file_name().to_string_lossy().to_string();
            // Hide dot-prefixed system files such as .DS_Store
            if name.starts_with('.') {
                continue;
            }
            let Ok(meta) = ent.metadata().await else {
                continue;
            };
            let is_dir = meta.is_dir();
            let entry_rel = if current_path.is_empty() {
                name.clone()
            } else {
                format!("{current_path}/{name}")
            };
            let ext = if is_dir {
                None
            } else {
                Path::new(&name)
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.to_ascii_lowercase())
            };
            let kind = classify_entry(is_dir, ext.as_deref());
            let stream_url = if !is_dir {
                Some(format!(
                    "/api/v1/files/stream?root_id={}&path={}",
                    url_encode(&root.id),
                    url_encode(&entry_rel)
                ))
            } else {
                None
            };
            let modified_at = meta.modified().ok().map(DateTime::<Utc>::from);

            entries.push(FileEntryInfo {
                name,
                rel_path: entry_rel,
                is_dir,
                size_bytes: if is_dir { 0 } else { meta.len() },
                modified_at,
                kind,
                extension: ext,
                stream_url,
            });
        }

        entries.sort_by(|a, b| {
            b.is_dir
                .cmp(&a.is_dir)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });

        Ok(FileListResponse {
            root_id: root.id.clone(),
            root_name: root.name.clone(),
            current_path,
            parent_path,
            entries,
        })
    }

    /// 在受限媒体根目录的当前文件夹下按多关键词递归搜索文件与子目录（BFS，最多 5 层 / 400 条命中）。
    pub async fn search_dir(
        &self,
        root_id: &str,
        rel_path: &str,
        search: &str,
    ) -> AppResult<FileListResponse> {
        let root = self.find_root(root_id)?;
        let (target_dir, current_path) = self.resolve_existing(root_id, rel_path)?;
        if !target_dir.is_dir() {
            return Err(AppError::BadRequest(
                "target path is not a directory".into(),
            ));
        }
        let tokens: Vec<String> = search
            .split_whitespace()
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
        if tokens.is_empty() {
            return self.list_dir(root_id, rel_path).await;
        }

        let parent_path = if current_path.is_empty() {
            None
        } else {
            let p = Path::new(&current_path)
                .parent()
                .map(|x| x.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default();
            Some(p)
        };

        let mut entries = Vec::new();
        let mut queue: Vec<(PathBuf, String, usize)> = vec![(target_dir, current_path.clone(), 0)];
        let max_depth = 5usize;
        let max_results = 400usize;
        let mut dirs_scanned = 0usize;

        while let Some((dir_abs, dir_rel, depth)) = queue.pop() {
            if entries.len() >= max_results || dirs_scanned >= 500 {
                break;
            }
            dirs_scanned += 1;
            let Ok(mut rd) = tokio::fs::read_dir(&dir_abs).await else {
                continue;
            };
            while let Ok(Some(ent)) = rd.next_entry().await {
                let name = ent.file_name().to_string_lossy().to_string();
                if name.starts_with('.') {
                    continue;
                }
                let Ok(meta) = ent.metadata().await else {
                    continue;
                };
                let is_dir = meta.is_dir();
                let entry_rel = if dir_rel.is_empty() {
                    name.clone()
                } else {
                    format!("{dir_rel}/{name}")
                };

                let hay_name = name.to_lowercase();
                let hay_path = entry_rel.to_lowercase();
                let matched = tokens
                    .iter()
                    .all(|tok| hay_name.contains(tok) || hay_path.contains(tok));

                if matched {
                    let ext = if is_dir {
                        None
                    } else {
                        Path::new(&name)
                            .extension()
                            .and_then(|e| e.to_str())
                            .map(|e| e.to_ascii_lowercase())
                    };
                    let kind = classify_entry(is_dir, ext.as_deref());
                    let stream_url = if !is_dir {
                        Some(format!(
                            "/api/v1/files/stream?root_id={}&path={}",
                            url_encode(&root.id),
                            url_encode(&entry_rel)
                        ))
                    } else {
                        None
                    };
                    let modified_at = meta.modified().ok().map(DateTime::<Utc>::from);
                    entries.push(FileEntryInfo {
                        name,
                        rel_path: entry_rel.clone(),
                        is_dir,
                        size_bytes: if is_dir { 0 } else { meta.len() },
                        modified_at,
                        kind,
                        extension: ext,
                        stream_url,
                    });
                    if entries.len() >= max_results {
                        break;
                    }
                }

                if is_dir && depth < max_depth {
                    queue.push((ent.path(), entry_rel, depth + 1));
                }
            }
        }

        entries.sort_by(|a, b| {
            b.is_dir
                .cmp(&a.is_dir)
                .then_with(|| a.rel_path.to_lowercase().cmp(&b.rel_path.to_lowercase()))
        });

        Ok(FileListResponse {
            root_id: root.id.clone(),
            root_name: root.name.clone(),
            current_path,
            parent_path,
            entries,
        })
    }

    pub async fn mkdir(&self, req: &MkdirRequest) -> AppResult<FileEntryInfo> {
        let name = Self::validate_single_name(&req.name)?;
        let (parent_abs, parent_rel) = self.resolve_existing(&req.root_id, &req.parent_path)?;
        if !parent_abs.is_dir() {
            return Err(AppError::BadRequest(
                "parent path is not a directory".into(),
            ));
        }
        let target = parent_abs.join(&name);
        if target.exists() {
            return Err(AppError::BadRequest(format!(
                "folder or file '{name}' already exists"
            )));
        }
        tokio::fs::create_dir(&target)
            .await
            .map_err(|e| AppError::Storage(format!("failed to create directory: {e}")))?;

        let rel_path = if parent_rel.is_empty() {
            name.clone()
        } else {
            format!("{parent_rel}/{name}")
        };
        info!(root_id = %req.root_id, rel_path = %rel_path, "Created media directory");
        Ok(FileEntryInfo {
            name,
            rel_path,
            is_dir: true,
            size_bytes: 0,
            modified_at: Some(Utc::now()),
            kind: FileEntryKind::Folder,
            extension: None,
            stream_url: None,
        })
    }

    pub async fn rename(&self, req: &RenameRequest) -> AppResult<FileEntryInfo> {
        let new_name = Self::validate_single_name(&req.new_name)?;
        let (src_abs, src_rel) = self.resolve_existing(&req.root_id, &req.path)?;
        if src_rel.is_empty() {
            return Err(AppError::BadRequest(
                "cannot rename configured media root".into(),
            ));
        }
        let parent_abs = src_abs
            .parent()
            .ok_or_else(|| AppError::BadRequest("invalid source path".into()))?;
        let dst_abs = parent_abs.join(&new_name);
        if dst_abs.exists() {
            return Err(AppError::BadRequest(format!(
                "destination '{new_name}' already exists"
            )));
        }
        tokio::fs::rename(&src_abs, &dst_abs)
            .await
            .map_err(|e| AppError::Storage(format!("failed to rename entry: {e}")))?;

        let meta = tokio::fs::metadata(&dst_abs)
            .await
            .map_err(|e| AppError::Storage(e.to_string()))?;
        let is_dir = meta.is_dir();
        let parent_rel = Path::new(&src_rel)
            .parent()
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        let new_rel = if parent_rel.is_empty() {
            new_name.clone()
        } else {
            format!("{parent_rel}/{new_name}")
        };
        let ext = if is_dir {
            None
        } else {
            Path::new(&new_name)
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_lowercase())
        };
        let kind = classify_entry(is_dir, ext.as_deref());
        let stream_url = if !is_dir {
            Some(format!(
                "/api/v1/files/stream?root_id={}&path={}",
                url_encode(&req.root_id),
                url_encode(&new_rel)
            ))
        } else {
            None
        };
        info!(root_id = %req.root_id, from = %src_rel, to = %new_rel, "Renamed media entry");
        Ok(FileEntryInfo {
            name: new_name,
            rel_path: new_rel,
            is_dir,
            size_bytes: if is_dir { 0 } else { meta.len() },
            modified_at: meta.modified().ok().map(DateTime::<Utc>::from),
            kind,
            extension: ext,
            stream_url,
        })
    }

    pub async fn move_entry(&self, req: &MoveRequest) -> AppResult<FileEntryInfo> {
        let (src_abs, src_rel) = self.resolve_existing(&req.root_id, &req.path)?;
        if src_rel.is_empty() {
            return Err(AppError::BadRequest(
                "cannot move configured media root".into(),
            ));
        }
        let (dst_dir_abs, dst_dir_rel) = self.resolve_existing(&req.root_id, &req.target_dir)?;
        if !dst_dir_abs.is_dir() {
            return Err(AppError::BadRequest("target_dir is not a directory".into()));
        }
        if dst_dir_abs == src_abs || dst_dir_abs.starts_with(&src_abs) {
            return Err(AppError::BadRequest(
                "cannot move a folder into itself or its descendant".into(),
            ));
        }

        let name = src_abs
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| AppError::BadRequest("invalid source file name".into()))?
            .to_string();
        let dst_abs = dst_dir_abs.join(&name);
        if dst_abs.exists() {
            return Err(AppError::BadRequest(format!(
                "an item named '{name}' already exists in target folder"
            )));
        }

        tokio::fs::rename(&src_abs, &dst_abs)
            .await
            .map_err(|e| AppError::Storage(format!("failed to move entry: {e}")))?;

        let meta = tokio::fs::metadata(&dst_abs)
            .await
            .map_err(|e| AppError::Storage(e.to_string()))?;
        let is_dir = meta.is_dir();
        let new_rel = if dst_dir_rel.is_empty() {
            name.clone()
        } else {
            format!("{dst_dir_rel}/{name}")
        };
        let ext = if is_dir {
            None
        } else {
            Path::new(&name)
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_lowercase())
        };
        let kind = classify_entry(is_dir, ext.as_deref());
        let stream_url = if !is_dir {
            Some(format!(
                "/api/v1/files/stream?root_id={}&path={}",
                url_encode(&req.root_id),
                url_encode(&new_rel)
            ))
        } else {
            None
        };
        info!(root_id = %req.root_id, from = %src_rel, to = %new_rel, "Moved media entry");
        Ok(FileEntryInfo {
            name,
            rel_path: new_rel,
            is_dir,
            size_bytes: if is_dir { 0 } else { meta.len() },
            modified_at: meta.modified().ok().map(DateTime::<Utc>::from),
            kind,
            extension: ext,
            stream_url,
        })
    }

    pub async fn delete_entry(&self, req: &DeleteEntryRequest) -> AppResult<()> {
        if !req.confirm {
            return Err(AppError::BadRequest(
                "permanent deletion requires confirm=true".into(),
            ));
        }
        let (target_abs, target_rel) = self.resolve_existing(&req.root_id, &req.path)?;
        if target_rel.is_empty() {
            return Err(AppError::BadRequest(
                "cannot delete configured media root directory".into(),
            ));
        }

        let meta = tokio::fs::symlink_metadata(&target_abs)
            .await
            .map_err(|e| AppError::Storage(format!("failed to inspect entry: {e}")))?;
        if meta.is_dir() {
            tokio::fs::remove_dir_all(&target_abs)
                .await
                .map_err(|e| AppError::Storage(format!("failed to delete folder: {e}")))?;
        } else {
            tokio::fs::remove_file(&target_abs)
                .await
                .map_err(|e| AppError::Storage(format!("failed to delete file: {e}")))?;
        }
        info!(root_id = %req.root_id, rel_path = %target_rel, "Permanently deleted media entry");
        Ok(())
    }
}

pub fn classify_entry(is_dir: bool, ext: Option<&str>) -> FileEntryKind {
    if is_dir {
        return FileEntryKind::Folder;
    }
    match ext.unwrap_or("") {
        "mp4" | "mkv" | "webm" | "mov" | "avi" | "m4v" | "ts" | "m2ts" | "mts" | "flv" | "f4v"
        | "wmv" | "asf" | "rm" | "rmvb" | "mpg" | "mpeg" | "vob" | "ogv" | "3gp" | "divx" => {
            FileEntryKind::Video
        }
        "mp3" | "flac" | "aac" | "m4a" | "ogg" | "opus" | "wav" | "ac3" | "dts" => {
            FileEntryKind::Audio
        }
        "srt" | "vtt" | "ass" | "ssa" | "sub" | "idx" | "sup" => FileEntryKind::Subtitle,
        "jpg" | "jpeg" | "png" | "webp" | "gif" | "avif" => FileEntryKind::Image,
        _ => FileEntryKind::Other,
    }
}

pub fn content_type_for_path(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("mp4") | Some("m4v") => "video/mp4",
        Some("webm") => "video/webm",
        Some("mkv") => "video/x-matroska",
        Some("mov") => "video/quicktime",
        Some("avi") | Some("divx") => "video/x-msvideo",
        Some("ts") | Some("m2ts") | Some("mts") => "video/mp2t",
        Some("flv") | Some("f4v") => "video/x-flv",
        Some("wmv") | Some("asf") => "video/x-ms-wmv",
        Some("rm") | Some("rmvb") => "application/vnd.rn-realmedia",
        Some("mpg") | Some("mpeg") | Some("vob") => "video/mpeg",
        Some("ogv") => "video/ogg",
        Some("3gp") => "video/3gpp",
        Some("mp3") => "audio/mpeg",
        Some("flac") => "audio/flac",
        Some("aac") | Some("m4a") => "audio/mp4",
        Some("ogg") | Some("opus") => "audio/ogg",
        Some("wav") => "audio/wav",
        Some("vtt") => "text/vtt; charset=utf-8",
        Some("srt") | Some("ass") | Some("ssa") => "text/plain; charset=utf-8",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("png") => "image/png",
        Some("webp") => "image/webp",
        _ => "application/octet-stream",
    }
}

fn url_encode(input: &str) -> String {
    url::form_urlencoded::byte_serialize(input.as_bytes()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn jailed_file_manager_crud_and_security() {
        let tmp = std::env::temp_dir().join(format!("smp-fm-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let fm = FileManager::from_paths(vec![tmp.clone()]);
        let roots = fm.list_roots();
        assert_eq!(roots.len(), 1);
        assert!(roots[0].exists);
        let root_id = roots[0].id.clone();

        // Reject traversal & absolute paths
        assert!(fm.resolve_existing(&root_id, "../etc/passwd").is_err());
        assert!(fm.resolve_existing(&root_id, "/etc/passwd").is_err());
        assert!(fm.resolve_existing(&root_id, "a\\b").is_err());

        // Mkdir
        let sub = fm
            .mkdir(&MkdirRequest {
                root_id: root_id.clone(),
                parent_path: "".into(),
                name: "Movies".into(),
            })
            .await
            .unwrap();
        assert_eq!(sub.rel_path, "Movies");

        // Create a file & rename & move
        let sample_file = tmp.join("Movies").join("clip.mp4");
        tokio::fs::write(&sample_file, b"demo-video").await.unwrap();

        let renamed = fm
            .rename(&RenameRequest {
                root_id: root_id.clone(),
                path: "Movies/clip.mp4".into(),
                new_name: "demo.mp4".into(),
            })
            .await
            .unwrap();
        assert_eq!(renamed.rel_path, "Movies/demo.mp4");
        assert_eq!(renamed.kind, FileEntryKind::Video);

        fm.mkdir(&MkdirRequest {
            root_id: root_id.clone(),
            parent_path: "".into(),
            name: "Archive".into(),
        })
        .await
        .unwrap();

        let moved = fm
            .move_entry(&MoveRequest {
                root_id: root_id.clone(),
                path: "Movies/demo.mp4".into(),
                target_dir: "Archive".into(),
            })
            .await
            .unwrap();
        assert_eq!(moved.rel_path, "Archive/demo.mp4");

        // Refuse moving folder into itself
        assert!(fm
            .move_entry(&MoveRequest {
                root_id: root_id.clone(),
                path: "Archive".into(),
                target_dir: "Archive".into(),
            })
            .await
            .is_err());

        // Refuse delete without confirm=true
        assert!(fm
            .delete_entry(&DeleteEntryRequest {
                root_id: root_id.clone(),
                path: "Archive/demo.mp4".into(),
                confirm: false,
            })
            .await
            .is_err());

        // Refuse deleting root itself
        assert!(fm
            .delete_entry(&DeleteEntryRequest {
                root_id: root_id.clone(),
                path: "".into(),
                confirm: true,
            })
            .await
            .is_err());

        // Confirmed delete works
        fm.delete_entry(&DeleteEntryRequest {
            root_id: root_id.clone(),
            path: "Archive/demo.mp4".into(),
            confirm: true,
        })
        .await
        .unwrap();
        assert!(!tmp.join("Archive").join("demo.mp4").exists());

        // Recursive multi-keyword search works across subdirectories
        std::fs::create_dir_all(tmp.join("1982直播").join("sub")).unwrap();
        std::fs::write(tmp.join("1982直播").join("sub").join("团队招新.mp4"), b"x").unwrap();
        let res = fm.search_dir(&root_id, "", "1982 招新").await.unwrap();
        assert_eq!(res.entries.len(), 1);
        assert_eq!(res.entries[0].rel_path, "1982直播/sub/团队招新.mp4");

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
