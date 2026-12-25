/**
 * 影院级自适应视频播放器组件（支持 Native <video> 直通与 Shaka Player MSE/HLS）。
 * 内置串行化 Shaka 生命周期防 3015 竞态、鼠标/触屏进度条拖拽定位、4 种播放结束行为（自动下一个/重播/返回/停留）、
 * 上/下一个与重播按钮、WebVTT 字幕全量/精简显示与 ±0.25s 偏移调节、影院/网页全屏/系统全屏/画中画、
 * 画面比例、镜像翻转、画质微调、单帧 PNG 截图与实时播放诊断 HUD。
 */
import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import shaka from 'shaka-player';
import {
  Activity,
  AlertCircle,
  ArrowLeft,
  AudioLines,
  Camera,
  Captions,
  FastForward,
  FlipHorizontal2,
  Gauge,
  Loader2,
  Maximize,
  Minimize,
  Monitor,
  Pause,
  PictureInPicture2,
  Play,
  RectangleHorizontal,
  Repeat,
  Rewind,
  RotateCcw,
  Settings2,
  SkipBack,
  SkipForward,
  SlidersHorizontal,
  Volume2,
  VolumeX,
} from 'lucide-react';
import type {
  MediaItem,
  PlaybackCapabilities,
  PlaybackMethod,
  PlaybackSession,
} from '../types';
import { api } from '../lib/api';
import type { Messages } from '../lib/i18n';
import { activeCuesAt, formatTime, parseWebVtt, type VttCue } from '../lib/vtt';

export type EndBehavior = 'auto_next' | 'replay' | 'return_back' | 'stay';

const END_BEHAVIOR_KEY = 'smp_end_behavior_v1';
const SUB_COMPACT_KEY = 'smp_sub_compact_v1';

function loadEndBehavior(): EndBehavior {
  try {
    const v = localStorage.getItem(END_BEHAVIOR_KEY);
    if (v === 'auto_next' || v === 'replay' || v === 'return_back' || v === 'stay') return v;
  } catch {
    // ignore
  }
  return 'auto_next';
}

function loadSubCompact(): boolean {
  try {
    return localStorage.getItem(SUB_COMPACT_KEY) === 'true';
  } catch {
    // ignore
  }
  return false;
}

interface VideoPlayerProps {
  item: MediaItem;
  initialSession: PlaybackSession;
  capabilities: PlaybackCapabilities;
  defaultSubtitleFontSize: number;
  t: Messages;
  prevTitle?: string;
  nextTitle?: string;
  onPlayPrev?: () => void;
  onPlayNext?: () => void;
  onClose: () => void;
}

type PopoverKind = 'none' | 'subtitles' | 'audio' | 'quality' | 'speed' | 'settings';
type DisplayMode = 'web_fullscreen' | 'theater';
type VideoFitMode = 'contain' | 'cover' | 'fill';

const SPEEDS = [0.5, 0.75, 1, 1.25, 1.5, 2];

export const VideoPlayer: React.FC<VideoPlayerProps> = ({
  item,
  initialSession,
  capabilities,
  defaultSubtitleFontSize,
  t,
  prevTitle,
  nextTitle,
  onPlayPrev,
  onPlayNext,
  onClose,
}) => {
  const stageRef = useRef<HTMLDivElement>(null);
  const seekBarRef = useRef<HTMLDivElement>(null);
  const videoRef = useRef<HTMLVideoElement>(null);
  const shakaRef = useRef<shaka.Player | null>(null);
  // 串行化 Shaka / <video> 的销毁与挂载，彻底杜绝切流或拖动进度条时旧 cleanup 冲毁新 MediaSource 触发 Shaka 3015
  const playerLifecycleRef = useRef<Promise<void>>(Promise.resolve());
  const attachEpochRef = useRef<number>(0);
  const seekOpIdRef = useRef<number>(0);
  const mseFallbackTriedRef = useRef<boolean>(false);
  const sessionRecoveryTriedRef = useRef<boolean>(false);
  const jobExpiredRef = useRef<boolean>(false);
  const selectedQualityRef = useRef<string>('auto');
  const qualityOptionsRef = useRef<
    {
      id: string;
      label: string;
      forceMethod?: PlaybackMethod;
      maxHeight?: number;
      maxBitrateKbps?: number;
    }[]
  >([]);
  const restartSessionRef = useRef<
    ((opts: {
      audioStreamIndex?: number;
      subtitleStreamIndex?: number | null;
      burnInSubtitle?: boolean;
      forceMethod?: PlaybackMethod;
      maxHeight?: number;
      maxBitrateKbps?: number;
      startPositionSecs?: number;
    }) => Promise<void>) | null
  >(null);
  const hideTimerRef = useRef<number | null>(null);
  const osdTimerRef = useRef<number | null>(null);

  const [session, setSession] = useState<PlaybackSession>(initialSession);
  const [switchingStream, setSwitchingStream] = useState(false);
  const [buffering, setBuffering] = useState(true);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  const [playing, setPlaying] = useState(false);
  const [currentTime, setCurrentTime] = useState(
    initialSession.stream_type === 'hls' ? 0 : (initialSession.start_position_secs || 0),
  );
  const [duration, setDuration] = useState(
    initialSession.duration_secs || item.runtime_secs || 0,
  );
  const [bufferedEnd, setBufferedEnd] = useState(0);
  const [volume, setVolume] = useState(1);
  const [muted, setMuted] = useState(false);
  const [speed, setSpeed] = useState(1);

  // Display modes: Web Fullscreen (default), Theater Mode, Native OS Fullscreen
  const [displayMode, setDisplayMode] = useState<DisplayMode>('web_fullscreen');
  const [isNativeFullscreen, setIsNativeFullscreen] = useState(false);

  // Mainstream playback settings
  const [fitMode, setFitMode] = useState<VideoFitMode>('contain');
  const [endBehavior, setEndBehavior] = useState<EndBehavior>(loadEndBehavior);
  const [loop, setLoop] = useState(() => loadEndBehavior() === 'replay');
  const [mirror, setMirror] = useState(false);
  const [brightness, setBrightness] = useState(100);
  const [contrast, setContrast] = useState(100);
  const [saturation, setSaturation] = useState(100);

  // Playback ended overlay & auto-next countdown
  const [endedOverlay, setEndedOverlay] = useState(false);
  const [autoNextSecs, setAutoNextSecs] = useState<number | null>(null);

  const [controlsVisible, setControlsVisible] = useState(true);
  const [popover, setPopover] = useState<PopoverKind>('none');
  const [showStats, setShowStats] = useState(false);
  const [selectedQuality, setSelectedQuality] = useState('auto');
  const [osdText, setOsdText] = useState<string | null>(null);

  // Subtitle state
  const [selectedSubIdx, setSelectedSubIdx] = useState<number | null>(() => {
    if (initialSession.decision.selected_subtitle_stream_index != null) {
      return initialSession.decision.selected_subtitle_stream_index;
    }
    const defText = initialSession.subtitles.find((s) => s.is_default && s.is_text_based);
    return defText ? defText.stream_index : null;
  });
  const [cues, setCues] = useState<VttCue[]>([]);
  const [subLoading, setSubLoading] = useState(false);
  const [subOffset, setSubOffset] = useState(0);
  const [subFontSize, setSubFontSize] = useState(defaultSubtitleFontSize || 22);
  const [subCompact, setSubCompact] = useState<boolean>(loadSubCompact);
  const [hoverTime, setHoverTime] = useState<{ pct: number; secs: number } | null>(null);
  const [draggingPct, setDraggingPct] = useState<number | null>(null);

  useEffect(() => {
    try {
      localStorage.setItem(END_BEHAVIOR_KEY, endBehavior);
    } catch {
      // ignore
    }
  }, [endBehavior]);

  useEffect(() => {
    try {
      localStorage.setItem(SUB_COMPACT_KEY, subCompact ? 'true' : 'false');
    } catch {
      // ignore
    }
  }, [subCompact]);

  // 打开诊断面板时向后端刷新一次 PlaybackSession，实时同步 decode_mode / fallback_used / acceleration（GFR-007）
  useEffect(() => {
    if (!showStats || !session.transcode_job_id) return;
    let cancelled = false;
    void api
      .getPlaybackSession(session.session_id)
      .then((fresh) => {
        if (!cancelled) {
          setSession((prev) =>
            prev.session_id === fresh.session_id
              ? {
                  ...prev,
                  decision: { ...prev.decision, acceleration: fresh.decision.acceleration },
                  decode_mode: fresh.decode_mode,
                  fallback_used: fresh.fallback_used,
                }
              : prev,
          );
        }
      })
      .catch(() => {
        // ignore transient refresh errors
      });
    return () => {
      cancelled = true;
    };
  }, [showStats, session.session_id, session.transcode_job_id]);

  const qualityOptions: {
    id: string;
    label: string;
    forceMethod?: PlaybackMethod;
    maxHeight?: number;
    maxBitrateKbps?: number;
  }[] = useMemo(
    () => [
      { id: 'auto', label: t.player.qAuto },
      { id: 'remux', label: t.player.qRemux, forceMethod: 'remux' },
      { id: '1080p', label: '1080p · 8 Mbps', forceMethod: 'transcode', maxHeight: 1080, maxBitrateKbps: 8000 },
      { id: '720p', label: '720p · 4 Mbps', forceMethod: 'transcode', maxHeight: 720, maxBitrateKbps: 4000 },
      { id: '480p', label: '480p · 1.5 Mbps', forceMethod: 'transcode', maxHeight: 480, maxBitrateKbps: 1500 },
    ],
    [t.player.qAuto, t.player.qRemux],
  );

  selectedQualityRef.current = selectedQuality;
  qualityOptionsRef.current = qualityOptions;

  const showOsd = useCallback((msg: string) => {
    setOsdText(msg);
    if (osdTimerRef.current) window.clearTimeout(osdTimerRef.current);
    osdTimerRef.current = window.setTimeout(() => setOsdText(null), 1400);
  }, []);

  // Track active session id in ref for unmount teardown
  const sessionRef = useRef(session);
  sessionRef.current = session;
  const currentTimeRef = useRef(currentTime);
  currentTimeRef.current = currentTime;

  const streamBaseOffset =
    session.stream_type === 'hls' ? session.start_position_secs || 0 : 0;

  const effectiveTime =
    session.stream_type === 'hls' ? streamBaseOffset + currentTime : currentTime;

  const activeSubLines = useMemo(() => {
    if (selectedSubIdx == null || session.decision.subtitle_mode === 'burn_in') return [];
    return activeCuesAt(cues, effectiveTime, subOffset, subCompact ? 4 : undefined);
  }, [cues, effectiveTime, subOffset, selectedSubIdx, session.decision.subtitle_mode, subCompact]);

  const wakeControls = useCallback(() => {
    setControlsVisible(true);
    if (hideTimerRef.current) window.clearTimeout(hideTimerRef.current);
    hideTimerRef.current = window.setTimeout(() => {
      if (videoRef.current && !videoRef.current.paused) {
        setControlsVisible(false);
        setPopover('none');
      }
    }, 3200);
  }, []);

  const teardownPlayerSafe = useCallback(async () => {
    const existing = shakaRef.current;
    shakaRef.current = null;
    if (existing) {
      try {
        await existing.destroy();
      } catch {
        // ignore teardown errors
      }
    }
    const video = videoRef.current;
    if (video) {
      try {
        video.pause();
      } catch {
        // ignore
      }
      video.removeAttribute('src');
      video.load();
    }
  }, []);

  // Load media into Native <video> or Shaka Player whenever session changes (strictly serialized)
  useEffect(() => {
    const myEpoch = ++attachEpochRef.current;
    setErrorMsg(null);
    setBuffering(true);
    setBufferedEnd(0);

    const run = async () => {
      await teardownPlayerSafe();
      if (attachEpochRef.current !== myEpoch) return;
      const video = videoRef.current;
      if (!video) return;

      if (session.stream_type === 'native') {
        video.src = session.playback_url;
        video.load();
        if (session.start_position_secs > 1) {
          const seekOnReady = () => {
            if (attachEpochRef.current === myEpoch) {
              video.currentTime = session.start_position_secs;
            }
            video.removeEventListener('loadedmetadata', seekOnReady);
          };
          video.addEventListener('loadedmetadata', seekOnReady);
        }
        try {
          await video.play();
        } catch {
          // Autoplay may be blocked until user interaction
        }
      } else {
        shaka.polyfill.installAll();
        if (shaka.Player.isBrowserSupported()) {
          const player = new shaka.Player();
          await player.attach(video);
          if (attachEpochRef.current !== myEpoch) {
            await player.destroy().catch(() => {});
            return;
          }
          shakaRef.current = player;

          player.configure({
            manifest: {
              retryParameters: {
                maxAttempts: 6,
                baseDelay: 500,
                backoffFactor: 1.5,
                timeout: 30000,
              },
            },
            streaming: {
              bufferingGoal: 18,
              rebufferingGoal: 1,
              jumpLargeGaps: true,
              smallGapLimit: 1.5,
              ignoreTextStreamFailures: true,
              retryParameters: {
                maxAttempts: 6,
                baseDelay: 350,
                backoffFactor: 1.4,
                timeout: 30000,
              },
            },
          });

          player.addEventListener('error', (evt: Event) => {
            // 仅处理当前活跃 Shaka 实例的错误，忽略正在销毁/切换的旧实例事件
            if (attachEpochRef.current !== myEpoch || shakaRef.current !== player) {
              return;
            }
            const detail = (evt as CustomEvent).detail;
            const code = Number(detail?.code ?? 0);
            // 长时间暂停/电脑休眠后若旧 HLS 任务或会话已过期（Shaka 1001 404/断连），自动从当前进度无感重建续播
            if (
              code === 1001 &&
              sessionRef.current.server_id !== 'fframes-studio' &&
              !sessionRecoveryTriedRef.current &&
              restartSessionRef.current
            ) {
              sessionRecoveryTriedRef.current = true;
              jobExpiredRef.current = false;
              const resumeAt =
                (sessionRef.current.start_position_secs || 0) + currentTimeRef.current;
              const curQ = qualityOptionsRef.current.find(
                (q) => q.id === selectedQualityRef.current,
              );
              void restartSessionRef.current({
                forceMethod: curQ?.forceMethod,
                maxHeight: curQ?.maxHeight,
                maxBitrateKbps: curQ?.maxBitrateKbps,
                startPositionSecs: resumeAt,
              });
              return;
            }
            // 若 Remux 模式下遇到 MSE 解码/缓冲异常（3014/3015），自动静默切换 1080p 转码重试一次
            if (
              (code === 3014 || code === 3015) &&
              sessionRef.current.decision.method === 'remux' &&
              sessionRef.current.server_id !== 'fframes-studio' &&
              !mseFallbackTriedRef.current &&
              restartSessionRef.current
            ) {
              mseFallbackTriedRef.current = true;
              const resumeAt =
                (sessionRef.current.start_position_secs || 0) + currentTimeRef.current;
              setSelectedQuality('1080p');
              void restartSessionRef.current({
                forceMethod: 'transcode',
                maxHeight: 1080,
                maxBitrateKbps: 8000,
                startPositionSecs: resumeAt,
              });
              return;
            }
            setErrorMsg(t.player.shakaError(String(detail?.code ?? 'unknown')));
          });

          // 对超大文件 -ss 定位首片尚未完全就绪导致的瞬时 404 (Shaka 1001) 自动平滑重试最多 2 次
          for (let attempt = 0; attempt < 3; attempt += 1) {
            if (attachEpochRef.current !== myEpoch || shakaRef.current !== player) {
              break;
            }
            try {
              await player.load(session.playback_url);
              if (attachEpochRef.current === myEpoch && shakaRef.current === player) {
                await video.play().catch(() => {});
              }
              break;
            } catch (err) {
              if (attachEpochRef.current !== myEpoch || shakaRef.current !== player) {
                break;
              }
              const errCode = (err as { code?: number })?.code;
              const errData = (err as { data?: unknown[] })?.data;
              const httpStatus = Array.isArray(errData) ? Number(errData[1]) : 0;
              if (errCode === 1001 && httpStatus === 404 && attempt < 2) {
                await new Promise((r) => window.setTimeout(r, 1500));
                continue;
              }
              if (
                (errCode === 3014 || errCode === 3015) &&
                sessionRef.current.decision.method === 'remux' &&
                sessionRef.current.server_id !== 'fframes-studio' &&
                !mseFallbackTriedRef.current &&
                restartSessionRef.current
              ) {
                mseFallbackTriedRef.current = true;
                const resumeAt =
                  (sessionRef.current.start_position_secs || 0) + currentTimeRef.current;
                setSelectedQuality('1080p');
                void restartSessionRef.current({
                  forceMethod: 'transcode',
                  maxHeight: 1080,
                  maxBitrateKbps: 8000,
                  startPositionSecs: resumeAt,
                });
                break;
              }
              setErrorMsg(
                t.player.hlsLoadError(err instanceof Error ? err.message : String(err)),
              );
              break;
            }
          }
        } else if (video.canPlayType('application/vnd.apple.mpegurl')) {
          video.src = session.playback_url;
          await video.play().catch(() => {});
        } else {
          setErrorMsg(t.player.noMseError);
        }
      }
    };

    playerLifecycleRef.current = playerLifecycleRef.current.then(run, run);
  }, [
    session.session_id,
    session.playback_url,
    session.stream_type,
    session.start_position_secs,
    t.player,
    teardownPlayerSafe,
  ]);

  // 组件卸载时串行销毁 Shaka 实例
  useEffect(() => {
    return () => {
      attachEpochRef.current += 1;
      playerLifecycleRef.current = playerLifecycleRef.current.then(
        () => teardownPlayerSafe(),
        () => teardownPlayerSafe(),
      );
    };
  }, [teardownPlayerSafe]);

  // Load sidecar WebVTT whenever selectedSubIdx or session changes
  useEffect(() => {
    if (selectedSubIdx == null || session.decision.subtitle_mode === 'burn_in') {
      setCues([]);
      return;
    }
    const track = session.subtitles.find((s) => s.stream_index === selectedSubIdx);
    if (!track || !track.url) {
      setCues([]);
      setSubLoading(false);
      return;
    }
    const ctrl = new AbortController();
    setSubLoading(true);
    fetch(track.url, { signal: ctrl.signal })
      .then((res) => {
        if (!res.ok) throw new Error(`HTTP ${res.status}`);
        return res.text();
      })
      .then((vttText) => {
        if (!ctrl.signal.aborted) setCues(parseWebVtt(vttText));
      })
      .catch(() => {
        if (!ctrl.signal.aborted) setCues([]);
      })
      .finally(() => {
        if (!ctrl.signal.aborted) setSubLoading(false);
      });
    return () => {
      ctrl.abort();
    };
  }, [selectedSubIdx, session.session_id, session.subtitles, session.decision.subtitle_mode]);

  // 周期性上报进度并保活转码任务（每 10s 及页面从休眠/后台切回前台时立即执行）
  useEffect(() => {
    const ping = () => {
      const video = videoRef.current;
      if (!video || sessionRef.current.server_id === 'fframes-studio') return;
      const pos =
        sessionRef.current.stream_type === 'hls'
          ? (sessionRef.current.start_position_secs || 0) + video.currentTime
          : video.currentTime;
      api
        .reportProgress(sessionRef.current.session_id, pos, video.paused)
        .then((res) => {
          if (res && res.job_alive === false) {
            jobExpiredRef.current = true;
          }
        })
        .catch(() => {
          // 会话因服务重启或过期失效时标记，待用户点击播放时自动原地重建
          jobExpiredRef.current = true;
        });
    };
    const id = window.setInterval(ping, 10_000);
    const onVisibility = () => {
      if (document.visibilityState === 'visible') {
        ping();
      }
    };
    document.addEventListener('visibilitychange', onVisibility);
    return () => {
      window.clearInterval(id);
      document.removeEventListener('visibilitychange', onVisibility);
    };
  }, []);

  // Cleanup session on unmount or page unload
  useEffect(() => {
    const cleanup = () => {
      const s = sessionRef.current;
      if (s.server_id === 'fframes-studio') return;
      const pos =
        s.stream_type === 'hls'
          ? (s.start_position_secs || 0) + currentTimeRef.current
          : currentTimeRef.current;
      void api.stopPlayback(s.session_id, pos);
    };
    window.addEventListener('beforeunload', cleanup);
    return () => {
      window.removeEventListener('beforeunload', cleanup);
      if (hideTimerRef.current) window.clearTimeout(hideTimerRef.current);
      if (osdTimerRef.current) window.clearTimeout(osdTimerRef.current);
      cleanup();
    };
  }, []);

  const restartSession = useCallback(
    async (opts: {
      audioStreamIndex?: number;
      subtitleStreamIndex?: number | null;
      burnInSubtitle?: boolean;
      forceMethod?: PlaybackMethod;
      maxHeight?: number;
      maxBitrateKbps?: number;
      startPositionSecs?: number;
    }) => {
      if (sessionRef.current.server_id === 'fframes-studio') return;
      const opId = ++seekOpIdRef.current;
      const curSession = sessionRef.current;
      setSwitchingStream(true);
      setEndedOverlay(false);
      setAutoNextSecs(null);
      setErrorMsg(null);
      if (opts.forceMethod !== 'transcode') {
        mseFallbackTriedRef.current = false;
      }
      const liveEffectiveTime =
        curSession.stream_type === 'hls'
          ? (curSession.start_position_secs || 0) + currentTimeRef.current
          : currentTimeRef.current;
      const resumePos = opts.startPositionSecs != null ? opts.startPositionSecs : liveEffectiveTime;
      const prevSessionId = curSession.session_id;
      const hadTranscode = Boolean(curSession.transcode_job_id);
      try {
        // 先串行卸载当前 Shaka 实例，防止在停止旧转码任务并删除分片目录期间旧 Shaka 继续拉取触发 3015/404
        attachEpochRef.current += 1;
        await (playerLifecycleRef.current = playerLifecycleRef.current.then(
          () => teardownPlayerSafe(),
          () => teardownPlayerSafe(),
        ));
        if (seekOpIdRef.current !== opId) return;

        // 若当前会话正在运行转码/封装任务，先立即释放旧 FFmpeg 与核显/带宽，再启动新画质/新进度
        if (hadTranscode) {
          await api.stopPlayback(prevSessionId, resumePos).catch(() => {});
        }
        if (seekOpIdRef.current !== opId) return;

        const nextSession = await api.startPlayback({
          server_id: item.server_id,
          external_item_id: item.external_id,
          media_source_id: curSession.media_source_id,
          audio_stream_index:
            opts.audioStreamIndex ?? curSession.decision.selected_audio_stream_index ?? undefined,
          subtitle_stream_index:
            opts.subtitleStreamIndex === null
              ? undefined
              : (opts.subtitleStreamIndex ?? selectedSubIdx ?? undefined),
          burn_in_subtitle:
            opts.burnInSubtitle ?? curSession.decision.subtitle_mode === 'burn_in',
          force_method: opts.forceMethod,
          max_height: opts.maxHeight,
          max_bitrate_kbps: opts.maxBitrateKbps,
          start_position_secs: resumePos,
          capabilities,
        });
        // 若等待期间用户又再次拖动了进度条，自动释放这个过期的会话避免泄露 FFmpeg
        if (seekOpIdRef.current !== opId) {
          void api.stopPlayback(nextSession.session_id, resumePos);
          return;
        }
        if (!hadTranscode) {
          void api.stopPlayback(prevSessionId, resumePos);
        }
        setSession(nextSession);
        setCurrentTime(nextSession.stream_type === 'hls' ? 0 : resumePos);
      } catch (err) {
        if (seekOpIdRef.current === opId) {
          setErrorMsg(err instanceof Error ? err.message : t.player.switchError);
        }
      } finally {
        if (seekOpIdRef.current === opId) {
          setSwitchingStream(false);
        }
      }
    },
    [
      capabilities,
      item.external_id,
      item.server_id,
      selectedSubIdx,
      t.player.switchError,
      teardownPlayerSafe,
    ],
  );

  restartSessionRef.current = restartSession;

  const totalDuration = Math.max(duration, session.duration_secs || 0, 1);

  /**
   * 统一精准跳转：
   * - Native 直通流：直接设置 video.currentTime；
   * - Shaka HLS 流：先检查 Shaka 实际已生成分片区间 (seekRange)，区间内瞬时跳转，
   *   区间外则保留当前清晰度/音轨/字幕重启转码并从目标秒数起播。
   */
  const seekTo = useCallback(
    (rawTargetSecs: number) => {
      const targetSecs = Math.min(Math.max(0, rawTargetSecs), Math.max(0, totalDuration - 0.3));
      const v = videoRef.current;
      if (!v) return;
      setEndedOverlay(false);
      setAutoNextSecs(null);

      if (session.stream_type === 'native') {
        if (v.readyState >= 1) {
          v.currentTime = targetSecs;
          setCurrentTime(targetSecs);
        } else {
          const onMeta = () => {
            v.currentTime = targetSecs;
            setCurrentTime(targetSecs);
            v.removeEventListener('loadedmetadata', onMeta);
          };
          v.addEventListener('loadedmetadata', onMeta);
        }
        showOsd(formatTime(targetSecs));
        wakeControls();
        return;
      }

      // HLS 模式：获取当前 Shaka 已可拖动范围（兼容 MPEG-TS 首片 ~1.4s 初始 muxdelay 偏移）
      const localTarget = targetSecs - streamBaseOffset;
      let seekMin = 0;
      let seekMax = bufferedEnd;
      if (shakaRef.current) {
        try {
          const sr = shakaRef.current.seekRange();
          if (Number.isFinite(sr.start)) seekMin = sr.start;
          if (Number.isFinite(sr.end) && sr.end > seekMax) seekMax = sr.end;
        } catch {
          // ignore
        }
      }
      if (v.seekable.length > 0) {
        const end = v.seekable.end(v.seekable.length - 1);
        if (Number.isFinite(end) && end > seekMax) seekMax = end;
      }

      const safeMax = Math.max(seekMax - 0.3, seekMin);
      if (
        !switchingStream &&
        v.readyState >= 1 &&
        seekMax > seekMin + 0.5 &&
        localTarget >= -0.5 &&
        localTarget <= safeMax
      ) {
        const clampedLocal = Math.min(Math.max(localTarget, seekMin), safeMax);
        v.currentTime = clampedLocal;
        setCurrentTime(clampedLocal);
        showOsd(formatTime(targetSecs));
        wakeControls();
        return;
      }

      // 目标时间超出已转码区间：携带当前清晰度设置从服务端精准 -ss 切流
      if (session.server_id !== 'fframes-studio') {
        const curQ = qualityOptions.find((q) => q.id === selectedQuality);
        showOsd(formatTime(targetSecs));
        void restartSession({
          forceMethod: curQ?.forceMethod,
          maxHeight: curQ?.maxHeight,
          maxBitrateKbps: curQ?.maxBitrateKbps,
          startPositionSecs: targetSecs,
        });
      }
    },
    [
      bufferedEnd,
      qualityOptions,
      restartSession,
      selectedQuality,
      session.server_id,
      session.stream_type,
      showOsd,
      streamBaseOffset,
      switchingStream,
      totalDuration,
      wakeControls,
    ],
  );

  const handleReplayCurrent = useCallback(() => {
    setEndedOverlay(false);
    setAutoNextSecs(null);
    const v = videoRef.current;
    if (session.stream_type === 'hls' && streamBaseOffset > 1 && session.server_id !== 'fframes-studio') {
      const curQ = qualityOptions.find((q) => q.id === selectedQuality);
      void restartSession({
        forceMethod: curQ?.forceMethod,
        maxHeight: curQ?.maxHeight,
        maxBitrateKbps: curQ?.maxBitrateKbps,
        startPositionSecs: 0,
      });
      return;
    }
    if (v) {
      v.currentTime = 0;
      setCurrentTime(0);
      void v.play().catch(() => {});
    }
    showOsd(t.player.replayNow);
    wakeControls();
  }, [
    qualityOptions,
    restartSession,
    selectedQuality,
    session.server_id,
    session.stream_type,
    showOsd,
    streamBaseOffset,
    t.player.replayNow,
    wakeControls,
  ]);

  const handleVideoEnded = useCallback(() => {
    setPlaying(false);
    if (loop || endBehavior === 'replay') {
      handleReplayCurrent();
      return;
    }
    if (endBehavior === 'return_back') {
      onClose();
      return;
    }
    if (endBehavior === 'auto_next' && onPlayNext) {
      setEndedOverlay(true);
      setAutoNextSecs(5);
      return;
    }
    setEndedOverlay(true);
    setAutoNextSecs(null);
  }, [endBehavior, handleReplayCurrent, loop, onClose, onPlayNext]);

  // 自动播放下一个倒计时
  useEffect(() => {
    if (autoNextSecs === null) return;
    if (autoNextSecs <= 0) {
      setAutoNextSecs(null);
      setEndedOverlay(false);
      onPlayNext?.();
      return;
    }
    const timer = window.setTimeout(() => {
      setAutoNextSecs((s) => (s !== null ? s - 1 : null));
    }, 1000);
    return () => window.clearTimeout(timer);
  }, [autoNextSecs, onPlayNext]);

  // 进度条按住拖拽监听（同时兼容鼠标与触屏）
  useEffect(() => {
    if (draggingPct === null) return;
    const calcPct = (clientX: number) => {
      const bar = seekBarRef.current;
      if (!bar) return draggingPct;
      const rect = bar.getBoundingClientRect();
      if (rect.width <= 0) return draggingPct;
      return Math.min(1, Math.max(0, (clientX - rect.left) / rect.width));
    };
    const onMove = (e: PointerEvent) => {
      const pct = calcPct(e.clientX);
      setDraggingPct(pct);
      setHoverTime({ pct: pct * 100, secs: pct * totalDuration });
    };
    const onUp = (e: PointerEvent) => {
      const pct = calcPct(e.clientX);
      setDraggingPct(null);
      setHoverTime(null);
      seekTo(pct * totalDuration);
    };
    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', onUp);
    window.addEventListener('pointercancel', onUp);
    return () => {
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', onUp);
      window.removeEventListener('pointercancel', onUp);
    };
  }, [draggingPct, seekTo, totalDuration]);

  const togglePlay = useCallback(() => {
    const v = videoRef.current;
    if (!v) return;
    setEndedOverlay(false);
    setAutoNextSecs(null);
    if (v.paused || errorMsg) {
      // 若暂停过久导致后端会话/转码已失效，点击播放时自动在当前暂停秒数原地重建会话续播
      if (
        (jobExpiredRef.current || Boolean(v.error) || Boolean(errorMsg)) &&
        sessionRef.current.server_id !== 'fframes-studio'
      ) {
        jobExpiredRef.current = false;
        sessionRecoveryTriedRef.current = true;
        const curQ = qualityOptions.find((q) => q.id === selectedQuality);
        void restartSession({
          forceMethod: curQ?.forceMethod,
          maxHeight: curQ?.maxHeight,
          maxBitrateKbps: curQ?.maxBitrateKbps,
          startPositionSecs: effectiveTime,
        });
        wakeControls();
        return;
      }
      void v.play().catch(() => {
        if (sessionRef.current.server_id !== 'fframes-studio' && !sessionRecoveryTriedRef.current) {
          sessionRecoveryTriedRef.current = true;
          const curQ = qualityOptions.find((q) => q.id === selectedQuality);
          void restartSession({
            forceMethod: curQ?.forceMethod,
            maxHeight: curQ?.maxHeight,
            maxBitrateKbps: curQ?.maxBitrateKbps,
            startPositionSecs: effectiveTime,
          });
        }
      });
    } else {
      v.pause();
    }
    wakeControls();
  }, [effectiveTime, errorMsg, qualityOptions, restartSession, selectedQuality, wakeControls]);

  const seekRelative = useCallback(
    (delta: number) => {
      seekTo(effectiveTime + delta);
    },
    [effectiveTime, seekTo],
  );

  const toggleNativeFullscreen = useCallback(() => {
    const el = stageRef.current;
    if (!el) return;
    if (!document.fullscreenElement) {
      el.requestFullscreen?.().catch(() => {});
    } else {
      document.exitFullscreen?.().catch(() => {});
    }
  }, []);

  const toggleTheaterMode = useCallback(() => {
    if (document.fullscreenElement) {
      document.exitFullscreen?.().catch(() => {});
    }
    setDisplayMode((prev) => {
      const next = prev === 'theater' ? 'web_fullscreen' : 'theater';
      showOsd(next === 'theater' ? t.player.theaterMode : t.player.webFullscreen);
      return next;
    });
    wakeControls();
  }, [showOsd, t.player.theaterMode, t.player.webFullscreen, wakeControls]);

  const toggleWebFullscreen = useCallback(() => {
    if (document.fullscreenElement) {
      document.exitFullscreen?.().catch(() => {});
    }
    setDisplayMode((prev) => {
      const next = prev === 'web_fullscreen' ? 'theater' : 'web_fullscreen';
      showOsd(next === 'web_fullscreen' ? t.player.webFullscreen : t.player.theaterMode);
      return next;
    });
    wakeControls();
  }, [showOsd, t.player.theaterMode, t.player.webFullscreen, wakeControls]);

  const togglePiP = useCallback(() => {
    const v = videoRef.current;
    if (!v) return;
    if (document.pictureInPictureElement) {
      document.exitPictureInPicture?.().catch(() => {});
    } else if (v.requestPictureInPicture) {
      v.requestPictureInPicture().catch(() => {});
    }
  }, []);

  const captureSnapshot = useCallback(() => {
    const v = videoRef.current;
    if (!v || !v.videoWidth || !v.videoHeight) return;
    try {
      const canvas = document.createElement('canvas');
      canvas.width = v.videoWidth;
      canvas.height = v.videoHeight;
      const ctx = canvas.getContext('2d');
      if (!ctx) return;
      ctx.drawImage(v, 0, 0, canvas.width, canvas.height);
      const url = canvas.toDataURL('image/png');
      const a = document.createElement('a');
      a.href = url;
      const safeTitle = (item.title || 'snapshot').replace(/[^a-zA-Z0-9\u4e00-\u9fa5_-]+/g, '_');
      a.download = `${safeTitle}_${Math.floor(effectiveTime)}s.png`;
      a.click();
      showOsd(t.player.snapshotSaved);
    } catch {
      // ignore tainted canvas errors
    }
  }, [effectiveTime, item.title, showOsd, t.player.snapshotSaved]);

  useEffect(() => {
    const onFsChange = () => setIsNativeFullscreen(Boolean(document.fullscreenElement));
    document.addEventListener('fullscreenchange', onFsChange);
    return () => document.removeEventListener('fullscreenchange', onFsChange);
  }, []);

  // Keyboard shortcuts
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement) return;
      switch (e.key.toLowerCase()) {
        case ' ':
        case 'k':
          e.preventDefault();
          togglePlay();
          break;
        case 'arrowleft':
          e.preventDefault();
          seekRelative(-10);
          break;
        case 'arrowright':
          e.preventDefault();
          seekRelative(10);
          break;
        case 'arrowup':
          e.preventDefault();
          if (videoRef.current) {
            const next = Math.min(1, Number((volume + 0.1).toFixed(2)));
            videoRef.current.volume = next;
            setVolume(next);
            setMuted(false);
            showOsd(`${Math.round(next * 100)}%`);
          }
          break;
        case 'arrowdown':
          e.preventDefault();
          if (videoRef.current) {
            const next = Math.max(0, Number((volume - 0.1).toFixed(2)));
            videoRef.current.volume = next;
            setVolume(next);
            showOsd(`${Math.round(next * 100)}%`);
          }
          break;
        case 'm':
          if (videoRef.current) {
            const nextMuted = !muted;
            videoRef.current.muted = nextMuted;
            setMuted(nextMuted);
            showOsd(nextMuted ? 'Muted' : `${Math.round(volume * 100)}%`);
          }
          break;
        case 'f':
          toggleNativeFullscreen();
          break;
        case 't':
          toggleTheaterMode();
          break;
        case 'w':
          toggleWebFullscreen();
          break;
        case 'l':
          setLoop((prev) => {
            const next = !prev;
            showOsd(`${t.player.loopPlay.split(' ')[0]}: ${next ? t.player.on : t.player.off}`);
            return next;
          });
          break;
        case 'i':
          setShowStats((s) => !s);
          break;
        case 'c':
          if (selectedSubIdx != null) {
            setSelectedSubIdx(null);
          } else if (session.subtitles.length > 0) {
            const firstText = session.subtitles.find((s) => s.is_text_based);
            if (firstText) setSelectedSubIdx(firstText.stream_index);
          }
          break;
        case 'escape':
          if (!document.fullscreenElement) {
            if (popover !== 'none') {
              setPopover('none');
            } else {
              onClose();
            }
          }
          break;
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [
    muted,
    onClose,
    popover,
    seekRelative,
    selectedSubIdx,
    session.subtitles,
    showOsd,
    t.player.loopPlay,
    t.player.off,
    t.player.on,
    toggleNativeFullscreen,
    togglePlay,
    toggleTheaterMode,
    toggleWebFullscreen,
    volume,
  ]);

  const handleSelectSubtitle = (streamIndex: number | null) => {
    setPopover('none');
    if (streamIndex === null) {
      setSelectedSubIdx(null);
      if (session.decision.subtitle_mode === 'burn_in') {
        void restartSession({ subtitleStreamIndex: null, burnInSubtitle: false });
      }
      return;
    }
    const track = session.subtitles.find((s) => s.stream_index === streamIndex);
    if (!track) return;
    setSelectedSubIdx(streamIndex);
    if (!track.is_text_based) {
      void restartSession({ subtitleStreamIndex: streamIndex, burnInSubtitle: true });
    } else if (session.decision.subtitle_mode === 'burn_in') {
      void restartSession({ subtitleStreamIndex: streamIndex, burnInSubtitle: false });
    }
  };

  const handleSelectQuality = (optId: string) => {
    setSelectedQuality(optId);
    setPopover('none');
    const opt = qualityOptions.find((q) => q.id === optId);
    if (!opt) return;
    void restartSession({
      forceMethod: opt.forceMethod,
      maxHeight: opt.maxHeight,
      maxBitrateKbps: opt.maxBitrateKbps,
    });
  };

  const progressPct =
    draggingPct !== null
      ? draggingPct * 100
      : Math.min(100, Math.max(0, (effectiveTime / totalDuration) * 100));
  const bufferedPct = Math.min(
    100,
    Math.max(0, ((streamBaseOffset + bufferedEnd) / totalDuration) * 100),
  );

  const methodBadgeColor =
    session.decision.method === 'direct_play'
      ? 'bg-emerald-500/20 text-emerald-300 border-emerald-500/30'
      : session.decision.method === 'remux'
        ? 'bg-sky-500/20 text-sky-300 border-sky-500/30'
        : 'bg-amber-500/20 text-amber-300 border-amber-500/30';

  const methodLabel =
    session.decision.method === 'direct_play'
      ? 'Direct Play'
      : session.decision.method === 'remux'
        ? 'Remux'
        : `Transcode (${session.decision.acceleration.toUpperCase()})`;

  const clientHwCodecs = capabilities.video_codecs
    .filter((c) => c.supported && c.power_efficient)
    .map((c) => c.codec.toUpperCase())
    .join(', ');

  const isTheater = displayMode === 'theater' && !isNativeFullscreen;
  const videoObjectClass =
    fitMode === 'cover'
      ? 'object-cover'
      : fitMode === 'fill'
        ? 'object-fill'
        : 'object-contain';

  const hasCustomFilter = brightness !== 100 || contrast !== 100 || saturation !== 100;
  const videoStyle: React.CSSProperties = {
    filter: hasCustomFilter
      ? `brightness(${brightness}%) contrast(${contrast}%) saturate(${saturation}%)`
      : undefined,
    transform: mirror ? 'scaleX(-1)' : undefined,
  };

  const resetPicture = () => {
    setBrightness(100);
    setContrast(100);
    setSaturation(100);
    setMirror(false);
    setFitMode('contain');
  };

  return (
    <div
      className={
        isTheater
          ? 'fixed inset-0 z-50 overflow-y-auto bg-[#07090F]/95 backdrop-blur-md select-none'
          : 'fixed inset-0 z-50 flex flex-col bg-black select-none'
      }
    >
      {/* Wrapper for Theater Mode vs Full Viewport */}
      <div
        className={
          isTheater
            ? 'mx-auto flex w-full max-w-[1480px] flex-col gap-4 px-3 py-4 sm:px-6 sm:py-6'
            : 'relative flex h-full w-full flex-col'
        }
      >
        {/* Video Stage (target for native requestFullscreen) */}
        <div
          ref={stageRef}
          onMouseMove={wakeControls}
          onMouseLeave={() => playing && popover === 'none' && setControlsVisible(false)}
          className={
            isTheater
              ? 'relative aspect-video max-h-[76vh] w-full overflow-hidden rounded-2xl border border-white/12 bg-black shadow-[0_24px_80px_rgba(0,0,0,0.75)]'
              : 'relative flex h-full w-full flex-col bg-black'
          }
        >
          {/* Video Surface */}
          <video
            ref={videoRef}
            loop={session.stream_type === 'native' && (loop || endBehavior === 'replay')}
            style={videoStyle}
            onClick={() => {
              if (popover !== 'none') {
                setPopover('none');
              } else {
                togglePlay();
              }
            }}
            onDoubleClick={toggleNativeFullscreen}
            onPlay={() => {
              setPlaying(true);
              setBuffering(false);
              setEndedOverlay(false);
            }}
            onPause={() => setPlaying(false)}
            onEnded={handleVideoEnded}
            onWaiting={() => setBuffering(true)}
            onPlaying={() => {
              setBuffering(false);
              sessionRecoveryTriedRef.current = false;
              jobExpiredRef.current = false;
            }}
            onCanPlay={() => setBuffering(false)}
            onLoadedMetadata={(e) => {
              const d = e.currentTarget.duration;
              if (Number.isFinite(d) && d > 0 && session.stream_type === 'native') {
                setDuration(d);
              }
            }}
            onTimeUpdate={(e) => {
              const v = e.currentTarget;
              if (draggingPct === null) {
                setCurrentTime(v.currentTime);
              }
              if (v.buffered.length > 0) {
                setBufferedEnd(v.buffered.end(v.buffered.length - 1));
              }
            }}
            onError={() => {
              if (session.stream_type === 'native') {
                // 原画直通长暂停或电脑休眠导致底层 HTTP 长连接断开时，自动从当前秒数重连续播一次
                if (!sessionRecoveryTriedRef.current) {
                  sessionRecoveryTriedRef.current = true;
                  const resumeAt = currentTimeRef.current;
                  if (session.server_id !== 'fframes-studio') {
                    void restartSession({ startPositionSecs: resumeAt });
                    return;
                  }
                  const v = videoRef.current;
                  if (v) {
                    v.src = session.playback_url;
                    v.load();
                    const seekAfterReload = () => {
                      if (resumeAt > 0.5) v.currentTime = resumeAt;
                      void v.play().catch(() => {});
                      v.removeEventListener('loadedmetadata', seekAfterReload);
                    };
                    v.addEventListener('loadedmetadata', seekAfterReload);
                    return;
                  }
                }
                setErrorMsg(t.player.nativeError);
              }
            }}
            playsInline
            className={`h-full w-full ${videoObjectClass} cursor-pointer transition-transform duration-200`}
          />

          {/* Center OSD Toast Feedback */}
          {osdText && (
            <div className="pointer-events-none absolute left-1/2 top-1/2 z-30 -translate-x-1/2 -translate-y-1/2 rounded-xl border border-white/15 bg-black/75 px-4 py-2 text-sm font-medium text-white shadow-xl backdrop-blur-md">
              {osdText}
            </div>
          )}

          {/* Custom Precision WebVTT Subtitle Overlay (Complete Multi-line Support) */}
          {activeSubLines.length > 0 && (
            <div
              className={`pointer-events-none absolute inset-x-3 sm:inset-x-6 flex flex-col items-center text-center transition-all duration-200 ${
                controlsVisible ? 'bottom-24 sm:bottom-28' : 'bottom-6 sm:bottom-8'
              }`}
            >
              <div
                style={{
                  fontSize: `${
                    activeSubLines.length > 4 ? Math.max(14, subFontSize - 4) : subFontSize
                  }px`,
                  lineHeight: activeSubLines.length > 4 ? 1.3 : 1.42,
                }}
                className="cinema-subtitle max-h-[45vh] max-w-[94%] sm:max-w-5xl overflow-y-auto rounded-lg bg-black/55 px-4 py-1.5 font-medium text-white backdrop-blur-[2px] break-words"
              >
                {activeSubLines.map((line, i) => (
                  <div key={i} className="whitespace-pre-line break-words">
                    {line}
                  </div>
                ))}
              </div>
            </div>
          )}

          {/* Playback Ended / Auto-Next Countdown Overlay */}
          {endedOverlay && !errorMsg && (
            <div className="absolute inset-0 z-30 flex items-center justify-center bg-black/75 p-4 backdrop-blur-sm">
              <div className="w-full max-w-md rounded-2xl border border-white/15 bg-[#10141F]/95 p-6 text-center shadow-2xl space-y-4">
                <div className="text-sm font-semibold text-white">
                  {autoNextSecs !== null && nextTitle
                    ? t.player.upNextCountdown(nextTitle, autoNextSecs)
                    : t.player.playbackFinished}
                </div>
                <div className="flex flex-wrap items-center justify-center gap-2.5">
                  {onPlayNext && (
                    <button
                      type="button"
                      onClick={() => {
                        setAutoNextSecs(null);
                        setEndedOverlay(false);
                        onPlayNext();
                      }}
                      className="inline-flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-xl px-4 py-2 text-xs font-semibold smp-btn-primary"
                    >
                      <SkipForward className="h-3.5 w-3.5" />
                      {t.player.playNextNow}
                    </button>
                  )}
                  <button
                    type="button"
                    onClick={handleReplayCurrent}
                    className="inline-flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-xl border border-white/15 bg-white/10 px-4 py-2 text-xs font-medium text-white hover:bg-white/20 transition"
                  >
                    <RotateCcw className="h-3.5 w-3.5" />
                    {t.player.replayNow}
                  </button>
                  {autoNextSecs !== null ? (
                    <button
                      type="button"
                      onClick={() => setAutoNextSecs(null)}
                      className="inline-flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-xl border border-white/15 bg-white/5 px-3.5 py-2 text-xs text-slate-300 hover:bg-white/15 transition"
                    >
                      {t.player.cancelAutoNext}
                    </button>
                  ) : (
                    <button
                      type="button"
                      onClick={onClose}
                      className="inline-flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-xl border border-white/15 bg-white/5 px-3.5 py-2 text-xs text-slate-300 hover:bg-white/15 transition"
                    >
                      <ArrowLeft className="h-3.5 w-3.5" />
                      {t.player.returnToList}
                    </button>
                  )}
                </div>
              </div>
            </div>
          )}

          {/* Buffering / Switching Spinner */}
          {(buffering || switchingStream) && !errorMsg && (
            <div className="pointer-events-none absolute inset-0 flex items-center justify-center">
              <div className="flex items-center gap-3 rounded-2xl bg-black/65 px-5 py-3 backdrop-blur-md border border-white/10">
                <Loader2 className="h-5 w-5 animate-spin text-sky-400" />
                <span className="whitespace-nowrap text-sm text-slate-200">
                  {switchingStream ? t.player.switchingStream : t.player.buffering}
                </span>
              </div>
            </div>
          )}

          {/* Error Overlay */}
          {errorMsg && (
            <div className="absolute inset-0 z-30 flex items-center justify-center bg-black/75 p-4 sm:p-6">
              <div className="max-w-md rounded-2xl border border-red-500/30 bg-[#12151E] p-6 text-center shadow-2xl">
                <AlertCircle className="mx-auto mb-3 h-10 w-10 text-red-400" />
                <p className="mb-4 text-sm text-slate-200">{errorMsg}</p>
                <div className="flex flex-wrap justify-center gap-3">
                  {session.server_id !== 'fframes-studio' && (
                    <button
                      onClick={() => handleSelectQuality('1080p')}
                      className="whitespace-nowrap rounded-lg bg-sky-500 px-4 py-2 text-sm font-medium text-slate-950 hover:bg-sky-400 transition"
                    >
                      {t.player.retryTranscode}
                    </button>
                  )}
                  <button
                    onClick={onClose}
                    className="whitespace-nowrap rounded-lg bg-white/10 px-4 py-2 text-sm text-slate-200 hover:bg-white/20 transition"
                  >
                    {t.player.back}
                  </button>
                </div>
              </div>
            </div>
          )}

          {/* Playback Stats HUD */}
          {showStats && (
            <div className="absolute right-4 sm:right-6 top-16 sm:top-20 z-30 w-72 sm:w-80 max-w-[calc(100vw-2rem)] rounded-xl border border-white/15 bg-[#0B0E16]/90 p-4 text-xs text-slate-300 shadow-2xl backdrop-blur-md">
              <div className="mb-2 flex items-center justify-between gap-2 border-b border-white/10 pb-2">
                <span className="font-semibold text-white">{t.player.statsTitle}</span>
                <span
                  className={`whitespace-nowrap rounded-md border px-2 py-0.5 text-[11px] font-medium ${methodBadgeColor}`}
                >
                  {methodLabel}
                </span>
              </div>
              <dl className="space-y-1.5">
                <div className="flex justify-between gap-2">
                  <dt className="text-slate-400">{t.player.deliveryMethod}</dt>
                  <dd className="font-mono text-slate-100">
                    {session.stream_type === 'native' ? 'Native <video>' : 'Shaka HLS (MSE)'}
                  </dd>
                </div>
                <div className="flex justify-between gap-2">
                  <dt className="text-slate-400">{t.player.decisionReason}</dt>
                  <dd className="font-mono text-right text-sky-300">{session.decision.reason}</dd>
                </div>
                <div className="flex justify-between gap-2">
                  <dt className="text-slate-400">{t.player.serverHwAccel}</dt>
                  <dd className="font-mono text-slate-100">
                    {session.decision.acceleration}
                    {session.fallback_used ? ' (SW Fallback)' : ''}
                  </dd>
                </div>
                {session.decode_mode && (
                  <div className="flex justify-between gap-2">
                    <dt className="text-slate-400">Decode Mode</dt>
                    <dd className="font-mono text-amber-300">{session.decode_mode}</dd>
                  </div>
                )}
                <div className="flex justify-between gap-2">
                  <dt className="text-slate-400">{t.player.browserHwDecode}</dt>
                  <dd className="font-mono text-emerald-300">{clientHwCodecs || 'Software'}</dd>
                </div>
                <div className="flex justify-between gap-2">
                  <dt className="text-slate-400">{t.player.subtitleMode}</dt>
                  <dd className="font-mono text-slate-100">
                    {session.decision.subtitle_mode}{' '}
                    {subOffset !== 0 ? `(${subOffset > 0 ? '+' : ''}${subOffset}s)` : ''}
                  </dd>
                </div>
                <div className="flex justify-between gap-2">
                  <dt className="text-slate-400">Session ID</dt>
                  <dd className="font-mono text-[10px] text-slate-400">
                    {session.session_id.slice(0, 8)}
                  </dd>
                </div>
              </dl>
              <p className="mt-2.5 border-t border-white/10 pt-2 text-[11px] leading-relaxed text-slate-400">
                {session.decision.explanation}
              </p>
            </div>
          )}

          {/* Top Gradient Header */}
          <div
            className={`absolute inset-x-0 top-0 z-20 flex items-center justify-between gap-3 bg-gradient-to-b from-black/85 via-black/45 to-transparent px-4 py-3 sm:px-6 sm:py-4 transition-opacity duration-300 ${
              controlsVisible ? 'opacity-100' : 'pointer-events-none opacity-0'
            }`}
          >
            <div className="flex items-center gap-3 sm:gap-4 min-w-0">
              <button
                onClick={onClose}
                className="flex h-9 w-9 sm:h-10 sm:w-10 shrink-0 items-center justify-center rounded-full bg-white/10 text-white hover:bg-white/20 transition backdrop-blur-sm"
                title={`${t.player.back} (Esc)`}
              >
                <ArrowLeft className="h-5 w-5" />
              </button>
              <div className="min-w-0">
                <h1 className="truncate text-sm sm:text-base font-semibold text-white">
                  {item.series_name ? `${item.series_name} · ${item.title}` : item.title}
                </h1>
                <div className="mt-0.5 flex flex-wrap items-center gap-1.5 text-xs text-slate-300">
                  <span
                    className={`whitespace-nowrap rounded border px-1.5 py-0.5 text-[10px] sm:text-[11px] font-medium ${methodBadgeColor}`}
                  >
                    {methodLabel}
                  </span>
                  {session.stream_type === 'hls' && (
                    <span className="whitespace-nowrap text-[11px] text-slate-400">Shaka MSE</span>
                  )}
                  {loop && (
                    <span className="whitespace-nowrap rounded bg-white/15 px-1.5 py-0.5 text-[10px] text-white">
                      Loop
                    </span>
                  )}
                </div>
              </div>
            </div>

            <div className="flex items-center gap-1.5 shrink-0">
              <button
                onClick={captureSnapshot}
                className="hidden sm:flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-lg bg-white/10 px-2.5 py-1.5 text-xs font-medium text-slate-200 hover:bg-white/20 transition"
                title={t.player.snapshot}
              >
                <Camera className="h-3.5 w-3.5 shrink-0" />
              </button>
              <button
                onClick={() => setShowStats((s) => !s)}
                className={`flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-lg px-2.5 sm:px-3 py-1.5 text-xs font-medium transition ${
                  showStats
                    ? 'bg-sky-500/25 text-sky-300 border border-sky-500/40'
                    : 'bg-white/10 text-slate-200 hover:bg-white/20'
                }`}
                title={`${t.player.statsButton} (I)`}
              >
                <Activity className="h-3.5 w-3.5 shrink-0" />
                <span className="hidden sm:inline">{t.player.statsButton}</span>
              </button>
            </div>
          </div>

          {/* Bottom Controls Bar */}
          <div
            className={`absolute inset-x-0 bottom-0 z-20 bg-gradient-to-t from-black/92 via-black/60 to-transparent px-3 pb-3 pt-12 sm:px-6 sm:pb-5 sm:pt-14 transition-opacity duration-300 ${
              controlsVisible ? 'opacity-100' : 'pointer-events-none opacity-0'
            }`}
          >
            {/* Interactive Drag-to-Seek Progress Bar (Mouse & Touch) */}
            <div
              ref={seekBarRef}
              className="group relative mb-2.5 sm:mb-3 flex h-6 cursor-pointer touch-none items-center"
              onPointerMove={(e) => {
                if (draggingPct !== null) return;
                const rect = e.currentTarget.getBoundingClientRect();
                const pct = Math.min(1, Math.max(0, (e.clientX - rect.left) / rect.width));
                setHoverTime({ pct: pct * 100, secs: pct * totalDuration });
              }}
              onPointerLeave={() => {
                if (draggingPct === null) setHoverTime(null);
              }}
              onPointerDown={(e) => {
                e.preventDefault();
                const rect = e.currentTarget.getBoundingClientRect();
                const pct = Math.min(1, Math.max(0, (e.clientX - rect.left) / rect.width));
                setDraggingPct(pct);
                setHoverTime({ pct: pct * 100, secs: pct * totalDuration });
                wakeControls();
              }}
            >
              {hoverTime && (
                <div
                  style={{ left: `${hoverTime.pct}%` }}
                  className="pointer-events-none absolute -top-8 -translate-x-1/2 rounded bg-black/85 px-2 py-0.5 font-mono text-xs text-white shadow"
                >
                  {formatTime(hoverTime.secs)}
                </div>
              )}
              <div className="h-1.5 w-full overflow-hidden rounded-full bg-white/20 group-hover:h-2 transition-all">
                <div className="h-full bg-white/35" style={{ width: `${bufferedPct}%` }} />
                <div
                  className="relative -mt-1.5 group-hover:-mt-2 h-full"
                  style={{ width: `${progressPct}%`, backgroundColor: 'var(--smp-accent)' }}
                />
              </div>
              <div
                style={{ left: `${progressPct}%` }}
                className={`pointer-events-none absolute h-3.5 w-3.5 -translate-x-1/2 rounded-full bg-white shadow transition-opacity ${
                  draggingPct !== null ? 'opacity-100 scale-125' : 'opacity-0 group-hover:opacity-100'
                }`}
              />
            </div>

            {/* Control Buttons Row */}
            <div className="flex items-center justify-between gap-2">
              {/* Left Playback Controls */}
              <div className="flex items-center gap-1 sm:gap-2 min-w-0">
                {onPlayPrev && (
                  <button
                    onClick={onPlayPrev}
                    className="flex shrink-0 rounded-lg p-2 text-slate-200 hover:bg-white/10 transition"
                    title={prevTitle ? `${t.player.prevVideo}: ${prevTitle}` : t.player.prevVideo}
                  >
                    <SkipBack className="h-4 w-4" />
                  </button>
                )}
                <button
                  onClick={togglePlay}
                  className="flex h-9 w-9 sm:h-10 sm:w-10 shrink-0 items-center justify-center rounded-full bg-white text-slate-950 hover:bg-sky-200 transition"
                  title={t.player.playPause}
                >
                  {playing ? <Pause className="h-4 w-4 sm:h-5 sm:w-5" /> : <Play className="h-4 w-4 sm:h-5 sm:w-5 ml-0.5" />}
                </button>
                {onPlayNext && (
                  <button
                    onClick={onPlayNext}
                    className="flex shrink-0 rounded-lg p-2 text-slate-200 hover:bg-white/10 transition"
                    title={nextTitle ? `${t.player.nextVideo}: ${nextTitle}` : t.player.nextVideo}
                  >
                    <SkipForward className="h-4 w-4" />
                  </button>
                )}
                <button
                  onClick={handleReplayCurrent}
                  className="hidden md:flex shrink-0 rounded-lg p-2 text-slate-200 hover:bg-white/10 transition"
                  title={t.player.replayNow}
                >
                  <RotateCcw className="h-4 w-4" />
                </button>
                <button
                  onClick={() => seekRelative(-10)}
                  className="hidden sm:flex shrink-0 rounded-lg p-2 text-slate-200 hover:bg-white/10 transition"
                  title={t.player.rewind10}
                >
                  <Rewind className="h-4 w-4 sm:h-5 sm:w-5" />
                </button>
                <button
                  onClick={() => seekRelative(10)}
                  className="hidden sm:flex shrink-0 rounded-lg p-2 text-slate-200 hover:bg-white/10 transition"
                  title={t.player.forward10}
                >
                  <FastForward className="h-4 w-4 sm:h-5 sm:w-5" />
                </button>

                {/* Volume */}
                <div className="flex items-center gap-1.5 shrink-0">
                  <button
                    onClick={() => {
                      if (videoRef.current) {
                        videoRef.current.muted = !muted;
                        setMuted(!muted);
                      }
                    }}
                    className="rounded-lg p-1.5 sm:p-2 text-slate-200 hover:bg-white/10 transition"
                    title={t.player.mute}
                  >
                    {muted || volume === 0 ? (
                      <VolumeX className="h-4 w-4 sm:h-5 sm:w-5" />
                    ) : (
                      <Volume2 className="h-4 w-4 sm:h-5 sm:w-5" />
                    )}
                  </button>
                  <input
                    type="range"
                    min={0}
                    max={1}
                    step={0.05}
                    value={muted ? 0 : volume}
                    onChange={(e) => {
                      const val = Number(e.target.value);
                      setVolume(val);
                      setMuted(val === 0);
                      if (videoRef.current) {
                        videoRef.current.volume = val;
                        videoRef.current.muted = val === 0;
                      }
                    }}
                    className="hidden md:block w-20 cursor-pointer"
                    style={{ accentColor: 'var(--smp-accent)' }}
                  />
                </div>

                <span className="smp-tabular ml-1 whitespace-nowrap font-mono text-[11px] sm:text-xs text-slate-300">
                  {formatTime(effectiveTime)} <span className="text-slate-500">/</span>{' '}
                  {formatTime(totalDuration)}
                </span>
              </div>

              {/* Right Controls & Mainstream Mode Toggles */}
              <div className="relative flex items-center gap-0.5 sm:gap-1 shrink-0">
                {/* Subtitle Popover */}
                <div className="relative">
                  <button
                    type="button"
                    aria-expanded={popover === 'subtitles'}
                    aria-label={t.player.subtitles}
                    onClick={() => setPopover(popover === 'subtitles' ? 'none' : 'subtitles')}
                    className={`flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-lg px-2 py-2 text-xs font-medium transition ${
                      selectedSubIdx != null
                        ? 'smp-accent-soft'
                        : 'text-slate-200 hover:bg-white/10'
                    }`}
                    title={`${t.player.subtitles} (C)`}
                  >
                    <Captions className="h-4 w-4 shrink-0" aria-hidden="true" />
                    <span className="hidden xl:inline">{t.player.subtitles}</span>
                  </button>

                  {popover === 'subtitles' && (
                    <div className="absolute bottom-12 right-0 z-30 w-72 max-w-[calc(100vw-2rem)] rounded-xl border border-white/15 bg-[#10141F]/95 p-3 shadow-2xl backdrop-blur-md">
                      <div className="mb-2 flex items-center justify-between text-xs font-semibold text-white">
                        <span>{t.player.subtitleTracks}</span>
                        {subLoading && <Loader2 className="h-3.5 w-3.5 animate-spin smp-accent-text" />}
                      </div>
                      <div className="max-h-40 space-y-1 overflow-y-auto">
                        <button
                          type="button"
                          onClick={() => handleSelectSubtitle(null)}
                          className={`w-full rounded-lg px-2.5 py-1.5 text-left text-xs transition ${
                            selectedSubIdx == null
                              ? 'smp-accent-soft font-medium'
                              : 'text-slate-300 hover:bg-white/10'
                          }`}
                        >
                          {t.player.subtitlesOff}
                        </button>
                        {session.subtitles.map((s) => (
                          <button
                            type="button"
                            key={s.stream_index}
                            onClick={() => handleSelectSubtitle(s.stream_index)}
                            className={`flex w-full items-center justify-between rounded-lg px-2.5 py-1.5 text-left text-xs transition ${
                              selectedSubIdx === s.stream_index
                                ? 'smp-accent-soft font-medium'
                                : 'text-slate-300 hover:bg-white/10'
                            }`}
                          >
                            <span className="truncate">
                              {s.title || s.language || t.detail.trackLabel(s.stream_index)}
                            </span>
                            <span className="ml-2 shrink-0 rounded bg-white/10 px-1.5 py-0.5 text-[10px] uppercase text-slate-300">
                              {s.codec}
                              {!s.is_text_based ? t.player.burnInBadge : ''}
                            </span>
                          </button>
                        ))}
                      </div>

                      <div className="mt-3 space-y-2 border-t border-white/10 pt-2.5 text-xs">
                        <div className="flex items-center justify-between">
                          <span className="text-slate-400">{t.player.subOffset}</span>
                          <div className="flex items-center gap-1.5">
                            <button
                              type="button"
                              onClick={() => setSubOffset((o) => Number((o - 0.25).toFixed(2)))}
                              className="rounded bg-white/10 px-2 py-0.5 hover:bg-white/20"
                            >
                              -0.25s
                            </button>
                            <button
                              type="button"
                              onClick={() => setSubOffset(0)}
                              className="smp-tabular min-w-12 text-center font-mono smp-accent-text"
                              title={t.player.subOffsetReset}
                            >
                              {subOffset >= 0 ? `+${subOffset}s` : `${subOffset}s`}
                            </button>
                            <button
                              type="button"
                              onClick={() => setSubOffset((o) => Number((o + 0.25).toFixed(2)))}
                              className="rounded bg-white/10 px-2 py-0.5 hover:bg-white/20"
                            >
                              +0.25s
                            </button>
                          </div>
                        </div>
                        <div className="flex items-center justify-between">
                          <span className="text-slate-400">{t.player.subFontSize}</span>
                          <div className="flex items-center gap-1.5">
                            <button
                              type="button"
                              onClick={() => setSubFontSize((s) => Math.max(14, s - 2))}
                              className="rounded bg-white/10 px-2 py-0.5 hover:bg-white/20"
                            >
                              A-
                            </button>
                            <span className="smp-tabular min-w-10 text-center font-mono">{subFontSize}px</span>
                            <button
                              type="button"
                              onClick={() => setSubFontSize((s) => Math.min(40, s + 2))}
                              className="rounded bg-white/10 px-2 py-0.5 hover:bg-white/20"
                            >
                              A+
                            </button>
                          </div>
                        </div>
                        <div className="flex items-center justify-between">
                          <span className="text-slate-400">{t.player.subDisplayMode}</span>
                          <div className="flex items-center gap-1">
                            <button
                              type="button"
                              aria-pressed={!subCompact}
                              onClick={() => setSubCompact(false)}
                              className={`whitespace-nowrap rounded px-2 py-0.5 text-[11px] transition ${
                                !subCompact
                                  ? 'smp-accent-soft font-medium'
                                  : 'bg-white/10 text-slate-300 hover:bg-white/20'
                              }`}
                            >
                              {t.player.subModeFull}
                            </button>
                            <button
                              type="button"
                              aria-pressed={subCompact}
                              onClick={() => setSubCompact(true)}
                              className={`whitespace-nowrap rounded px-2 py-0.5 text-[11px] transition ${
                                subCompact
                                  ? 'smp-accent-soft font-medium'
                                  : 'bg-white/10 text-slate-300 hover:bg-white/20'
                              }`}
                            >
                              {t.player.subModeCompact}
                            </button>
                          </div>
                        </div>
                      </div>
                    </div>
                  )}
                </div>

                {/* Audio Track Popover */}
                {session.audio_tracks.length > 0 && (
                  <div className="relative">
                    <button
                      type="button"
                      aria-expanded={popover === 'audio'}
                      aria-label={t.player.audioSelect}
                      onClick={() => setPopover(popover === 'audio' ? 'none' : 'audio')}
                      className="flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-lg px-2 py-2 text-xs font-medium text-slate-200 hover:bg-white/10 transition"
                      title={t.player.audioSelect}
                    >
                      <AudioLines className="h-4 w-4 shrink-0" aria-hidden="true" />
                      <span className="hidden xl:inline">{t.player.audio}</span>
                    </button>
                    {popover === 'audio' && (
                      <div className="absolute bottom-12 right-0 z-30 w-64 max-w-[calc(100vw-2rem)] rounded-xl border border-white/15 bg-[#10141F]/95 p-3 shadow-2xl backdrop-blur-md">
                        <div className="mb-2 text-xs font-semibold text-white">
                          {t.player.audioSelect}
                        </div>
                        <div className="space-y-1">
                          {session.audio_tracks.map((a) => (
                            <button
                              type="button"
                              key={a.index}
                              onClick={() => {
                                setPopover('none');
                                void restartSession({ audioStreamIndex: a.index });
                              }}
                              className={`flex w-full items-center justify-between rounded-lg px-2.5 py-1.5 text-left text-xs transition ${
                                session.decision.selected_audio_stream_index === a.index
                                  ? 'smp-accent-soft font-medium'
                                  : 'text-slate-300 hover:bg-white/10'
                              }`}
                            >
                              <span className="truncate">
                                {a.title || a.language || t.detail.trackLabel(a.index)}
                              </span>
                              <span className="ml-2 shrink-0 text-[10px] uppercase text-slate-400">
                                {a.codec} {a.channels ? `${a.channels}ch` : ''}
                              </span>
                            </button>
                          ))}
                        </div>
                      </div>
                    )}
                  </div>
                )}

                {/* Playback Speed */}
                <div className="relative">
                  <button
                    type="button"
                    aria-expanded={popover === 'speed'}
                    aria-label={t.player.speed}
                    onClick={() => setPopover(popover === 'speed' ? 'none' : 'speed')}
                    className="flex shrink-0 items-center gap-1 whitespace-nowrap rounded-lg px-2 py-2 text-xs font-medium text-slate-200 hover:bg-white/10 transition"
                    title={t.player.speed}
                  >
                    <Gauge className="h-4 w-4 shrink-0" aria-hidden="true" />
                    <span className="smp-tabular">{speed}x</span>
                  </button>
                  {popover === 'speed' && (
                    <div className="absolute bottom-12 right-0 z-30 w-36 rounded-xl border border-white/15 bg-[#10141F]/95 p-2 shadow-2xl backdrop-blur-md">
                      {SPEEDS.map((sp) => (
                        <button
                          type="button"
                          key={sp}
                          onClick={() => {
                            setSpeed(sp);
                            if (videoRef.current) videoRef.current.playbackRate = sp;
                            setPopover('none');
                            showOsd(`${sp}x`);
                          }}
                          className={`w-full whitespace-nowrap rounded-lg px-2.5 py-1.5 text-left text-xs transition ${
                            speed === sp
                              ? 'smp-accent-soft font-medium'
                              : 'text-slate-300 hover:bg-white/10'
                          }`}
                        >
                          {sp}x {sp === 1 ? t.player.normalSpeed : ''}
                        </button>
                      ))}
                    </div>
                  )}
                </div>

                {/* Quality / Mode Popover (only for server streams) */}
                {session.server_id !== 'fframes-studio' && (
                  <div className="relative">
                    <button
                      type="button"
                      aria-expanded={popover === 'quality'}
                      aria-label={t.player.qualityMode}
                      onClick={() => setPopover(popover === 'quality' ? 'none' : 'quality')}
                      className="flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-lg px-2 py-2 text-xs font-medium text-slate-200 hover:bg-white/10 transition"
                      title={t.player.qualityMode}
                    >
                      <Settings2 className="h-4 w-4 shrink-0" aria-hidden="true" />
                      <span className="hidden xl:inline">{t.player.quality}</span>
                    </button>
                    {popover === 'quality' && (
                      <div className="absolute bottom-12 right-0 z-30 w-52 rounded-xl border border-white/15 bg-[#10141F]/95 p-2.5 shadow-2xl backdrop-blur-md">
                        <div className="mb-1.5 px-1 text-xs font-semibold text-white">
                          {t.player.qualityMode}
                        </div>
                        <div className="space-y-1">
                          {qualityOptions.map((q) => (
                            <button
                              type="button"
                              key={q.id}
                              onClick={() => handleSelectQuality(q.id)}
                              className={`w-full whitespace-nowrap rounded-lg px-2.5 py-1.5 text-left text-xs transition ${
                                selectedQuality === q.id
                                  ? 'smp-accent-soft font-medium'
                                  : 'text-slate-300 hover:bg-white/10'
                              }`}
                            >
                              {q.label}
                            </button>
                          ))}
                        </div>
                      </div>
                    )}
                  </div>
                )}

                {/* Mainstream Playback Settings Popover (Aspect, Loop, Mirror, Picture Adjust) */}
                <div className="relative">
                  <button
                    type="button"
                    aria-expanded={popover === 'settings'}
                    aria-label={t.player.playerSettings}
                    onClick={() => setPopover(popover === 'settings' ? 'none' : 'settings')}
                    className={`flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-lg p-2 text-xs font-medium transition ${
                      popover === 'settings' || loop || mirror || hasCustomFilter || fitMode !== 'contain'
                        ? 'smp-accent-soft'
                        : 'text-slate-200 hover:bg-white/10'
                    }`}
                    title={t.player.playerSettings}
                  >
                    <SlidersHorizontal className="h-4 w-4 shrink-0" aria-hidden="true" />
                  </button>

                  {popover === 'settings' && (
                    <div className="absolute bottom-12 right-0 z-30 w-72 max-w-[calc(100vw-2rem)] rounded-xl border border-white/15 bg-[#10141F]/95 p-3.5 text-xs text-slate-200 shadow-2xl backdrop-blur-md space-y-3">
                      <div className="flex items-center justify-between border-b border-white/10 pb-2">
                        <span className="font-semibold text-white">{t.player.playerSettings}</span>
                        <button
                          type="button"
                          onClick={resetPicture}
                          className="flex items-center gap-1 whitespace-nowrap text-[11px] smp-accent-text hover:underline"
                        >
                          <RotateCcw className="h-3 w-3" aria-hidden="true" />
                          {t.player.resetAdjust}
                        </button>
                      </div>

                      {/* Aspect / Fit Mode */}
                      <div>
                        <div className="mb-1.5 text-[11px] text-slate-400">
                          {t.player.aspectRatio}
                        </div>
                        <div className="grid grid-cols-3 gap-1">
                          {(
                            [
                              { id: 'contain', label: t.player.fitContain },
                              { id: 'cover', label: t.player.fitCover },
                              { id: 'fill', label: t.player.fitFill },
                            ] as const
                          ).map((opt) => (
                            <button
                              type="button"
                              key={opt.id}
                              aria-pressed={fitMode === opt.id}
                              onClick={() => {
                                setFitMode(opt.id);
                                showOsd(opt.label);
                              }}
                              className={`whitespace-nowrap rounded-lg px-2 py-1.5 text-[11px] font-medium transition ${
                                fitMode === opt.id
                                  ? 'smp-accent-soft border smp-accent-ring'
                                  : 'bg-white/5 text-slate-300 hover:bg-white/10'
                              }`}
                            >
                              {opt.label}
                            </button>
                          ))}
                        </div>
                      </div>

                      {/* End of Video Behavior (Auto Next / Replay / Return Back / Stay) */}
                      <div>
                        <div className="mb-1.5 text-[11px] text-slate-400">
                          {t.player.endBehavior}
                        </div>
                        <div className="grid grid-cols-2 gap-1">
                          {(
                            [
                              { id: 'auto_next', label: t.player.endAutoNext },
                              { id: 'replay', label: t.player.endReplay },
                              { id: 'return_back', label: t.player.endReturn },
                              { id: 'stay', label: t.player.endStay },
                            ] as { id: EndBehavior; label: string }[]
                          ).map((opt) => (
                            <button
                              type="button"
                              key={opt.id}
                              aria-pressed={endBehavior === opt.id}
                              onClick={() => {
                                setEndBehavior(opt.id);
                                setLoop(opt.id === 'replay');
                                showOsd(`${t.player.endBehavior}: ${opt.label}`);
                              }}
                              className={`whitespace-nowrap rounded-lg px-2 py-1.5 text-[11px] font-medium transition ${
                                endBehavior === opt.id
                                  ? 'smp-accent-soft border smp-accent-ring'
                                  : 'bg-white/5 text-slate-300 hover:bg-white/10'
                              }`}
                            >
                              {opt.label}
                            </button>
                          ))}
                        </div>
                      </div>

                      {/* Loop & Mirror Toggles */}
                      <div className="grid grid-cols-2 gap-1.5">
                        <button
                          type="button"
                          aria-pressed={loop}
                          onClick={() =>
                            setLoop((v) => {
                              const next = !v;
                              if (next) setEndBehavior('replay');
                              else if (endBehavior === 'replay') setEndBehavior('auto_next');
                              return next;
                            })
                          }
                          className={`flex items-center justify-center gap-1.5 whitespace-nowrap rounded-lg px-2.5 py-1.5 text-[11px] font-medium transition ${
                            loop
                              ? 'smp-accent-soft border smp-accent-ring'
                              : 'bg-white/5 text-slate-300 hover:bg-white/10'
                          }`}
                        >
                          <Repeat className="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
                          {t.player.loopPlay.split(' ')[0]}: {loop ? t.player.on : t.player.off}
                        </button>
                        <button
                          type="button"
                          aria-pressed={mirror}
                          onClick={() => setMirror((v) => !v)}
                          className={`flex items-center justify-center gap-1.5 whitespace-nowrap rounded-lg px-2.5 py-1.5 text-[11px] font-medium transition ${
                            mirror
                              ? 'smp-accent-soft border smp-accent-ring'
                              : 'bg-white/5 text-slate-300 hover:bg-white/10'
                          }`}
                        >
                          <FlipHorizontal2 className="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
                          {t.player.mirrorFlip}
                        </button>
                      </div>

                      {/* Picture Sliders */}
                      <div className="space-y-2 border-t border-white/10 pt-2.5">
                        <div className="text-[11px] text-slate-400">{t.player.videoAdjust}</div>
                        <label className="flex items-center justify-between gap-3">
                          <span className="w-12 shrink-0 text-[11px] text-slate-300">
                            {t.player.brightness}
                          </span>
                          <input
                            type="range"
                            min={50}
                            max={150}
                            value={brightness}
                            onChange={(e) => setBrightness(Number(e.target.value))}
                            className="flex-1 cursor-pointer"
                            style={{ accentColor: 'var(--smp-accent)' }}
                          />
                          <span className="smp-tabular w-9 text-right font-mono text-[10px] text-slate-400">
                            {brightness}%
                          </span>
                        </label>
                        <label className="flex items-center justify-between gap-3">
                          <span className="w-12 shrink-0 text-[11px] text-slate-300">
                            {t.player.contrast}
                          </span>
                          <input
                            type="range"
                            min={50}
                            max={150}
                            value={contrast}
                            onChange={(e) => setContrast(Number(e.target.value))}
                            className="flex-1 cursor-pointer"
                            style={{ accentColor: 'var(--smp-accent)' }}
                          />
                          <span className="smp-tabular w-9 text-right font-mono text-[10px] text-slate-400">
                            {contrast}%
                          </span>
                        </label>
                        <label className="flex items-center justify-between gap-3">
                          <span className="w-12 shrink-0 text-[11px] text-slate-300">
                            {t.player.saturation}
                          </span>
                          <input
                            type="range"
                            min={0}
                            max={200}
                            value={saturation}
                            onChange={(e) => setSaturation(Number(e.target.value))}
                            className="flex-1 cursor-pointer"
                            style={{ accentColor: 'var(--smp-accent)' }}
                          />
                          <span className="smp-tabular w-9 text-right font-mono text-[10px] text-slate-400">
                            {saturation}%
                          </span>
                        </label>
                      </div>
                    </div>
                  )}
                </div>

                {/* Divider */}
                <div className="mx-0.5 hidden h-4 w-px bg-white/15 sm:block" />

                {/* Picture-in-Picture */}
                <button
                  type="button"
                  onClick={togglePiP}
                  aria-label={t.player.pip}
                  className="hidden sm:flex shrink-0 rounded-lg p-2 text-slate-200 hover:bg-white/10 transition"
                  title={t.player.pip}
                >
                  <PictureInPicture2 className="h-4 w-4" aria-hidden="true" />
                </button>

                {/* Theater Mode (影院模式) */}
                <button
                  type="button"
                  onClick={toggleTheaterMode}
                  aria-pressed={isTheater}
                  aria-label={isTheater ? t.player.exitTheaterMode : t.player.theaterMode}
                  className={`flex shrink-0 rounded-lg p-2 transition ${
                    isTheater
                      ? 'smp-accent-soft'
                      : 'text-slate-200 hover:bg-white/10'
                  }`}
                  title={isTheater ? t.player.exitTheaterMode : t.player.theaterMode}
                >
                  <RectangleHorizontal className="h-4 w-4" aria-hidden="true" />
                </button>

                {/* Web Fullscreen (网页全屏) */}
                <button
                  type="button"
                  onClick={toggleWebFullscreen}
                  aria-pressed={displayMode === 'web_fullscreen' && !isNativeFullscreen}
                  className={`flex shrink-0 rounded-lg p-2 transition ${
                    displayMode === 'web_fullscreen' && !isNativeFullscreen
                      ? 'smp-accent-soft'
                      : 'text-slate-200 hover:bg-white/10'
                  }`}
                  title={
                    displayMode === 'web_fullscreen' && !isNativeFullscreen
                      ? t.player.exitWebFullscreen
                      : t.player.webFullscreen
                  }
                >
                  <Monitor className="h-4 w-4" />
                </button>

                {/* Native OS Fullscreen (全屏) */}
                <button
                  onClick={toggleNativeFullscreen}
                  className={`flex shrink-0 rounded-lg p-2 transition ${
                    isNativeFullscreen
                      ? 'bg-sky-500/25 text-sky-300'
                      : 'text-slate-200 hover:bg-white/10'
                  }`}
                  title={isNativeFullscreen ? t.player.exitFullscreen : t.player.fullscreen}
                >
                  {isNativeFullscreen ? (
                    <Minimize className="h-4 w-4" />
                  ) : (
                    <Maximize className="h-4 w-4" />
                  )}
                </button>
              </div>
            </div>
          </div>
        </div>

        {/* Theater Mode Sleek Cinema Info & Quick Control Strip */}
        {isTheater && (
          <div className="rounded-2xl border border-white/10 bg-[#101420]/95 p-4 sm:p-5 text-slate-200 shadow-xl">
            <div className="flex flex-wrap items-start justify-between gap-4">
              <div className="min-w-0 flex-1 space-y-1.5">
                <div className="flex flex-wrap items-center gap-2">
                  <span className="whitespace-nowrap rounded-full bg-sky-500/20 px-2.5 py-0.5 text-[11px] font-medium text-sky-300">
                    {t.player.theaterNowPlaying}
                  </span>
                  <span
                    className={`whitespace-nowrap rounded-md border px-2 py-0.5 text-[11px] font-medium ${methodBadgeColor}`}
                  >
                    {methodLabel}
                  </span>
                  {item.year && <span className="text-xs text-slate-400">{item.year}</span>}
                </div>
                <h2 className="text-base sm:text-lg font-bold text-white">
                  {item.series_name ? `${item.series_name} · ${item.title}` : item.title}
                </h2>
                {item.overview && (
                  <p className="max-w-3xl text-xs leading-relaxed text-slate-400">
                    {item.overview}
                  </p>
                )}
              </div>

              {/* Quick Mode & Control Buttons (all nowrap, clean) */}
              <div className="flex flex-wrap items-center gap-2 shrink-0">
                <button
                  onClick={toggleWebFullscreen}
                  className="inline-flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-xl border border-white/12 bg-white/8 px-3 py-2 text-xs font-medium text-white hover:bg-white/15 transition"
                >
                  <Monitor className="h-3.5 w-3.5" />
                  {t.player.webFullscreen}
                </button>
                <button
                  onClick={toggleNativeFullscreen}
                  className="inline-flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-xl bg-sky-400 px-3.5 py-2 text-xs font-semibold text-slate-950 hover:bg-sky-300 transition"
                >
                  <Maximize className="h-3.5 w-3.5" />
                  {t.player.fullscreen}
                </button>
                <button
                  onClick={() => setLoop((v) => !v)}
                  className={`inline-flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-xl border px-3 py-2 text-xs font-medium transition ${
                    loop
                      ? 'border-sky-400/40 bg-sky-500/20 text-sky-200'
                      : 'border-white/12 bg-white/8 text-slate-300 hover:bg-white/15'
                  }`}
                >
                  <Repeat className="h-3.5 w-3.5" />
                  {t.player.loopPlay}
                </button>
                <button
                  onClick={captureSnapshot}
                  className="inline-flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-xl border border-white/12 bg-white/8 px-3 py-2 text-xs font-medium text-slate-300 hover:bg-white/15 transition"
                >
                  <Camera className="h-3.5 w-3.5" />
                  {t.player.snapshot}
                </button>
              </div>
            </div>

            {/* Compact Shortcut Reference Strip */}
            <div className="mt-4 flex flex-wrap items-center gap-x-4 gap-y-1.5 border-t border-white/10 pt-3 text-[11px] text-slate-400">
              <span className="font-medium text-slate-300">{t.player.shortcutsTitle}:</span>
              <span><kbd className="rounded bg-white/10 px-1.5 py-0.5 font-mono text-slate-200">Space</kbd> Play/Pause</span>
              <span><kbd className="rounded bg-white/10 px-1.5 py-0.5 font-mono text-slate-200">←/→</kbd> ±10s</span>
              <span><kbd className="rounded bg-white/10 px-1.5 py-0.5 font-mono text-slate-200">T</kbd> Theater</span>
              <span><kbd className="rounded bg-white/10 px-1.5 py-0.5 font-mono text-slate-200">W</kbd> Web FS</span>
              <span><kbd className="rounded bg-white/10 px-1.5 py-0.5 font-mono text-slate-200">F</kbd> Fullscreen</span>
              <span><kbd className="rounded bg-white/10 px-1.5 py-0.5 font-mono text-slate-200">L</kbd> Loop</span>
              <span><kbd className="rounded bg-white/10 px-1.5 py-0.5 font-mono text-slate-200">C</kbd> Subtitles</span>
              <span><kbd className="rounded bg-white/10 px-1.5 py-0.5 font-mono text-slate-200">I</kbd> Stats</span>
            </div>
          </div>
        )}
      </div>
    </div>
  );
};
