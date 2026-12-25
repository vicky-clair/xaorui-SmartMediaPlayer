/**
 * 媒体详情弹窗：展示影片元信息、音轨与字幕预选，并支持直接播放、续播或进入剧集/文件夹列表。
 */
import React, { useEffect, useState } from 'react';
import { Clock, Film, Loader2, Play, RotateCcw, Star, X } from 'lucide-react';
import type { MediaItem } from '../types';
import type { Messages } from '../lib/i18n';
import { api } from '../lib/api';
import { formatTime } from '../lib/vtt';

interface MediaDetailModalProps {
  item: MediaItem;
  t: Messages;
  onClose: () => void;
  onPlay: (
    detail: MediaItem,
    opts: {
      audioStreamIndex?: number;
      subtitleStreamIndex?: number;
      startPositionSecs: number;
    },
  ) => void;
  onBrowseChildren?: (item: MediaItem) => void;
}

export const MediaDetailModal: React.FC<MediaDetailModalProps> = ({
  item,
  t,
  onClose,
  onPlay,
  onBrowseChildren,
}) => {
  const [detail, setDetail] = useState<MediaItem>(item);
  const [loading, setLoading] = useState(true);
  const [audioIdx, setAudioIdx] = useState<number | undefined>(undefined);
  const [subIdx, setSubIdx] = useState<number | undefined>(undefined);

  useEffect(() => {
    const ctrl = new AbortController();
    setLoading(true);
    api
      .getMediaDetail(item.server_id, item.external_id, ctrl.signal)
      .then((full) => {
        if (ctrl.signal.aborted) return;
        setDetail(full);
        const src = full.media_sources[0];
        if (src) {
          const defAudio = src.audio_streams.find((a) => a.is_default) ?? src.audio_streams[0];
          setAudioIdx(defAudio?.index);
          const defSub =
            src.subtitle_streams.find((s) => s.is_default && s.is_text_based) ??
            src.subtitle_streams.find((s) => s.is_text_based);
          setSubIdx(defSub?.index);
        }
      })
      .catch(() => {})
      .finally(() => {
        if (!ctrl.signal.aborted) setLoading(false);
      });
    return () => {
      ctrl.abort();
    };
  }, [item.server_id, item.external_id]);

  useEffect(() => {
    const prevOverflow = document.body.style.overflow;
    document.body.style.overflow = 'hidden';
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        onClose();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => {
      document.body.style.overflow = prevOverflow;
      window.removeEventListener('keydown', onKeyDown);
    };
  }, [onClose]);

  const source = detail.media_sources[0];
  const video = source?.video_streams[0];
  const isContainerItem =
    detail.item_type === 'folder' ||
    detail.item_type === 'series' ||
    detail.item_type === 'season';
  const resumeSecs = detail.resume_position_secs ?? 0;

  return (
    <div
      className="fixed inset-0 z-40 flex items-center justify-center bg-black/70 p-4 backdrop-blur-sm"
      role="dialog"
      aria-modal="true"
      aria-labelledby="smp-media-detail-title"
      onClick={onClose}
    >
      <div
        onClick={(e) => e.stopPropagation()}
        className="smp-surface relative max-h-[90vh] w-full max-w-3xl overflow-y-auto rounded-2xl border shadow-2xl"
      >
        <div
          className="relative h-44 sm:h-56 w-full overflow-hidden"
          style={{ backgroundColor: 'var(--smp-surface-2)' }}
        >
          {detail.has_backdrop && (
            <img
              src={api.imageUrl(detail.server_id, detail.external_id, 'backdrop')}
              alt=""
              className="h-full w-full object-cover opacity-60"
            />
          )}
          <div
            className="absolute inset-0"
            style={{
              background:
                'linear-gradient(to top, var(--smp-surface), transparent 75%)',
            }}
          />
          <button
            type="button"
            onClick={onClose}
            aria-label={t.nav.close}
            className="absolute right-4 top-4 flex h-9 w-9 items-center justify-center rounded-full bg-black/55 text-white hover:bg-black/80 transition"
          >
            <X className="h-4 w-4" aria-hidden="true" />
          </button>
        </div>

        <div className="-mt-12 sm:-mt-16 relative px-5 sm:px-6 pb-6">
          <div className="flex flex-col gap-4 sm:gap-5 sm:flex-row">
            <div className="smp-surface-2 h-36 w-24 sm:h-44 sm:w-30 shrink-0 overflow-hidden rounded-xl border shadow-xl">
              {detail.has_poster ? (
                <img
                  src={api.imageUrl(detail.server_id, detail.external_id, 'poster')}
                  alt={detail.title}
                  className="h-full w-full object-cover"
                />
              ) : (
                <div className="flex h-full w-full items-center justify-center">
                  <Film className="h-8 w-8 smp-subtle" aria-hidden="true" />
                </div>
              )}
            </div>

            <div className="flex-1 min-w-0 pt-1 sm:pt-2">
              <h2 id="smp-media-detail-title" className="smp-text-strong text-xl sm:text-2xl font-bold">
                {detail.title}
              </h2>
              <div className="mt-1.5 flex flex-wrap items-center gap-2.5 text-xs smp-muted">
                {detail.year && <span>{detail.year}</span>}
                {detail.runtime_secs != null && detail.runtime_secs > 0 && (
                  <span className="flex items-center gap-1">
                    <Clock className="h-3.5 w-3.5" />
                    {formatTime(detail.runtime_secs)}
                  </span>
                )}
                {detail.rating != null && detail.rating > 0 && (
                  <span className="flex items-center gap-1 text-amber-500">
                    <Star className="h-3.5 w-3.5 fill-current" />
                    {detail.rating.toFixed(1)}
                  </span>
                )}
                {source && (
                  <span className="smp-accent-soft rounded px-2 py-0.5 font-mono uppercase text-[11px]">
                    {source.container}
                    {video ? ` · ${video.codec} ${video.height}p` : ''}
                    {video?.is_hdr ? ' HDR' : ''}
                  </span>
                )}
              </div>

              {detail.overview && (
                <p className="mt-3 line-clamp-4 text-sm leading-relaxed smp-muted">
                  {detail.overview}
                </p>
              )}

              <div className="mt-5 flex flex-wrap items-center gap-3">
                {isContainerItem && onBrowseChildren ? (
                  <button
                    onClick={() => onBrowseChildren(detail)}
                    className="smp-btn-primary flex items-center gap-2 rounded-xl px-5 py-2.5 text-sm font-semibold transition"
                  >
                    {t.detail.browseEpisodes}
                  </button>
                ) : (
                  <>
                    <button
                      disabled={loading || !source}
                      onClick={() =>
                        onPlay(detail, {
                          audioStreamIndex: audioIdx,
                          subtitleStreamIndex: subIdx,
                          startPositionSecs: resumeSecs > 5 ? resumeSecs : 0,
                        })
                      }
                      className="smp-btn-primary flex items-center gap-2 rounded-xl px-5 py-2.5 text-sm font-semibold disabled:opacity-50 transition"
                    >
                      {loading ? (
                        <Loader2 className="h-4 w-4 animate-spin" />
                      ) : (
                        <Play className="h-4 w-4 fill-current" />
                      )}
                      {resumeSecs > 5
                        ? t.detail.resumePlay(formatTime(resumeSecs))
                        : t.detail.playNow}
                    </button>
                    {resumeSecs > 5 && (
                      <button
                        disabled={loading || !source}
                        onClick={() =>
                          onPlay(detail, {
                            audioStreamIndex: audioIdx,
                            subtitleStreamIndex: subIdx,
                            startPositionSecs: 0,
                          })
                        }
                        className="smp-btn-ghost flex items-center gap-1.5 rounded-xl border px-4 py-2.5 text-sm font-medium transition"
                      >
                        <RotateCcw className="h-4 w-4" />
                        {t.detail.playFromStart}
                      </button>
                    )}
                  </>
                )}
              </div>
            </div>
          </div>

          {source && !isContainerItem && (
            <div
              className="mt-6 grid gap-4 border-t pt-5 sm:grid-cols-2"
              style={{ borderColor: 'var(--smp-border)' }}
            >
              <div>
                <label className="mb-1.5 block text-xs font-medium smp-muted">
                  {t.detail.audioTrack}
                </label>
                <select
                  value={audioIdx ?? ''}
                  onChange={(e) => setAudioIdx(e.target.value ? Number(e.target.value) : undefined)}
                  className="smp-input w-full rounded-lg border px-3 py-2 text-xs focus:outline-none"
                >
                  {source.audio_streams.map((a) => (
                    <option key={a.index} value={a.index}>
                      {a.title || a.language || t.detail.trackLabel(a.index)} ({a.codec.toUpperCase()}
                      {a.channels ? ` ${a.channels}ch` : ''})
                    </option>
                  ))}
                </select>
              </div>
              <div>
                <label className="mb-1.5 block text-xs font-medium smp-muted">
                  {t.detail.subtitleTrack}
                </label>
                <select
                  value={subIdx ?? ''}
                  onChange={(e) => setSubIdx(e.target.value ? Number(e.target.value) : undefined)}
                  className="smp-input w-full rounded-lg border px-3 py-2 text-xs focus:outline-none"
                >
                  <option value="">{t.detail.subtitlesOff}</option>
                  {source.subtitle_streams.map((s) => (
                    <option key={s.index} value={s.index}>
                      {s.title || s.language || t.detail.trackLabel(s.index)} ({s.codec.toUpperCase()}
                      {!s.is_text_based ? t.detail.burnInTag : ''})
                    </option>
                  ))}
                </select>
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  );
};
