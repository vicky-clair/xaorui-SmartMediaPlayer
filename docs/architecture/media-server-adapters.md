# Media Server Adapters

## Isolation Rules
- `smp-emby` contains only Emby API logic; zero Plex, Jellyfin, WebDAV, or Samba types/endpoints.
- `smp-jellyfin` contains only Jellyfin API logic; zero Emby, Plex, WebDAV, or Samba types/endpoints.
- `smp-plex` contains only Plex API logic; zero Emby, Jellyfin, WebDAV, or Samba types/endpoints.
- `smp-webdav` contains only RFC 4918 WebDAV logic; zero vendor server or SMB logic.
- `smp-samba` contains only SMB2/SMB3 `smbclient` adapter logic; zero HTTP vendor API logic.
- None of the adapters leak raw vendor JSON/XML payloads to the frontend.
- All external item IDs are paired with our internal `server_id` (UUID) as compound internal media references so vendor IDs are never assumed globally unique.

## Emby Adapter (`crates/emby`)
- Supports username/password authentication (`POST /emby/Users/AuthenticateByName`) and API key authentication (`X-Emby-Token`).
- Validates server connectivity via `/emby/System/Info/Public`.
- Lists user views/libraries (`/emby/Users/{userId}/Views`), recursive and non-recursive folder views (`/emby/Users/{userId}/Items`), item details with `MediaSources` and `MediaStreams`.
- Supports metadata updates (`POST /emby/Items/{id}`), authorized item deletion (`DELETE /emby/Items/{id}`), and library refresh (`POST /emby/Library/Refresh`).
- Resolves authenticated direct download/stream URLs (`/emby/Videos/{id}/stream?static=true&MediaSourceId=...`) and subtitle URLs for backend proxying.
- Reports playback lifecycle (`POST /emby/Sessions/Playing`, `/Progress`, `/Stopped`).

## Jellyfin Adapter (`crates/jellyfin`, ADR-0002)
- Supports username/password authentication (`POST /Users/AuthenticateByName`) and API key authentication (`Authorization: MediaBrowser ...` + `X-MediaBrowser-Token`).
- Validates server connectivity via `/System/Info/Public`.
- Lists user views/libraries (`/Users/{userId}/Views`), recursive and folder-hierarchy items (`/Users/{userId}/Items`), and item details with `MediaSources` and `MediaStreams`.
- Supports metadata updates (`POST /Items/{id}`), authorized item deletion (`DELETE /Items/{id}`), and library refresh (`POST /Library/Refresh` or `/Items/{lib}/Refresh`).
- Resolves authenticated direct streams (`/Videos/{id}/stream?static=true&MediaSourceId=...`), subtitle streams (`/Videos/{id}/{sourceId}/Subtitles/{index}/Stream.vtt`), and images (`/Items/{id}/Images/Primary`).
- Reports playback lifecycle (`POST /Sessions/Playing`, `/Progress`, `/Stopped`).

## Plex Adapter (`crates/plex`)
- Uses a persistent application `X-Plex-Client-Identifier`.
- Supports modern Plex PIN authentication (`https://plex.tv/api/v2/pins`) as well as direct `X-Plex-Token` connection for local/LAN servers.
- Validates connectivity via `GET /identity` and `GET /`.
- Lists library sections (`/library/sections`), section items (`/library/sections/{key}/all`), item metadata (`/library/metadata/{ratingKey}`) with full `Media`/`Part`/`Stream` details.
- Resolves direct part stream URLs (`/library/parts/...`) and external subtitle stream URLs for backend proxying.
- Reports playback timeline (`GET /:/timeline?ratingKey=...&state=...&time=...&duration=...`).

## WebDAV Adapter (`crates/webdav`, ADR-0003)
- Pure Rust WebDAV client using `reqwest` (`PROPFIND` Depth 1, `MOVE`, `DELETE`, `GET`) with SSRF validation on every hop.
- Supports HTTP Basic Auth (stored encrypted in SQLite via `SecretVault`) and anonymous/guest endpoints.
- Encodes normalized relative paths as URL-safe Base64 external IDs; discovers sibling external subtitle files (`.vtt`, `.srt`, `.ass`, `.ssa`, `.sub`).
- Supports `date_modified` / `date_added` / `title` / `runtime` / `rating` sorting (`asc`/`desc`), folder browsing, rename (`MOVE`), and delete (`DELETE`).
- Streams directly through `/api/v1/playback/sessions/{id}/stream` (HTTP 206 byte-range) or passes authenticated headers to `smart-media-transcoder` for Remux/Transcode.

## Samba Adapter (`crates/samba`, ADR-0003)
- Unprivileged SMB2/SMB3 adapter using Debian's `smbclient` inside the non-root application container (no `CAP_SYS_ADMIN` mount required).
- Validates `smb://host[:port]/share[/subpath]` via `validate_smb_url` (blocks cloud metadata IPs, path traversal, embedded userinfo, quotes/control characters).
- Passes credentials strictly via ephemeral `0600` temp auth files (`-A`, automatically removed on drop) and never puts passwords in CLI args or logs.
- Streams Direct Play via `smbclient get "<path>" -` with HTTP 206 byte-range slicing and bridges Remux/Transcode & embedded subtitle extraction to `smart-media-transcoder` over `/api/v1/internal/sessions/{id}/raw` authenticated with `X-Internal-Token`.
