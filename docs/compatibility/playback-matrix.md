# 实测播放与媒体源兼容性矩阵

实测环境：`192.168.9.165`（Debian 13 / Intel Celeron N5095A JasperLake UHD Graphics `/dev/dri/renderD128` / Docker Compose），客户端为 Windows 11 Edge / Chrome。

| 容器 / 来源 | 视频编码 | 音频编码 | 字幕格式 | 分辨率 | 客户端配置 | 决策策略 | 预期结果 | 实测结果 |
|---|---|---|---|---|---|---|---|---|
| MP4 (Emby/Jellyfin) | H.264 (AVC) | AAC | 外挂 SRT / ASS（含 UTF-8 BOM）→ WebVTT | 720p / 1080p | Edge / Chrome (H.264 HW) | `direct_play` | 原生 `<video>` HTTP 206 + WebVTT 完整渲染 | **PASS**（去 BOM + ASS `\N` 转换 + 全量显示已验证） |
| MP4（外挂字幕占 index 0） | H.264 | AAC | 外挂 ASS → WebVTT | 1080p | Edge / Chrome（手动选 Remux/Transcode） | `remux` / `transcode` | 相对音轨序号 `0:a:0?` 保留完整声音 + WebVTT | **PASS**（修复前无声，修复后音画字幕全部正常） |
| FLV（2h 直播录播） | H.264 60fps | AAC | — | 1080×1920 | Edge / Chrome (Shaka MSE) | `remux` | 无损拷贝 + 2s HLS + 900s 拖拽无 3015 错误 | **PASS**（无多余 `#EXT-X-DISCONTINUITY`，串行切流稳定） |
| MKV | H.264 (AVC) | AC3 | 内封 ASS → WebVTT | 720p | Edge / Chrome (H.264 HW) | `remux` | 视频 copy + AAC 转换 + HLS TS + WebVTT | **PASS**（`seg_00000.ts` + ASS→WebVTT 已验证） |
| MKV | HEVC (H.265) | AC3 | 内封 SRT → WebVTT | 720p | 无 HEVC 客户端 | `transcode` | Intel 全链路 VAAPI (`scale_vaapi` + `h264_vaapi` CQP) | **PASS**（`accel=vaapi`, `fallback_used=false` 已验证） |
| MKV | HEVC (H.265) | AC3 | 内封 SRT → WebVTT | 720p | 支持 HEVC 硬解客户端 | `remux` | 视频 copy (`hvc1`) + AAC + HLS fMP4 (`init.mp4` + `.m4s`) | **PASS**（`init.mp4` + `seg_00000.m4s` 已验证） |
| MKV（硬件失败回退） | HEVC (H.265) | AC3 | 内封 SRT | 720p | 强制触发硬件错误回退 | `transcode` | 自动回退混合 VAAPI 或 `libx264` 并上报 `fallback_used=true` | **PASS** |
| Samba SMB2/3 共享 | H.264 / HEVC | AAC / AC3 | 同目录外挂字幕 | 1080p | Edge / Chrome | `direct_play` / `remux` | 无特权 `smbclient -D` 浏览/多词搜索/流式代理 | **PASS**（实测搜 `Alita` 3 项、`Fate` 72 项、`东京印象` 11 项，免疫 `;` 目录名） |
| 影院工坊本地上传短视频 | 任意 MP4/MOV/MKV/FLV (≤200MB) | 任意 | — | 480p / 720p / 1080p | Edge / Chrome | FFmpeg VAAPI / `libx264` | 导出快启 MP4 + 可选 6s 片头 + `?download=1` 下载 | **PASS**（720p/1080p 含/不含片头及下载头均已验证） |
| MP4 / MKV（图形字幕） | MPEG-2 / H.264 | AC3 | PGS (Image) | 1080p | Edge / Chrome | `transcode` | VAAPI/软件 H.264 + `overlay` 字幕烧录 | 单元测试已通过（待实测 PGS 样本） |
| WebM | VP9 | Opus | WebVTT | 1080p | Edge / Chrome | `direct_play` | 原生 `<video>` | 待实测 WebM 样本 |
| MP4 | AV1 | Opus / AAC | WebVTT | 1080p | Edge / Chrome (AV1) | `direct_play` | 原生 `<video>` | 待实测 AV1 样本 |

> 所有 **PASS** 记录均仅在真实部署容器运行验证通过后标注。
