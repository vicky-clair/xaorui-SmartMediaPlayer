# ADR-0001: Initial Modular Monolith + Internal Transcoder Architecture

- **Status**: Accepted
- **Date**: 2026-12-06

## Context
SmartMediaPlayer must support Emby and Plex servers, prioritize Direct Play, support Remux and hardware-accelerated Transcode with software fallback, keep server credentials isolated from the browser, and run via Docker Compose with two containers (`smart-media-player` and `smart-media-transcoder`).

## Decision
1. Organize Rust code as a Cargo workspace with strict crate boundaries (`smp-core`, `smp-adapters`, `smp-emby`, `smp-plex`, `smp-playback`, `smp-hardware`, `smp-storage`, `smp-transcoder`, `smp-server`).
2. Serve the React/TypeScript/Shaka Player SPA directly from `smart-media-player` (Axum) so only one container port is exposed on the LAN.
3. Isolate FFmpeg, FFprobe, `/dev/dri` hardware access, and ephemeral HLS segments inside `smart-media-transcoder` on an internal-only Docker bridge network authenticated with a shared secret header.
4. Proxy all media streams, artwork, and subtitles through `smart-media-player` so vendor credentials never reach the browser.
5. Encrypt stored Emby/Plex credentials in SQLite with AES-256-GCM using a persistent master key in `./config/secret.key` (or `SMP_MASTER_KEY`).

## Consequences
- Clean separation of concerns and easy unit/integration testing with mock servers.
- Zero vendor credential leakage to clients.
- Hardware acceleration driver upgrades stay isolated inside the transcoder image.
