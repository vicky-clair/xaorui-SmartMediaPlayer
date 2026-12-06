# 播放管线与决策架构

## 三级播放策略
每次播放请求都会经由独立的 `smp-playback` 模块综合评估以下维度：
- 容器格式、视频编码、音频编码、分辨率、码率、HDR 特性
- 字幕类型（文本字幕 vs 图形字幕）与渲染需求
- 浏览器客户端上报的能力画像（`MediaCapabilities` / `MSE` / `canPlayType`）
- 服务端实时探测并验证通过的硬件加速能力
- 用户全局设置与单次手动强制画质/模式选项

按成本从低到高自动选择策略：
1. **Direct Play（原画直通）**：
   - 浏览器原生支持源容器（如 MP4/WebM）、视频编码与音频编码，且无需烧录图形字幕、未切换非默认内嵌音轨。
   - 后端通过 `/api/v1/playback/sessions/{id}/stream` 透传上游媒体服务器的 HTTP 206 Byte-Range 流，不向浏览器暴露上游 Token。
2. **Remux（无损封装）**：
   - 浏览器可硬解原始视频编码，但容器（如 MKV/TS）或音频编码（如 AC3/EAC3/DTS/TrueHD）不兼容。
   - 转码子系统执行 `-c:v copy`（HEVC/AV1/VP9 自动使用 fMP4 分片并写入 `hvc1` 标签），仅转换不兼容音频为 AAC 48kHz，封装为 HLS 交由浏览器 Shaka Player (MSE) 播放。
3. **Transcode（硬件/软件转码）**：
   - 客户端无法解码源视频编码、超出分辨率/码率限制、或用户选择了 PGS/VobSub 等图形字幕需要烧录时触发。
   - 优先使用服务端经过单帧实测验证的硬件编码器（Intel/AMD VAAPI CQP、Intel QSV、NVIDIA NVENC），失败时自动平滑回退至 `libx264` 软编并在会话与任务元数据中显式标注 `fallback_used=true`。

## 字幕同步管线
- **文本字幕（SRT / WebVTT / ASS / SSA / SubRip 等）**：
  - 优先读取媒体服务器提供的 WebVTT 轨道；若上游返回 SRT/ASS 或仅内封在视频文件中，则由内部转码器通过 FFmpeg 提取并转为标准 WebVTT 缓存于 `cache/transcode/subtitles/`。
  - 前端自定义字幕渲染层支持实时 **±0.25s 时间偏移微调** 与 **14px–40px 字号调节**，切换轨道不中断播放。
- **图形字幕（PGS / VobSub / DVDSub）**：
  - 无法无损转为纯文本，选中时自动通过 FFmpeg `overlay` 滤镜烧录进转码流。

## 本地挂载文件即点即播
- 本地文件管理器中的视频/音频文件通过 `/api/v1/files/stream?root_id=...&path=...` 提供 HTTP 206 Range 播放，前端会自动检索同目录下同前缀的 `.vtt` 字幕作为外挂字幕轨加载。

## 可观测决策输出
所有 `/api/v1/playback/sessions` 响应均包含：
- `session_id`、`stream_type`（`native` | `hls`）、`playback_url`
- `decision.method`（`direct_play` | `remux` | `transcode`）
- `decision.reason`（机器可读枚举原因码）与 `decision.explanation`（可读说明）
- `decision.acceleration`（`none` | `vaapi` | `qsv` | `nvenc` | `software`）
- `decision.subtitle_mode`（`none` | `sidecar_vtt` | `burn_in`）
