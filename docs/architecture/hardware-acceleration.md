# 硬件加速与软解回退架构

## 客户端（浏览器）硬件解码
- 浏览器端硬件解码由客户端操作系统、显卡驱动与浏览器媒体管线（如 Windows 11 Microsoft Edge / Google Chrome）控制，服务端绝不虚报控制客户端 GPU。
- 前端通过 `navigator.mediaCapabilities.decodingInfo()`、`MediaSource.isTypeSupported()` 与 `HTMLVideoElement.canPlayType()` 探测编解码支持度与 `powerEfficient` 标志（高能效硬件解码指示），并汇总上报给播放决策引擎。

## 服务端（Linux）硬件加速
由 `smp-hardware` 在 `smart-media-transcoder` 启动及手动刷新时动态探测：
1. 扫描 `/dev/dri/renderD*` 节点并通过 `/sys/class/drm/*/device/vendor` 识别显卡厂商（Intel / AMD / NVIDIA），同时检查 `/dev/nvidia0` 设备节点。
2. 查询 `ffmpeg -hide_banner -hwaccels`、`-encoders` 与 `-decoders` 确认当前 FFmpeg 构建实际支持的加速方式。
3. **运行时单帧实测验证**：对检测到的 `h264_vaapi`、`h264_qsv`、`h264_nvenc` 执行 1 帧空流编码测试，确保容器权限、驱动和固件在运行态真正可用后才标记 `verified = true`。

### Intel VAAPI 无 HuC 固件兼容说明
- 部分 Intel 核显平台（例如 JasperLake Celeron N5095A 在未加载闭源 HuC 固件的开源 `intel-media-va-driver` 下）不支持 `h264_vaapi` 的 VBR 码控模式，仅支持 **CQP** 模式。
- SmartMediaPlayer 在 `crates/transcoder/src/ffmpeg_args.rs` 中对 `h264_vaapi` 默认采用 `-rc_mode CQP -qp <21|24|28>`，无需闭源非自由固件即可稳定启用硬件编码（已在 Intel N5095A `/dev/dri/renderD128` 实测 `accel=vaapi, fallback_used=false`）。

## 自动软解回退策略
当硬件加速不可用、未通过运行时验证或在转码启动阶段异常退出时：
1. 记录失败原因与脱敏后的 FFmpeg 错误尾部日志；
2. 若配置项 `allow_software_fallback = true`，自动清理残留分片并切换为 `libx264`（`-preset veryfast`）重试；
3. 在任务状态与播放诊断面板中明确上报 `acceleration = "software"` 与 `fallback_used = true`，绝不静默伪装硬件加速成功。
