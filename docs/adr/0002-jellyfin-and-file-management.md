# ADR-0002: Jellyfin Adapter & Dual-Mode Media File Management

- **Status**: Accepted (User Approved)
- **Date**: 2026-12-06
- **Supersedes / Amends**: `AGENTS.md` §1, §2, §3.3 (read-only media restriction) and §7 (Emby/Plex only)

## Context

The initial architecture (`ADR-0001`) scoped SmartMediaPlayer to Emby and Plex with read-only media access. The user explicitly requested:

1. First-class support for **Jellyfin** media servers alongside Emby and Plex.
2. A **File Management** capability to browse media libraries in a folder hierarchy and perform edit/rename/move/delete operations, with explicit double-confirmation permanent deletion for local files.

## Decision

1. **Isolated Jellyfin Adapter (`crates/jellyfin` / `smp-jellyfin`)**:
   - Add `MediaServerType::Jellyfin` (`"jellyfin"`) and SQLite migration `0002_add_jellyfin_server_type.sql`.
   - Implement Jellyfin REST API (v10.8–10.10+) in a dedicated crate isolated from `smp-emby` and `smp-plex`, using `Authorization: MediaBrowser ...` and root-relative endpoints (`/System/Info/Public`, `/Users/AuthenticateByName`, `/Users/{uid}/Views`, `/Users/{uid}/Items`, `/Videos/{id}/stream`, etc.).
   - Reuse the existing encrypted SQLite credential vault, playback decision engine, and internal transcoder pipeline.

2. **Dual-Mode Media File Management**:
   - **Mode A — Server Library Folder View & API Management**:
     - Extend `MediaServerAdapter` with `folder_mode` non-recursive browsing, `update_media_item` (title/overview/year/genres), `delete_media_item` (authorized upstream deletion), and `refresh_library`.
     - Works over HTTP without requiring host filesystem mounts and keeps Emby/Jellyfin/Plex databases synchronized.
   - **Mode B — Optional Jailed Local Media File Manager (`/api/v1/files/*`)**:
     - Activated only for explicitly configured root directories (`SMP_MEDIA_ROOTS`, default `/app/media` mapped from `./media` in Docker Compose).
     - Enforces strict path-jail security: rejects absolute paths, `..`, backslashes, null bytes, and symlink escapes via canonical path prefix verification; forbids deleting or renaming configured root directories.
     - Supports folder listing, `mkdir`, `rename`, `move`, direct Range-capable media playback preview, and permanent deletion gated by an explicit `confirm: true` API flag and UI double-confirmation modal.

## Security & Trade-offs

- **Pros**: Unified playback + folder organization across Emby, Jellyfin, Plex, and optional mounted media folders without exposing the host root filesystem or vendor tokens to the browser.
- **Risks & Mitigations**:
  - Permanent deletion is irreversible → mitigated via strict UI double-confirmation dialog displaying the exact path, mandatory `confirm: true` request field, root-deletion lock, and server-side permission enforcement for API deletes.
  - Never mount `/` into Docker containers; only explicit media roots under `SMP_MEDIA_ROOTS` are accessible.
