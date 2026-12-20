# 播放管线、跳转稳定性与字幕架构

## 1. 三级播放决策引擎（`smp-playback`）

每次播放请求均经由独立决策模块综合评估以下维度：
- 源容器格式、视频编码、音频编码、分辨率、码率（HDR 片源默认采用客户端直通/无损封装优先策略，由客户端浏览器与 OS GPU 负责色调映射，见 `ADR-0007`）
- 字幕类型（文本字幕 vs 图形字幕）与渲染需求
- 浏览器客户端上报的能力画像（`MediaCapabilities` / `MSE` / `canPlayType`）
- 服务端实时单帧验证通过的硬件加速能力（30 秒内存缓存）
- 用户全局设置及播放器内手动强制清晰度/模式选择

按性能与画质损耗从低到高选择策略：

1. **Direct Play（原画直通）**
   - 浏览器原生支持源容器（MP4/WebM）与音视频编码，且无需图形字幕烧录或切换非默认内嵌音轨。
   - 后端经 `/api/v1/playback/sessions/{id}/stream` 执行无凭据 HTTP 206 Byte-Range 代理（支持 HTTP 上游与 Samba SMB 流），零转码开销。
2. **Remux（无损封装）**
   - 浏览器可硬解原始视频编码（且 Profile/色深兼容），但现代流式容器（MKV/FLV/TS/M2TS 等）或音频不兼容。
   - FFmpeg 执行 `-c:v copy`（HEVC/AV1/VP9 自动切换 fMP4 分片并写入 `hvc1` 标签）。
   - **HLS 音频安全转换**：仅对 AAC（TS/fMP4 均通用）与 MP3（仅 MPEG-TS）保留零拷贝；对 Opus/FLAC/Vorbis/AC3/EAC3/DTS/TrueHD/PCM 等音轨统一以极低 CPU 开销转为 48kHz 立体声 AAC 并启用 `-af aresample=async=1:first_pts=0`，避免浏览器 MSE 静音或报错。
3. **Transcode（硬件加速转码 + 自动两级回退）**
   - 触发场景：
     - 浏览器不支持源视频编码，或 H.264 属于浏览器无法硬/软解的 **High 4:4:4 / 4:2:2 / 10-bit（High 10）** Profile；
     - 老旧封装容器（**AVI / RM / RMVB / WMV / ASF / OGG / MPG / VOB / 3GP**，返回原因码 `legacy_container_requires_transcode`），避免直接拷贝打包 B 帧与变帧率导致 Shaka 3015 或花屏卡顿；
     - 超出分辨率/码率限制、图形字幕烧录（PGS/VobSub）或用户手动选档（1080p/720p/480p）。
   - Intel VAAPI 智能分流：
     - 主流硬解编码（H.264 8-bit 4:2:0 / HEVC / VP9 / MPEG-2）优先走 **全链路硬解 + `scale_vaapi` 核显缩放 + `h264_vaapi` CQP**；
     - 对不支持硬件解码的编码或 Profile（如 **H.264 4:4:4/10-bit、RV40、MSMPEG4v3、WMV3、VC-1、MPEG-4/Xvid、AV1** 或未知编码）直接路由至 **混合 VAAPI（CPU 软解 + `hwupload` + `h264_vaapi` 核显编码）**，省去 2~5 秒无效硬件探测耗时；
     - 若硬件仍失败则平滑回退 **`libx264` 软编**并明确上报 `fallback_used=true`。
4. **Samba / WebDAV 文件型媒体源智能编码推断**
   - 扩展视频识别覆盖 `rm/rmvb/asf/mpg/mpeg/vob/ogv/3gp/divx` 等老旧格式；
   - 结合扩展名与文件名关键词（`HEVC/x265/Ma10p/Hi10p/AV1/Xvid/AC3/DTS/FLAC`）精确推断编码与色深，并对 MKV/TS/FLV 音频默认按 AAC 转码处理、对 AVI/RMVB/WMV 直接走混合 VAAPI 转码。

---

## 2. 流序号映射与跳转稳定性（防静音与防 Shaka 3015）

### 音轨与字幕相对序号映射
- Emby/Jellyfin 存在外挂字幕占用全局流序号 `0` 的情况，若 FFmpeg 按全局序号 `-map 0:1?` 映射会误映射到视频轨导致 Remux/Transcode 无声。
- `crates/server/src/routes.rs` 在下发转码前将全局流号换算为**音频轨/内封字幕轨相对序号**，FFmpeg 统一使用 `-map 0:a:{ordinal}?` 与 `-map 0:s:{ordinal}`，彻底杜绝无声问题。

### 进度条拖拽与 HLS 跳转管线
- **FFmpeg 侧**（`crates/transcoder/src/ffmpeg_args.rs`）：
  - 统一使用 `-fflags +genpts+discardcorrupt`、`-probesize 5M`、`-analyzeduration 2000000`、`-max_muxing_queue_size 4096`、`-avoid_negative_ts make_zero`、2 秒切片与 `-hls_flags independent_segments`（去除会导致首片前插入 `#EXT-X-DISCONTINUITY` 的 `+append_list`），兼顾带大体积内嵌字体的动漫 MKV、老旧 RMVB/AVI/WMV 容错与超大 FLV 起播稳定。
  - 取消任务后通过 `watch` 通道等待 FFmpeg 子进程确认退出（上限 5 秒）后再删除对应临时切片目录，且转码服务启动时自动清理残留孤儿 UUID 缓存目录（保留 `fframes/` 与 `subtitles/`）。
- **前端播放器侧**（`apps/web/src/components/VideoPlayer.tsx`）：
  - 进度条支持鼠标按住拖拽、触屏滑动与点击定位，拖动过程实时预览目标时间。
  - **串行化 Shaka 生命周期**：通过 `playerLifecycleRef` + `attachEpochRef` 严格串行 `destroy() → 清空 <video> → attach() → load()`，切流前先卸载旧 Shaka 再停止旧转码任务，通过 `seekOpIdRef` 丢弃连续快速拖动时的过期请求，彻底杜绝 `Shaka 3015 (MEDIA_SOURCE_OPERATION_THREW)`。
  - **区间智能判定与容错**：在 Shaka `seekRange` 已转码区间内瞬时跳转（兼容 MPEG-TS 首片 ~1.4s 偏移）；超出区间时携带当前清晰度、音轨与字幕从目标秒数 `-ss` 重启会话；若极端源文件在 Remux 下仍触发 MSE `3014/3015`，自动静默降级至 1080p 转码续播一次。

---

## 3. 字幕同步与完整显示管线

- **后端规范化与双轨硬烧录**：
  - 代理上游 WebVTT 时自动剥离 UTF-8 BOM（`\u{feff}`），防止 Jellyfin/Emby 返回带 BOM 的 `WEBVTT` 被误判为空字幕。
  - SRT/ASS/SSA 自动转换并缓存于 `cache/transcode/subtitles/`。
  - 硬烧录按类型严格分流：文本字幕（外挂或内封）自动提取缓存并走 `libass subtitles=` 滤镜，内封图形字幕（PGS/VobSub/DVB）走 `[0:v:0][0:s:N]overlay`；无法满足烧录条件时显式返回错误，杜绝静默丢字幕。

> **目标演进（`Accepted` — `ADR-0007`，待 Phase 8 实现）**：裁剪未接入滤镜的死枚举 `DecisionReason::HdrRequiresToneMappingOrTranscode` 并明确 HDR 直通策略；精简未使用的 `TranscodeStatus::Queued` 枚举；修复 `TranscoderClient` 状态码透传（`400/403/404/409`）；打通 `PlaybackSession` 的 `decode_mode` / `fallback_used` 供播放器 HUD 实时展示；在前端补齐 React `ErrorBoundary` 与单一 `AbortController` 请求取消守卫。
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
