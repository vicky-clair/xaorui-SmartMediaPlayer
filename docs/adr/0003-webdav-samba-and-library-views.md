# ADR-0003: WebDAV / Samba (SMB) Adapters, Library Sorting & Multi-Layout Views

- **Status**: Accepted
- **Date**: 2026-12-06

## Context

Users frequently host video libraries on NAS devices, Alist/OpenList WebDAV endpoints, or Windows/Linux Samba (SMB2/SMB3) shares without running an Emby/Jellyfin/Plex server. Users also requested richer Library browsing with ascending/descending sorting (by modified time, date added, release date, title, rating, duration) and multiple layout views including a Detailed List view (left thumbnail + right title, duration, codec, size, and timestamps).

## Decision

1. **Isolated `crates/webdav` (`smp-webdav`) Adapter**:
   - Pure-Rust WebDAV client built on `reqwest` (`PROPFIND` Depth:1, `MOVE`, `DELETE`, `GET`).
   - Encodes relative paths as URL-safe Base64 (`external_id`) so deeply nested paths map safely to `/api/v1/media/{server_id}/{external_id}`.
   - Encrypts Basic Auth credentials in SQLite via `SecretVault` (AES-256-GCM) and proxies streams/subtitles with full HTTP 206 Byte-Range and FFmpeg Remux/Transcode support.

2. **Isolated `crates/samba` (`smp-samba`) Adapter**:
   - Validates `smb://host[:port]/share[/subpath]` via strict `validate_smb_url` (blocking cloud metadata IPs, embedded credentials, path traversal, and shell metacharacters).
   - Uses unprivileged Debian `smbclient` (SMB2/SMB3 + NTLMv2) with structured `tokio::process::Command` arguments and ephemeral `0600` authfiles (zero shell expansion, zero passwords in process argv, no `CAP_SYS_ADMIN` mount required).
   - Streams SMB media to browsers via `proxy_direct_stream` (supporting HTTP 206 Range) and exposes an `X-Internal-Token`-protected bridge (`/api/v1/internal/sessions/{id}/raw`) so `smart-media-transcoder` can Remux / VAAPI-transcode SMB files cleanly.

3. **Schema Migration & Unified Sorting / Multi-Layout Library**:
   - Add SQLite migration `0003_add_webdav_samba_server_type.sql` allowing `webdav` and `samba` in `media_servers.server_type`.
   - Extend `MediaItem` with `date_added` and `date_modified`, and `MediaQuery` with `sort_by` and `sort_order`.
   - Provide persisted Library view modes (`grid`, `compact`, `detail`) and sort controls (`date_modified`, `date_added`, `release_date`, `title`, `rating`, `runtime` × `asc`/`desc`) in trilingual UI (`zh`/`en`/`ja`).

## Security & Trade-offs

- **Pros**: Unprivileged Docker execution (no privileged CIFS mounts), zero credential leakage to browsers, unified playback + folder management across Emby, Jellyfin, Plex, WebDAV, and Samba.
- **Trade-offs**: WebDAV and Samba do not provide rich TMDB metadata/posters by default; runtime duration/codec metadata may be unknown until playback or FFprobe inspection, and `smbclient` seeking on arbitrary offsets skips bytes linearly over LAN rather than random-seeking kernel mounts.
