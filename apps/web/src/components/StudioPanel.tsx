/**
 * 影院工坊面板（可选 fframes 扩展 UI）：在线定制私人影院片头与音画/WebVTT 字幕同步校准测试片。
 */
import React, { useEffect, useState } from 'react';
import {
  Captions,
  Clapperboard,
  Clock,
  Loader2,
  Play,
  Radio,
  Sparkles,
  Trash2,
  Volume2,
} from 'lucide-react';
import type { FframesClipInfo, FframesStatus } from '../types';
import type { Messages } from '../lib/i18n';
import { api } from '../lib/api';
import { formatTime } from '../lib/vtt';

interface StudioPanelProps {
  status: FframesStatus | null;
  t: Messages;
  onRefresh: () => Promise<void>;
  onPlayClip: (clip: FframesClipInfo) => void;
}

function formatBytes(bytes: number): string {
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(0)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

export const StudioPanel: React.FC<StudioPanelProps> = ({
  status,
  t,
  onRefresh,
  onPlayClip,
}) => {
  const [introTitle, setIntroTitle] = useState(t.studio.templates[0].title);
  const [introSubtitle, setIntroSubtitle] = useState(t.studio.templates[0].subtitle);
  const [dirty, setDirty] = useState(false);
  const [draftMode, setDraftMode] = useState(false);
  const [renderingPreset, setRenderingPreset] = useState<'cinema-intro' | 'av-sync' | null>(null);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  useEffect(() => {
    if (!dirty) {
      setIntroTitle(t.studio.templates[0].title);
      setIntroSubtitle(t.studio.templates[0].subtitle);
    }
  }, [dirty, t.studio.templates]);

  const clips = status?.clips ?? [];
  const available = status?.available ?? false;

  const handleRenderIntro = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!introTitle.trim()) return;
    setRenderingPreset('cinema-intro');
    setErrorMsg(null);
    try {
      const clip = await api.renderFframesClip({
        preset: 'cinema-intro',
        title: introTitle.trim(),
        subtitle: introSubtitle.trim(),
        draft: draftMode,
      });
      await onRefresh();
      onPlayClip(clip);
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : t.studio.renderIntroFailed);
    } finally {
      setRenderingPreset(null);
    }
  };

  const handleRenderSync = async () => {
    setRenderingPreset('av-sync');
    setErrorMsg(null);
    try {
      const clip = await api.renderFframesClip({
        preset: 'av-sync',
        title: `${t.studio.syncTitle}  ·  AV SYNC`,
        subtitle: t.studio.syncSubtitle,
        draft: false,
      });
      await onRefresh();
      onPlayClip(clip);
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : t.studio.renderSyncFailed);
    } finally {
      setRenderingPreset(null);
    }
  };

  const handleDelete = async (e: React.MouseEvent, filename: string) => {
    e.stopPropagation();
    try {
      await api.deleteFframesClip(filename);
      await onRefresh();
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : t.studio.deleteFailed);
    }
  };

  const existingSyncClip = clips.find((c) => c.preset === 'av-sync');

  return (
    <div className="mx-auto max-w-6xl space-y-8">
      {/* Compact Header */}
      <div className="flex flex-wrap items-end justify-between gap-4">
        <div>
          <div className="flex items-center gap-2 text-xs font-medium smp-accent-text">
            <Sparkles className="h-3.5 w-3.5" />
            <span>{t.studio.badge}</span>
          </div>
          <h1 className="mt-1 text-2xl font-bold tracking-tight smp-text-strong">
            {t.studio.title}
          </h1>
          <p className="mt-1 text-xs smp-muted">{t.studio.desc}</p>
        </div>
        <span
          className={`rounded-full border px-3 py-1 text-xs font-medium ${
            available
              ? 'border-emerald-500/30 bg-emerald-500/15 text-emerald-500'
              : 'smp-surface-2 smp-muted'
          }`}
        >
          {available ? t.studio.engineReady : t.studio.playbackOnly}
        </span>
      </div>

      {errorMsg && (
        <div className="rounded-xl border border-red-500/30 bg-red-500/10 px-4 py-3 text-xs text-red-500">
          {errorMsg}
        </div>
      )}

      {/* Two Clean Generator Cards */}
      <div className="grid gap-5 lg:grid-cols-2">
        {/* Card 1: Custom Cinema Intro */}
        <form
          onSubmit={handleRenderIntro}
          className="flex flex-col justify-between rounded-2xl border p-6 shadow-sm smp-surface"
        >
          <div>
            <div className="flex items-center gap-2.5">
              <div
                className="flex h-10 w-10 items-center justify-center rounded-xl border smp-accent-soft"
                style={{ borderColor: 'var(--smp-border-strong)' }}
              >
                <Clapperboard className="h-5 w-5" />
              </div>
              <div>
                <h2 className="text-base font-semibold smp-text-strong">{t.studio.introTitle}</h2>
                <p className="text-xs smp-muted">{t.studio.introSubtitle}</p>
              </div>
            </div>

            {/* Quick Template Pills */}
            <div className="mt-4 flex flex-wrap gap-1.5">
              {t.studio.templates.map((tpl) => (
                <button
                  key={tpl.title}
                  type="button"
                  onClick={() => {
                    setIntroTitle(tpl.title);
                    setIntroSubtitle(tpl.subtitle);
                    setDirty(true);
                  }}
                  className="rounded-full border px-2.5 py-1 text-[11px] transition smp-btn-ghost"
                >
                  {tpl.title}
                </button>
              ))}
            </div>

            <div className="mt-4 space-y-3">
              <div>
                <label className="mb-1 block text-xs smp-muted">{t.studio.mainTitleLabel}</label>
                <input
                  required
                  maxLength={60}
                  value={introTitle}
                  onChange={(e) => {
                    setIntroTitle(e.target.value);
                    setDirty(true);
                  }}
                  placeholder={t.studio.mainTitlePlaceholder}
                  className="w-full rounded-xl border px-3.5 py-2 text-sm focus:outline-none smp-input"
                />
              </div>
              <div>
                <label className="mb-1 block text-xs smp-muted">{t.studio.subTitleLabel}</label>
                <input
                  maxLength={80}
                  value={introSubtitle}
                  onChange={(e) => {
                    setIntroSubtitle(e.target.value);
                    setDirty(true);
                  }}
                  placeholder={t.studio.subTitlePlaceholder}
                  className="w-full rounded-xl border px-3.5 py-2 text-sm focus:outline-none smp-input"
                />
              </div>
            </div>
          </div>

          <div
            className="mt-5 flex flex-wrap items-center justify-between gap-3 border-t pt-4"
            style={{ borderColor: 'var(--smp-border)' }}
          >
            <label className="flex items-center gap-2 text-xs cursor-pointer smp-muted">
              <input
                type="checkbox"
                checked={draftMode}
                onChange={(e) => setDraftMode(e.target.checked)}
                style={{ accentColor: 'var(--smp-accent)' }}
              />
              {t.studio.draftLabel}
            </label>
            <button
              type="submit"
              disabled={!available || renderingPreset !== null}
              className="flex items-center gap-2 rounded-xl px-4 py-2 text-xs font-semibold disabled:opacity-50 transition smp-btn-primary"
            >
              {renderingPreset === 'cinema-intro' ? (
                <>
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                  {t.studio.renderingIntro}
                </>
              ) : (
                <>
                  <Sparkles className="h-3.5 w-3.5" />
                  {t.studio.renderAndPlayIntro}
                </>
              )}
            </button>
          </div>
        </form>

        {/* Card 2: A/V & Subtitle Sync Calibration */}
        <div className="flex flex-col justify-between rounded-2xl border p-6 shadow-sm smp-surface">
          <div>
            <div className="flex items-center gap-2.5">
              <div className="flex h-10 w-10 items-center justify-center rounded-xl border border-amber-500/25 bg-amber-500/15 text-amber-500">
                <Radio className="h-5 w-5" />
              </div>
              <div>
                <h2 className="text-base font-semibold smp-text-strong">{t.studio.syncTitle}</h2>
                <p className="text-xs smp-muted">{t.studio.syncSubtitle}</p>
              </div>
            </div>

            <div className="mt-5 grid grid-cols-1 gap-2.5 text-xs sm:grid-cols-3">
              <div className="rounded-xl border p-3 smp-surface-2">
                <Volume2 className="mb-1.5 h-4 w-4 smp-accent-text" />
                <div className="font-medium smp-text-strong">{t.studio.syncFeature1Title}</div>
                <div className="mt-0.5 text-[11px] smp-subtle">{t.studio.syncFeature1Desc}</div>
              </div>
              <div className="rounded-xl border p-3 smp-surface-2">
                <Clock className="mb-1.5 h-4 w-4 text-amber-500" />
                <div className="font-medium smp-text-strong">{t.studio.syncFeature2Title}</div>
                <div className="mt-0.5 text-[11px] smp-subtle">{t.studio.syncFeature2Desc}</div>
              </div>
              <div className="rounded-xl border p-3 smp-surface-2">
                <Captions className="mb-1.5 h-4 w-4 text-emerald-500" />
                <div className="font-medium smp-text-strong">{t.studio.syncFeature3Title}</div>
                <div className="mt-0.5 text-[11px] smp-subtle">{t.studio.syncFeature3Desc}</div>
              </div>
            </div>

            <p className="mt-4 text-xs leading-relaxed smp-muted">
              {t.studio.syncGuidePrefix}
              <span className="font-mono font-semibold smp-accent-text">0 ms</span>
              {t.studio.syncGuideSuffix}
            </p>
          </div>

          <div
            className="mt-5 flex flex-wrap items-center justify-end gap-2.5 border-t pt-4"
            style={{ borderColor: 'var(--smp-border)' }}
          >
            {existingSyncClip && (
              <button
                type="button"
                onClick={() => onPlayClip(existingSyncClip)}
                className="flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-xl bg-amber-500 px-4 py-2 text-xs font-semibold text-slate-950 hover:bg-amber-400 transition"
              >
                <Play className="h-3.5 w-3.5 fill-current" />
                {t.studio.playSyncNow}
              </button>
            )}
            <button
              type="button"
              disabled={!available || renderingPreset !== null}
              onClick={handleRenderSync}
              className="flex items-center gap-1.5 rounded-xl border px-4 py-2 text-xs font-medium disabled:opacity-50 transition smp-btn-ghost"
            >
              {renderingPreset === 'av-sync' ? (
                <>
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                  {t.studio.renderingSync}
                </>
              ) : (
                <>
                  <Radio className="h-3.5 w-3.5" />
                  {existingSyncClip ? t.studio.rerenderSync : t.studio.renderSync}
                </>
              )}
            </button>
          </div>
        </div>
      </div>

      {/* Rendered Clips Showcase (16:9 Cinema Cards) */}
      <section>
        <div className="mb-3.5 flex items-center justify-between">
          <h3 className="text-base font-semibold smp-text-strong">
            {t.studio.renderedClips(clips.length)}
          </h3>
        </div>

        {clips.length === 0 ? (
          <div className="rounded-2xl border border-dashed p-10 text-center text-sm smp-surface-2 smp-muted">
            {t.studio.emptyClips}
          </div>
        ) : (
          <div className="grid gap-5 sm:grid-cols-2 lg:grid-cols-3">
            {clips.map((clip) => {
              const isSync = clip.preset === 'av-sync';
              return (
                <div
                  key={clip.filename}
                  onClick={() => onPlayClip(clip)}
                  className="group cursor-pointer overflow-hidden rounded-2xl border shadow-sm transition-all duration-200 hover:-translate-y-1 smp-surface"
                >
                  {/* 16:9 Poster Frame (always dark cinema canvas) */}
                  <div className="relative aspect-video w-full overflow-hidden bg-slate-950">
                    {clip.poster_url ? (
                      <img
                        src={clip.poster_url}
                        alt={clip.title}
                        loading="lazy"
                        className="h-full w-full object-cover transition-transform duration-300 group-hover:scale-105"
                      />
                    ) : (
                      <div className="flex h-full w-full items-center justify-center">
                        {isSync ? (
                          <Radio className="h-10 w-10 text-amber-400/60" />
                        ) : (
                          <Clapperboard className="h-10 w-10 text-sky-400/60" />
                        )}
                      </div>
                    )}

                    {/* Gradient & Play Button Overlay */}
                    <div className="absolute inset-0 bg-gradient-to-t from-black/70 via-transparent to-black/20" />
                    <div className="absolute inset-0 flex items-center justify-center opacity-0 transition-opacity duration-200 group-hover:opacity-100">
                      <div className="flex h-12 w-12 items-center justify-center rounded-full shadow-xl smp-btn-primary">
                        <Play className="h-5 w-5 ml-0.5 fill-current" />
                      </div>
                    </div>

                    {/* Top Badges */}
                    <div className="absolute left-3 top-3 flex items-center gap-1.5">
                      <span
                        className={`rounded-md px-2 py-0.5 text-[11px] font-medium backdrop-blur-md ${
                          isSync
                            ? 'bg-amber-500/30 text-amber-100 border border-amber-400/35'
                            : 'bg-sky-500/30 text-sky-100 border border-sky-400/35'
                        }`}
                      >
                        {isSync ? t.studio.syncTag : t.studio.introTag}
                      </span>
                      {clip.subtitle_url && (
                        <span className="rounded-md bg-emerald-500/30 border border-emerald-400/35 px-2 py-0.5 text-[11px] text-emerald-100 backdrop-blur-md">
                          {t.studio.vttTag}
                        </span>
                      )}
                    </div>

                    {/* Duration Pill */}
                    <span className="absolute bottom-2.5 right-2.5 rounded bg-black/75 px-1.5 py-0.5 font-mono text-[11px] text-slate-200">
                      {formatTime(clip.duration_secs)}
                    </span>
                  </div>

                  {/* Card Footer */}
                  <div className="flex items-start justify-between gap-2 p-4">
                    <div className="min-w-0">
                      <div className="truncate text-sm font-semibold smp-text-strong">
                        {clip.title}
                      </div>
                      <div className="mt-0.5 truncate text-xs smp-muted">{clip.subtitle}</div>
                      <div className="mt-2 font-mono text-[11px] smp-subtle">
                        H.264 / AAC · {formatBytes(clip.size_bytes)}
                      </div>
                    </div>
                    <button
                      type="button"
                      onClick={(e) => handleDelete(e, clip.filename)}
                      className="rounded-lg p-1.5 smp-subtle hover:bg-red-500/15 hover:text-red-500 transition"
                      title={t.studio.deleteClip}
                    >
                      <Trash2 className="h-4 w-4" />
                    </button>
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </section>
    </div>
  );
};
