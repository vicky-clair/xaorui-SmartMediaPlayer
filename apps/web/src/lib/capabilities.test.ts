import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest';
import { probeClientCapabilities, resetCapabilitiesCache } from './capabilities';

describe('probeClientCapabilities (fMP4 MSE gating)', () => {
  const originalMediaSource = (window as unknown as { MediaSource?: unknown }).MediaSource;

  beforeEach(() => {
    resetCapabilitiesCache();
  });

  afterEach(() => {
    vi.restoreAllMocks();
    if (originalMediaSource === undefined) {
      delete (window as unknown as { MediaSource?: unknown }).MediaSource;
    } else {
      (window as unknown as { MediaSource?: unknown }).MediaSource = originalMediaSource;
    }
    resetCapabilitiesCache();
  });

  it('gates hevc and av1 by fMP4 MediaSource.isTypeSupported while allowing webm vp9', async () => {
    vi.spyOn(HTMLMediaElement.prototype, 'canPlayType').mockImplementation((mime: string) => {
      if (mime.includes('avc1') || mime.includes('hvc1') || mime.includes('vp09') || mime.includes('av01') || mime.includes('mp4a')) {
        return 'probably';
      }
      return '';
    });

    const isTypeSupported = vi.fn((mime: string) => {
      // Simulate a browser where HEVC fMP4 MSE is supported, AV1 fMP4 MSE is NOT,
      // and VP9 is supported in WebM MSE only
      if (mime.includes('hvc1')) return true;
      if (mime.includes('av01')) return false;
      if (mime.startsWith('video/webm') && mime.includes('vp09')) return true;
      return false;
    });
    (window as unknown as { MediaSource: { isTypeSupported: typeof isTypeSupported } }).MediaSource = {
      isTypeSupported,
    };

    const caps = await probeClientCapabilities();
    expect(caps.supports_mse).toBe(true);

    const byCodec = Object.fromEntries(caps.video_codecs.map((c) => [c.codec, c]));
    expect(byCodec.h264.supported).toBe(true);
    expect(byCodec.hevc.supported).toBe(true);
    expect(byCodec.av1.supported).toBe(false);
    expect(byCodec.vp9.supported).toBe(true);

    // Ensure fMP4 MSE MIME was actually queried for hevc, av1, and vp9
    expect(isTypeSupported).toHaveBeenCalledWith('video/mp4; codecs="hvc1.1.6.L120.90"');
    expect(isTypeSupported).toHaveBeenCalledWith('video/mp4; codecs="av01.0.08M.08"');
    expect(isTypeSupported).toHaveBeenCalledWith('video/mp4; codecs="vp09.00.41.08"');
  });

  it('skips MSE gating when MediaSource is unavailable', async () => {
    delete (window as unknown as { MediaSource?: unknown }).MediaSource;
    vi.spyOn(HTMLMediaElement.prototype, 'canPlayType').mockImplementation((mime: string) =>
      mime.includes('av01') || mime.includes('avc1') ? 'probably' : '',
    );

    const caps = await probeClientCapabilities();
    expect(caps.supports_mse).toBe(false);
    const av1 = caps.video_codecs.find((c) => c.codec === 'av1');
    expect(av1?.supported).toBe(true);
  });

  it('rounds fractional devicePixelRatio dimensions to integers for Rust u32 compatibility (CQR-005)', async () => {
    const origDpr = Object.getOwnPropertyDescriptor(window, 'devicePixelRatio');
    Object.defineProperty(window, 'devicePixelRatio', { configurable: true, value: 1.1 });
    try {
      const caps = await probeClientCapabilities();
      expect(Number.isInteger(caps.max_width)).toBe(true);
      expect(Number.isInteger(caps.max_height)).toBe(true);
    } finally {
      if (origDpr) {
        Object.defineProperty(window, 'devicePixelRatio', origDpr);
      } else {
        Object.defineProperty(window, 'devicePixelRatio', { configurable: true, value: 1 });
      }
    }
  });
});
