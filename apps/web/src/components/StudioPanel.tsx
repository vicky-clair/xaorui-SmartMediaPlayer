/**
 * 影院工坊面板（可选 fframes 扩展 UI）：
 * 1) 支持从电脑上传短视频并渲染导出（可选拼接 6 秒影院片头、缩放分辨率与时间裁剪），提供直链下载；
 * 2) 在线定制私人影院片头与音画/WebVTT 字幕同步校准测试片；
 * 3) 在片源列表中统一展示、播放、下载与删除全部成片。
 */
import React, { useEffect, useRef, useState } from 'react';
import {
  Captions,
  Check,
  Clapperboard,
  Clock,
  Copy,
  Download,
  Film,
  Loader2,
  Play,
  Radio,
  Sparkles,
  Trash2,
  Upload,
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
  const [renderingPreset, setRenderingPreset] = useState<'cinema-intro' | 'av-sync' | 'upload' | null>(null);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  // 本地短视频上传渲染表单状态
  const fileInputRef = useRef<HTMLInputElement>(null);
  const [uploadFile, setUploadFile] = useState<File | null>(null);
  const [uploadTitle, setUploadTitle] = useState('');
  const [uploadSubtitle, setUploadSubtitle] = useState('');
  const [uploadHeight, setUploadHeight] = useState<number>(1080);
  const [uploadStartSecs, setUploadStartSecs] = useState('');
  const [uploadDurationSecs, setUploadDurationSecs] = useState('');
  const [prependIntro, setPrependIntro] = useState(false);
  const [uploadPct, setUploadPct] = useState<number>(0);
  const [dragOver, setDragOver] = useState(false);
  const [lastRenderedClip, setLastRenderedClip] = useState<FframesClipInfo | null>(null);
  const [copiedUrl, setCopiedUrl] = useState(false);

  const pickVideoFile = (file: File | null | undefined) => {
    if (!file) return;
    if (file.size > 200 * 1024 * 1024) {
      setErrorMsg(t.studio.fileTooLarge);
      return;
    }
    setErrorMsg(null);
    setUploadFile(file);
    const stem = file.name.replace(/\.[^.]+$/, '').slice(0, 60);
    setUploadTitle(stem);
  };

  const handleUploadRender = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!uploadFile) return;
    setRenderingPreset('upload');
    setUploadPct(0);
    setErrorMsg(null);
    setLastRenderedClip(null);
    try {
      const clip = await api.uploadAndRenderStudioClip(
        {
          file: uploadFile,
          title: uploadTitle.trim() || undefined,
          subtitle: uploadSubtitle.trim() || undefined,
          maxHeight: uploadHeight,
          prependIntro: prependIntro && available,
          startSecs: uploadStartSecs.trim() || undefined,
          durationSecs: uploadDurationSecs.trim() || undefined,
        },
        (pct) => setUploadPct(pct),
      );
      setLastRenderedClip(clip);
      setUploadFile(null);
      setUploadStartSecs('');
      setUploadDurationSecs('');
      if (fileInputRef.current) fileInputRef.current.value = '';
      await onRefresh();
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : t.studio.uploadFailed);
    } finally {
      setRenderingPreset(null);
      setUploadPct(0);
    }
  };

  const handleCopyDownloadUrl = async (downloadUrl: string) => {
    const absUrl = `${window.location.origin}${downloadUrl}`;
    try {
      await navigator.clipboard.writeText(absUrl);
      setCopiedUrl(true);
      window.setTimeout(() => setCopiedUrl(false), 2000);
    } catch {
      // ignore clipboard errors on non-https LAN origins
    }
  };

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

      {/* Upload Local Short Video & Render Export Card */}
      <form
        onSubmit={handleUploadRender}
        className="rounded-2xl border p-5 sm:p-6 shadow-sm smp-surface space-y-4"
      >
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex items-center gap-3">
            <div className="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl border border-violet-500/30 bg-violet-500/15 text-violet-400">
              <Upload className="h-5 w-5" />
            </div>
            <div>
              <h2 className="text-base font-semibold smp-text-strong">{t.studio.uploadTitle}</h2>
              <p className="text-xs smp-muted">{t.studio.uploadSubtitle}</p>
            </div>
          </div>
        </div>

        {/* File Dropzone */}
        <input
          ref={fileInputRef}
          type="file"
          accept=".mp4,.mov,.mkv,.webm,.m4v,.flv,.ts,.avi,video/*"
          className="hidden"
          onChange={(e) => pickVideoFile(e.target.files?.[0])}
        />
        <div
          role="button"
          tabIndex={0}
          onClick={() => fileInputRef.current?.click()}
          onKeyDown={(e) => {
            if (e.key === 'Enter' || e.key === ' ') {
              e.preventDefault();
              fileInputRef.current?.click();
            }
          }}
          onDragOver={(e) => {
            e.preventDefault();
            setDragOver(true);
          }}
          onDragLeave={() => setDragOver(false)}
          onDrop={(e) => {
            e.preventDefault();
            setDragOver(false);
            pickVideoFile(e.dataTransfer.files?.[0]);
          }}
          className={`flex cursor-pointer flex-wrap items-center justify-between gap-3 rounded-xl border-2 border-dashed px-4 py-4 transition ${
            dragOver ? 'smp-accent-soft' : 'smp-surface-2 hover:opacity-95'
          }`}
          style={{ borderColor: dragOver ? 'var(--smp-accent)' : 'var(--smp-border-strong)' }}
        >
          <div className="flex items-center gap-3 min-w-0">
            <Film className="h-6 w-6 shrink-0 smp-accent-text" />
            <div className="min-w-0">
              {uploadFile ? (
                <>
                  <div className="truncate text-sm font-semibold smp-text-strong">
                    {uploadFile.name}
                  </div>
                  <div className="text-xs smp-muted">{formatBytes(uploadFile.size)}</div>
                </>
              ) : (
                <>
                  <div className="text-sm font-medium smp-text-strong">
                    {t.studio.pickFileLabel}
                  </div>
                  <div className="text-xs smp-subtle">{t.studio.pickFileHint}</div>
                </>
              )}
            </div>
          </div>
          {uploadFile && (
            <span className="shrink-0 whitespace-nowrap rounded-lg border px-3 py-1 text-xs font-medium smp-btn-ghost">
              {t.studio.changeFile}
            </span>
          )}
        </div>

        {/* Render Options Grid */}
        <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-5">
          <div className="lg:col-span-2">
            <label className="mb-1 block text-xs smp-muted">{t.studio.mainTitleLabel}</label>
            <input
              maxLength={60}
              value={uploadTitle}
              onChange={(e) => setUploadTitle(e.target.value)}
              placeholder={t.studio.mainTitlePlaceholder}
              className="w-full rounded-xl border px-3 py-2 text-sm focus:outline-none smp-input"
            />
          </div>
          <div>
            <label className="mb-1 block text-xs smp-muted">{t.studio.outputResolution}</label>
            <select
              value={uploadHeight}
              onChange={(e) => setUploadHeight(Number(e.target.value))}
              className="w-full rounded-xl border px-3 py-2 text-sm focus:outline-none smp-input"
            >
              <option value={1080}>1080p (Full HD)</option>
              <option value={720}>720p (HD)</option>
              <option value={480}>480p (SD)</option>
            </select>
          </div>
          <div>
            <label className="mb-1 block text-xs smp-muted">{t.studio.startSecsLabel}</label>
            <input
              type="number"
              min="0"
              step="0.5"
              value={uploadStartSecs}
              onChange={(e) => setUploadStartSecs(e.target.value)}
              placeholder="0"
              className="w-full rounded-xl border px-3 py-2 text-sm focus:outline-none smp-input"
            />
          </div>
          <div>
            <label className="mb-1 block text-xs smp-muted">{t.studio.durationSecsLabel}</label>
            <input
              type="number"
              min="1"
              max="1800"
              step="1"
              value={uploadDurationSecs}
              onChange={(e) => setUploadDurationSecs(e.target.value)}
              placeholder="全片"
              className="w-full rounded-xl border px-3 py-2 text-sm focus:outline-none smp-input"
            />
          </div>
        </div>

        <div className="grid gap-3 sm:grid-cols-2 items-center">
          <div>
            <label className="mb-1 block text-xs smp-muted">{t.studio.subTitleLabel}</label>
            <input
              maxLength={80}
              value={uploadSubtitle}
              onChange={(e) => setUploadSubtitle(e.target.value)}
              placeholder={t.studio.subTitlePlaceholder}
              className="w-full rounded-xl border px-3 py-2 text-sm focus:outline-none smp-input"
            />
          </div>
          {available && (
            <label className="mt-4 flex items-center gap-2 text-xs cursor-pointer smp-muted">
              <input
                type="checkbox"
                checked={prependIntro}
                onChange={(e) => setPrependIntro(e.target.checked)}
                style={{ accentColor: 'var(--smp-accent)' }}
              />
              <span>{t.studio.prependIntroLabel}</span>
            </label>
          )}
        </div>

        {/* Upload / Render Progress Bar */}
        {renderingPreset === 'upload' && (
          <div className="space-y-1.5">
            <div className="flex items-center justify-between text-xs smp-muted">
              <span>
                {uploadPct < 100 ? t.studio.uploadingPct(uploadPct) : t.studio.renderingUpload}
              </span>
              <span className="font-mono">{uploadPct}%</span>
            </div>
            <div className="h-2 w-full overflow-hidden rounded-full smp-surface-2">
              <div
                className="h-full transition-all duration-200"
                style={{
                  width: `${uploadPct < 100 ? uploadPct : 100}%`,
                  backgroundColor: 'var(--smp-accent)',
                }}
              />
            </div>
          </div>
        )}

        {/* Render Success Banner with Direct Download URL */}
        {lastRenderedClip && (
          <div className="rounded-xl border border-emerald-500/30 bg-emerald-500/10 p-4 space-y-2.5">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="text-xs font-semibold text-emerald-500">
                {t.studio.uploadSuccessTitle}
              </div>
              <div className="flex flex-wrap items-center gap-2">
                <button
                  type="button"
                  onClick={() => onPlayClip(lastRenderedClip)}
                  className="inline-flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-lg px-3 py-1.5 text-xs font-semibold smp-btn-primary"
                >
                  <Play className="h-3.5 w-3.5 fill-current" />
                  {t.studio.playRenderedNow}
                </button>
                <a
                  href={lastRenderedClip.download_url}
                  download={lastRenderedClip.filename}
                  className="inline-flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-lg bg-emerald-500 px-3 py-1.5 text-xs font-semibold text-slate-950 hover:bg-emerald-400 transition"
                >
                  <Download className="h-3.5 w-3.5" />
                  {t.studio.downloadClip} ({formatBytes(lastRenderedClip.size_bytes)})
                </a>
              </div>
            </div>
            <div className="flex flex-wrap items-center gap-2 rounded-lg border border-emerald-500/20 bg-black/20 px-3 py-2 text-xs">
              <span className="shrink-0 smp-muted">{t.studio.downloadUrlLabel}:</span>
              <code className="min-w-0 flex-1 truncate font-mono text-emerald-400">
                {`${window.location.origin}${lastRenderedClip.download_url}`}
              </code>
              <button
                type="button"
                onClick={() => void handleCopyDownloadUrl(lastRenderedClip.download_url)}
                className="inline-flex shrink-0 items-center gap-1 whitespace-nowrap rounded-md border px-2 py-1 text-[11px] font-medium smp-btn-ghost"
              >
                {copiedUrl ? (
                  <>
                    <Check className="h-3 w-3 text-emerald-400" />
                    {t.studio.linkCopied}
                  </>
                ) : (
                  <>
                    <Copy className="h-3 w-3" />
                    {t.studio.copyLink}
                  </>
                )}
              </button>
            </div>
          </div>
        )}

        <div
          className="flex items-center justify-end border-t pt-4"
          style={{ borderColor: 'var(--smp-border)' }}
        >
          <button
            type="submit"
            disabled={!uploadFile || renderingPreset !== null}
            className="inline-flex shrink-0 items-center gap-2 whitespace-nowrap rounded-xl px-5 py-2 text-xs font-semibold disabled:opacity-50 transition smp-btn-primary"
          >
            {renderingPreset === 'upload' ? (
              <>
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
                {uploadPct < 100 ? t.studio.uploadingPct(uploadPct) : t.studio.renderingUpload}
              </>
            ) : (
              <>
                <Upload className="h-3.5 w-3.5" />
                {t.studio.uploadAndRenderBtn}
              </>
            )}
          </button>
        </div>
      </form>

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
              const isUpload = clip.preset === 'upload';
              const dlUrl = clip.download_url || `${clip.playback_url}?download=1`;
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
                        ) : isUpload ? (
                          <Film className="h-10 w-10 text-violet-400/60" />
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
                            : isUpload
                              ? 'bg-violet-500/30 text-violet-100 border border-violet-400/35'
                              : 'bg-sky-500/30 text-sky-100 border border-sky-400/35'
                        }`}
                      >
                        {isSync
                          ? t.studio.syncTag
                          : isUpload
                            ? t.studio.uploadTag
                            : t.studio.introTag}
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
                    <div className="flex shrink-0 items-center gap-1">
                      <a
                        href={dlUrl}
                        download={clip.filename}
                        onClick={(e) => e.stopPropagation()}
                        className="rounded-lg p-1.5 smp-subtle hover:bg-emerald-500/15 hover:text-emerald-500 transition"
                        title={t.studio.downloadClip}
                      >
                        <Download className="h-4 w-4" />
                      </a>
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
                </div>
              );
            })}
          </div>
        )}
      </section>
    </div>
  );
};
