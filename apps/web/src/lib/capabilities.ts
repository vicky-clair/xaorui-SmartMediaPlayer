/**
 * 浏览器端音视频与硬件解码能力探测模块。
 * 通过 MediaCapabilities、MSE 与 HTMLVideoElement.canPlayType 综合评估，不采集隐私指纹。
 */
import type { ClientCodecSupport, PlaybackCapabilities } from '../types';

const VIDEO_PROBES: { codec: string; mime: string; mseMime?: string }[] = [
  { codec: 'h264', mime: 'video/mp4; codecs="avc1.640028"' },
  {
    codec: 'hevc',
    mime: 'video/mp4; codecs="hvc1.1.6.L120.90"',
    mseMime: 'video/mp4; codecs="hvc1.1.6.L120.90"',
  },
  {
    codec: 'vp9',
    mime: 'video/webm; codecs="vp09.00.41.08"',
    mseMime: 'video/mp4; codecs="vp09.00.41.08"',
  },
  {
    codec: 'av1',
    mime: 'video/mp4; codecs="av01.0.08M.08"',
    mseMime: 'video/mp4; codecs="av01.0.08M.08"',
  },
  { codec: 'vp8', mime: 'video/webm; codecs="vp8"' },
];

const AUDIO_PROBES: { codec: string; mime: string }[] = [
  { codec: 'aac', mime: 'audio/mp4; codecs="mp4a.40.2"' },
  { codec: 'mp3', mime: 'audio/mpeg' },
  { codec: 'opus', mime: 'audio/webm; codecs="opus"' },
  { codec: 'flac', mime: 'audio/flac' },
  { codec: 'vorbis', mime: 'audio/webm; codecs="vorbis"' },
  { codec: 'ac3', mime: 'audio/mp4; codecs="ac-3"' },
  { codec: 'eac3', mime: 'audio/mp4; codecs="ec-3"' },
];

let cachedCaps: PlaybackCapabilities | null = null;

/** 重置能力探测缓存（主要供单元测试隔离不同浏览器环境使用，GFR-015）。 */
export function resetCapabilitiesCache(): void {
  cachedCaps = null;
}

/**
 * Probes client browser container, codec, MSE, and hardware-accelerated decoding capabilities
 * via navigator.mediaCapabilities.decodingInfo(), MediaSource.isTypeSupported(), and HTMLVideoElement.canPlayType().
 */
export async function probeClientCapabilities(): Promise<PlaybackCapabilities> {
  if (cachedCaps) return cachedCaps;

  const supports_mse =
    typeof window !== 'undefined' &&
    'MediaSource' in window &&
    typeof MediaSource.isTypeSupported === 'function';

  const videoEl = document.createElement('video');
  const containers: string[] = [];
  if (videoEl.canPlayType('video/mp4; codecs="avc1.42E01E"') !== '') containers.push('mp4');
  if (videoEl.canPlayType('video/webm; codecs="vp9"') !== '') containers.push('webm');
  if (containers.length === 0) containers.push('mp4');

  const video_codecs: ClientCodecSupport[] = [];
  for (const probe of VIDEO_PROBES) {
    let supported = videoEl.canPlayType(probe.mime) !== '';
    let smooth = supported;
    let power_efficient = false;

    if (typeof navigator !== 'undefined' && 'mediaCapabilities' in navigator) {
      try {
        const res = await navigator.mediaCapabilities.decodingInfo({
          type: 'file',
          video: {
            contentType: probe.mime,
            width: 1920,
            height: 1080,
            bitrate: 8_000_000,
            framerate: 30,
          },
        });
        supported = supported || res.supported;
        smooth = res.smooth;
        power_efficient = res.powerEfficient;
      } catch {
        // Ignore unsupported MediaCapabilities query errors
      }
    }

    // 针对 fMP4 MSE Remux 编解码（hevc/av1/vp9）执行 MediaSource.isTypeSupported 精确门控（GFR-015 / ADR-0007 §4）：
    // vp9 同时允许 fMP4 或 WebM MSE，避免误伤原生 WebM Direct Play。
    if (supports_mse && supported && probe.mseMime) {
      const mseOk =
        probe.codec === 'vp9'
          ? MediaSource.isTypeSupported(probe.mseMime) || MediaSource.isTypeSupported(probe.mime)
          : MediaSource.isTypeSupported(probe.mseMime);
      supported = supported && mseOk;
      if (!supported) {
        smooth = false;
        power_efficient = false;
      }
    }

    video_codecs.push({
      codec: probe.codec,
      supported,
      smooth,
      power_efficient,
    });
  }

  const audio_codecs: string[] = [];
  for (const probe of AUDIO_PROBES) {
    if (videoEl.canPlayType(probe.mime) !== '') {
      audio_codecs.push(probe.codec);
    }
  }
  if (!audio_codecs.includes('aac')) audio_codecs.push('aac');

  const supports_hls_native = videoEl.canPlayType('application/vnd.apple.mpegurl') !== '';
  const supports_hdr =
    typeof window !== 'undefined' &&
    window.matchMedia?.('(dynamic-range: high)').matches === true;

  const ua = navigator.userAgent || '';
  const user_agent_family = ua.includes('Edg/')
    ? 'Edge'
    : ua.includes('Chrome/')
      ? 'Chrome'
      : ua.includes('Firefox/')
        ? 'Firefox'
        : ua.includes('Safari/')
          ? 'Safari'
          : 'Browser';

  cachedCaps = {
    containers,
    video_codecs,
    audio_codecs,
    supports_mse,
    supports_hls_native,
    supports_hdr,
    // 取整避免 Windows 11 分数缩放（如 110%/133% DPI）产生浮点数触发后端 Option<u32> HTTP 422（CQR-005）
    max_width: Math.round(
      Math.max(window.screen?.width || 1920, 1920) * (window.devicePixelRatio || 1),
    ),
    max_height: Math.round(
      Math.max(window.screen?.height || 1080, 1080) * (window.devicePixelRatio || 1),
    ),
    user_agent_family,
  };

  return cachedCaps;
}
