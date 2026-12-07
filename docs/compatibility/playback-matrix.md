# 实测播放与媒体源兼容性矩阵

实测环境：`192.168.9.165`（Debian 13 / Intel Celeron N5095A JasperLake UHD Graphics `/dev/dri/renderD128` / Docker Compose），客户端为 Windows 11 Edge / Chrome。

| 容器 / 来源 | 视频编码 | 音频编码 | 字幕格式 | 分辨率 | 客户端配置 | 决策策略 | 预期结果 | 实测结果 |
|---|---|---|---|---|---|---|---|---|
| MP4 (Emby/Jellyfin) | H.264 (AVC) | AAC | 外挂 SRT / ASS（含 UTF-8 BOM）→ WebVTT | 720p / 1080p | Edge / Chrome (H.264 HW) | `direct_play` | 原生 `<video>` HTTP 206 + WebVTT 完整渲染 | **PASS**（去 BOM + ASS `\N` 转换 + 全量显示已验证） |
| MP4（外挂字幕占 index 0） | H.264 | AAC | 外挂 ASS → WebVTT | 1080p | Edge / Chrome（手动选 Remux/Transcode） | `remux` / `transcode` | 相对音轨序号 `0:a:0?` 保留完整声音 + WebVTT | **PASS**（修复前无声，修复后音画字幕全部正常） |
| FLV（2h 直播录播） | H.264 60fps | AAC | — | 1080×1920 | Edge / Chrome (Shaka MSE) | `remux` | 无损拷贝 + 2s HLS + 900s 拖拽无 3015 错误 | **PASS**（无多余 `#EXT-X-DISCONTINUITY`，串行切流稳定） |
| MKV | H.264 (AVC) | AC3 / Opus / DTS | 内封 ASS → WebVTT | 720p / 1080p | Edge / Chrome (H.264 HW) | `remux` | 视频 copy + 强制 AAC 转换（`aresample=async=1`）+ HLS TS | **PASS**（MKV+AC3 / MKV+Opus 1.29s / MKV+DTS 1.46s 均实测首片正常） |
| MKV | HEVC (H.265) | AC3 | 内封 SRT → WebVTT | 720p | 无 HEVC 客户端 | `transcode` | Intel 全链路 VAAPI (`scale_vaapi` + `h264_vaapi` CQP) | **PASS**（`accel=vaapi`, `fallback_used=false` 已验证） |
| MKV | HEVC (H.265) | AC3 / DTS-HDMA | 内封 SRT → WebVTT | 720p / 4K UHD | 支持 HEVC 硬解客户端 | `remux` | 视频 copy (`hvc1`) + AAC + HLS fMP4 (`init.mp4` + `.m4s`) | **PASS**（含 Samba 4K HEVC x265 DTS-HDMA 7.1 MKV，1.59s 出片） |
| MP4（高色彩 Profile） | H.264 High 4:4:4 Predictive | AAC | — | 1080p | Edge / Chrome | `transcode` | 拦截非 4:2:0 Profile，直通混合 VAAPI（CPU 解码 + `h264_vaapi`） | **PASS**（`accel=vaapi`, `fallback_used=false`, 3.53s 出片） |
| AVI（老旧封装） | H.264 / MSMPEG4v3 / Xvid | MP3 | — | 标清 / 720p | Edge / Chrome | `transcode` | 拦截老旧 AVI 封装，混合 VAAPI + AAC 输出标准 HLS | **PASS**（Emby AVI H.264 0.79s / MSMPEG4v3 4.61s / Samba AVI 0.99s） |
| RM / RMVB | RV40 | Cook | — | 标清 | Edge / Chrome | `transcode` | 混合 VAAPI + `+discardcorrupt` + `aresample=async=1` | **PASS**（`accel=vaapi`, `fallback_used=false`, 0.81s 出片） |
| WMV / ASF | VC-1 Advanced | WMAPro | — | 720p / 1080p | Edge / Chrome | `transcode` | 跳过不稳定 VC-1 硬解，直通混合 VAAPI + AAC | **PASS**（`accel=vaapi`, `fallback_used=false`, 1.78s 出片） |
| MKV（硬件失败回退） | HEVC (H.265) | AC3 | 内封 SRT | 720p | 强制触发硬件错误回退 | `transcode` | 自动回退混合 VAAPI 或 `libx264` 并上报 `fallback_used=true` | **PASS** |
| Samba SMB2/3 共享 | H.264 / HEVC / Xvid | AAC / AC3 / DTS / MP3 | 同目录外挂字幕 | 标清 / 1080p / 4K | Edge / Chrome | `direct_play` / `remux` / `transcode` | 无特权 `smbclient -D` 浏览/多词搜索/非 MP4 顺序桥接免尾部空读 | **PASS**（Samba AVI 从 39.3s 降至 0.99s；4K HEVC MKV 1.59s） |
| 影院工坊本地上传短视频 | 任意 MP4/MOV/MKV/FLV (≤200MB) | 任意 | — | 480p / 720p / 1080p | Edge / Chrome | FFmpeg VAAPI / `libx264` | 导出快启 MP4 + 可选 6s 片头 + `?download=1` 下载 | **PASS**（720p/1080p 含/不含片头及下载头均已验证） |
| MP4 / MKV（图形字幕） | MPEG-2 / H.264 | AC3 | PGS (Image) | 1080p | Edge / Chrome | `transcode` | VAAPI/软件 H.264 + `overlay` 字幕烧录 | 单元测试已通过（待实测 PGS 样本） |
| WebM | VP9 | Opus | WebVTT | 1080p | Edge / Chrome | `direct_play` | 原生 `<video>` | 待实测 WebM 样本 |
| MP4 | AV1 | Opus / AAC | WebVTT | 1080p | Edge / Chrome (AV1) | `direct_play` | 原生 `<video>` | 待实测 AV1 样本 |

> 所有 **PASS** 记录均仅在真实部署容器运行验证通过后标注。
