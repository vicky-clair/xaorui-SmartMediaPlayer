# 硬件加速与软解回退架构

## 1. 客户端（浏览器）硬件解码

- 浏览器端硬件解码由客户端操作系统、显卡驱动与浏览器媒体管线（如 Windows 11 Microsoft Edge / Google Chrome）控制，服务端绝不宣称控制客户端 GPU。
- 前端通过 `navigator.mediaCapabilities.decodingInfo()`、`MediaSource.isTypeSupported()` 与 `HTMLVideoElement.canPlayType()` 探测编解码支持度与 `powerEfficient` 标志（高能效硬解指示），仅上报必要能力画像而不采集隐私指纹。

---

## 2. 服务端（Linux）硬件加速探测与全链路管线

由 `smp-hardware` 在 `smart-media-transcoder` 启动及手动点击刷新时动态探测（主服务侧 30 秒 TTL 缓存）：

1. 扫描 `/dev/dri/renderD*` 渲染节点并通过 `/sys/class/drm/*/device/vendor` 识别显卡厂商（Intel / AMD / NVIDIA），同时检查 `/dev/nvidia0` 设备节点。
2. 查询 `ffmpeg -hide_banner -hwaccels`、`-encoders` 与 `-decoders` 确认当前 FFmpeg 构建实际支持的加速组件。
3. **运行时单帧实测验证**：对检测到的 `h264_vaapi`、`h264_qsv`、`h264_nvenc` 执行 1 帧空流编码测试，验证容器设备权限、驱动与固件均在运行态真正可用后才标记 `verified = true`。

### Intel VAAPI 全链路硬解 + 无 HuC 固件兼容
- **全链路 GPU 管线**：在 `crates/transcoder/src/ffmpeg_args.rs` 中，对支持硬解的源编码（H.264 / HEVC / VP9 / AV1 / MPEG2 / VC1）且无需图形字幕烧录时，默认启用 `-hwaccel vaapi -hwaccel_device /dev/dri/renderD128 -hwaccel_output_format vaapi` + `scale_vaapi=w=-2:h='min(ih,H)':format=nv12`，视频帧全程留在显存内完成解码、缩放与编码，显著降低 N5095A 等低功耗 CPU 占用并加快首片出图速度。
- **开源驱动 CQP 码控**：部分 Intel 核显平台（如 JasperLake Celeron N5095A 在未加载闭源 HuC 固件的开源 `intel-media-va-driver` 下）不支持 `h264_vaapi` VBR 模式，仅支持 **CQP**。本项目对 `h264_vaapi` 默认采用 `-rc_mode CQP -qp <21|24|28>`，无需闭源非自由固件即可稳定硬件转码。
- **影院工坊上传短视频渲染**：同样优先使用 VAAPI 硬件编码导出快启 MP4（`+faststart`），不可用或失败时自动回退 `libx264`。

---

## 3. 两级自动回退策略

当硬件加速不可用、未通过验证或 FFmpeg 运行期异常退出时（`crates/transcoder/src/manager.rs`）：

1. **第一级回退（全链路 VAAPI → 混合 VAAPI）**：若某片源因 10bit/异常像素格式导致 `-hwaccel vaapi` 硬解启动失败，自动清理临时分片并改用 **CPU 软解 + `format=nv12,hwupload` + `h264_vaapi` 硬件编码** 重试。
2. **第二级回退（硬件编码 → `libx264` 软编）**：若混合硬件模式仍失败且 `allow_software_fallback = true`，自动回退至 `libx264`（`-preset veryfast -crf 21`）重试。
3. **可观测上报**：所有失败均记录脱敏诊断日志；进入软编回退时在任务与播放诊断面板中明确上报 `acceleration = "software"` 与 `fallback_used = true`，绝不静默伪装硬件加速成功。
