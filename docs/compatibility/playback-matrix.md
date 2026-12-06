# Playback Compatibility Test Matrix

Verified on `192.168.9.165` (Debian 13 / Intel Celeron N5095A JasperLake UHD Graphics `/dev/dri/renderD128` / Docker Compose).

| Container | Video Codec | Audio Codec | Subtitle Format | Resolution | Client Profile | Selected Method | Expected Result | Actual Result |
|-----------|-------------|-------------|-----------------|------------|----------------|-----------------|-----------------|---------------|
| MP4 | H.264 (AVC) | AAC | External SRT -> WebVTT | 720p | Edge / Chrome (H.264 HW) | `direct_play` | Native `<video>` 206 Range + sidecar WebVTT | **PASS** (HTTP 206 Range + WebVTT CJK verified) |
| MKV | H.264 (AVC) | AC3 | Embedded ASS -> WebVTT | 720p | Edge / Chrome (H.264 HW) | `remux` | Video copy + AAC conversion + HLS TS + WebVTT | **PASS** (video copy + AAC HLS `seg_00000.ts` + ASS->WebVTT verified) |
| MKV | HEVC (H.265) | AC3 | Embedded SRT -> WebVTT | 720p | Client without HEVC | `transcode` | Intel VAAPI `h264_vaapi` CQP + AAC HLS | **PASS** (`accel=vaapi`, `fallback_used=false`, `seg_00000.ts` verified) |
| MKV | HEVC (H.265) | AC3 | Embedded SRT -> WebVTT | 720p | Client with HEVC HW | `remux` | Video copy (`hvc1`) + AAC + HLS fMP4 (`init.mp4` + `.m4s`) | **PASS** (`init.mp4` + `seg_00000.m4s` verified) |
| MKV | HEVC (H.265) | AC3 | Embedded SRT | 720p | HW failure fallback test | `transcode` | Automatic fallback to `libx264` software | **PASS** (Verified auto-fallback to software when HW encoder rejected VBR before CQP fix) |
| MP4 | MPEG-2 / PGS | AC3 | PGS (Image) | 1080p | Edge / Chrome | `transcode` | VAAPI/SW H.264 + subtitle burn-in HLS | Unit-tested in `smp-playback` (live PGS fixture pending) |
| WebM | VP9 | Opus | WebVTT | 1080p | Edge / Chrome | `direct_play` | Native `<video>` | Pending live WebM fixture |
| MP4 | AV1 | Opus / AAC | WebVTT | 1080p | Edge / Chrome (AV1) | `direct_play` | Native `<video>` | Pending live AV1 fixture |

> Results are updated only after actual runtime execution against the deployed containers.
