# 播放管线、跳转稳定性与字幕架构

## 1. 三级播放决策引擎（`smp-playback`）

每次播放请求均经由独立决策模块综合评估以下维度：
- 源容器格式、视频编码、音频编码、分辨率、码率、HDR 特性
- 字幕类型（文本字幕 vs 图形字幕）与渲染需求
- 浏览器客户端上报的能力画像（`MediaCapabilities` / `MSE` / `canPlayType`）
- 服务端实时单帧验证通过的硬件加速能力（30 秒内存缓存）
- 用户全局设置及播放器内手动强制清晰度/模式选择

按性能与画质损耗从低到高选择策略：

1. **Direct Play（原画直通）**
   - 浏览器原生支持源容器（MP4/WebM）与音视频编码，且无需图形字幕烧录或切换非默认内嵌音轨。
   - 后端经 `/api/v1/playback/sessions/{id}/stream` 执行无凭据 HTTP 206 Byte-Range 代理（支持 HTTP 上游与 Samba SMB 流），零转码开销。
2. **Remux（无损封装）**
   - 浏览器可硬解原始视频编码，但容器（MKV/FLV/TS/AVI 等）或音频（AC3/EAC3/DTS/TrueHD）不兼容。
   - FFmpeg 执行 `-c:v copy`（HEVC/AV1/VP9 自动切换 fMP4 分片并写入 `hvc1` 标签），仅将不兼容音频转为 AAC 48kHz，输出 2 秒低延迟 HLS 交由 Shaka Player (MSE) 播放。
3. **Transcode（硬件加速转码 + 自动两级回退）**
   - 浏览器无法解码源视频、超出分辨率/码率限制、或用户开启图形字幕烧录（PGS/VobSub）或手动选档（1080p/720p/480p）时触发。
   - Intel VAAPI 优先走 **全链路硬解 + `scale_vaapi` 核显缩放 + `h264_vaapi` CQP**；若某片源硬解失败自动回退 **混合 VAAPI（CPU 解码 + `hwupload` + `h264_vaapi`）**；若硬件仍失败则平滑回退 **`libx264` 软编**并明确上报 `fallback_used=true`。

---

## 2. 流序号映射与跳转稳定性（防静音与防 Shaka 3015）

### 音轨与字幕相对序号映射
- Emby/Jellyfin 存在外挂字幕占用全局流序号 `0` 的情况，若 FFmpeg 按全局序号 `-map 0:1?` 映射会误映射到视频轨导致 Remux/Transcode 无声。
- `crates/server/src/routes.rs` 在下发转码前将全局流号换算为**音频轨/内封字幕轨相对序号**，FFmpeg 统一使用 `-map 0:a:{ordinal}?` 与 `-map 0:s:{ordinal}`，彻底杜绝无声问题。

### 进度条拖拽与 HLS 跳转管线
- **FFmpeg 侧**（`crates/transcoder/src/ffmpeg_args.rs`）：
  - 统一使用 `-fflags +genpts`、`-probesize 1M`、`-analyzeduration 1000000`、`-avoid_negative_ts make_zero`、2 秒切片与 `-hls_flags independent_segments`（去除会导致首片前插入 `#EXT-X-DISCONTINUITY` 的 `+append_list`）。
  - 取消任务后 400ms 自动异步删除临时切片目录，且转码服务启动时自动清理残留孤儿 UUID 缓存目录（保留 `fframes/` 与 `subtitles/`）。
- **前端播放器侧**（`apps/web/src/components/VideoPlayer.tsx`）：
  - 进度条支持鼠标按住拖拽、触屏滑动与点击定位，拖动过程实时预览目标时间。
  - **串行化 Shaka 生命周期**：通过 `playerLifecycleRef` + `attachEpochRef` 严格串行 `destroy() → 清空 <video> → attach() → load()`，切流前先卸载旧 Shaka 再停止旧转码任务，通过 `seekOpIdRef` 丢弃连续快速拖动时的过期请求，彻底杜绝 `Shaka 3015 (MEDIA_SOURCE_OPERATION_THREW)`。
  - **区间智能判定与容错**：在 Shaka `seekRange` 已转码区间内瞬时跳转（兼容 MPEG-TS 首片 ~1.4s 偏移）；超出区间时携带当前清晰度、音轨与字幕从目标秒数 `-ss` 重启会话；若极端源文件在 Remux 下仍触发 MSE `3014/3015`，自动静默降级至 1080p 转码续播一次。

---

## 3. 字幕同步与完整显示管线

- **后端规范化**：
  - 代理上游 WebVTT 时自动剥离 UTF-8 BOM（`\u{feff}`），防止 Jellyfin/Emby 返回带 BOM 的 `WEBVTT` 被误判为空字幕。
  - SRT/ASS/SSA 自动转换并缓存于 `cache/transcode/subtitles/`；图形字幕自动烧录。
- **前端渲染**（`apps/web/src/lib/vtt.ts`、`VideoPlayer.tsx`）：
  - 自动还原 ASS 转换残留的 `\N`、`\n`（换行）与 `\h`（空格）。
  - 默认采用 **全部显示** 模式（不截断同屏条数，超过 4 条自动缩小字号，最高 `45vh` 可滚动不遮挡控制栏），并在字幕菜单提供 **全部显示 / 精简（≤4行）** 持久化切换。
  - 支持 **±0.25s 实时时间偏移微调** 与 **14px–40px 字号调节**。

---

## 4. 播放列表与播放结束行为

- 支持 4 种持久化结束行为（播放器设置菜单切换）：
  1. **自动下一个**（默认）：播完弹出 5 秒倒计时浮层（支持媒体库、首页、文件管理、影院工坊队列），可立即播放或取消。
  2. **重新播放**：播完自动从 `0:00` 重播当前文件（兼容 Native 与中途起播的 HLS 会话）。
  3. **回到原界面**：播完自动关闭播放器返回原列表。
  4. **停留在结束页**：展示结束操作面板，可手动选择重播、下一个或返回。
- 底部控制栏直接提供 **上一个**、**下一个** 与 **重新播放本片** 快捷按钮。

---

## 5. 可观测决策输出

所有 `/api/v1/playback/sessions` 响应均包含：
- `session_id`、`stream_type`（`native` | `hls`）、`playback_url`、`transcode_job_id`
- `decision.method`（`direct_play` | `remux` | `transcode`）
- `decision.reason`（机器可读原因码）与 `decision.explanation`（可读说明）
- `decision.acceleration`（`none` | `vaapi` | `qsv` | `nvenc` | `software`）
- `decision.subtitle_mode`（`none` | `sidecar_vtt` | `burn_in`）
