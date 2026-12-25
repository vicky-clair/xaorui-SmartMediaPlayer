/**
 * 系统设置与硬件诊断面板：配置播放/转码策略、查看服务端 GPU 加速与浏览器硬解能力及近期任务。
 */
import React, { useEffect, useState } from 'react';
import {
  CheckCircle2,
  Cpu,
  Monitor,
  RefreshCw,
  Save,
  Sparkles,
  XCircle,
} from 'lucide-react';
import type {
  AppSettings,
  FframesStatus,
  HardwareReport,
  PlaybackCapabilities,
  TranscodeJob,
} from '../types';
import type { Messages } from '../lib/i18n';
import { api } from '../lib/api';

interface SettingsPanelProps {
  settings: AppSettings;
  hardware: HardwareReport | null;
  capabilities: PlaybackCapabilities | null;
  t: Messages;
  onSettingsUpdated: (next: AppSettings) => void;
  onHardwareUpdated: (next: HardwareReport) => void;
}

export const SettingsPanel: React.FC<SettingsPanelProps> = ({
  settings,
  hardware,
  capabilities,
  t,
  onSettingsUpdated,
  onHardwareUpdated,
}) => {
  const [form, setForm] = useState<AppSettings>(settings);
  const [saving, setSaving] = useState(false);
  const [savedNotice, setSavedNotice] = useState(false);
  const [refreshingHw, setRefreshingHw] = useState(false);
  const [jobs, setJobs] = useState<TranscodeJob[]>([]);
  const [fframes, setFframes] = useState<FframesStatus | null>(null);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const savedTimerRef = React.useRef<number | null>(null);

  useEffect(() => {
    setForm(settings);
  }, [settings]);

  useEffect(() => {
    api.listTranscodes().then(setJobs).catch(() => {});
    api.getFframesStatus().then(setFframes).catch(() => {});
    return () => {
      if (savedTimerRef.current) window.clearTimeout(savedTimerRef.current);
    };
  }, []);

  const handleSave = async (e: React.FormEvent) => {
    e.preventDefault();
    setSaving(true);
    setSavedNotice(false);
    setErrorMsg(null);
    try {
      const updated = await api.saveSettings(form);
      onSettingsUpdated(updated);
      setSavedNotice(true);
      if (savedTimerRef.current) window.clearTimeout(savedTimerRef.current);
      savedTimerRef.current = window.setTimeout(() => setSavedNotice(false), 2500);
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : 'Failed to save settings');
    } finally {
      setSaving(false);
    }
  };

  const handleRefreshHw = async () => {
    setRefreshingHw(true);
    setErrorMsg(null);
    try {
      const next = await api.refreshHardware();
      onHardwareUpdated(next);
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : 'Failed to refresh hardware');
    } finally {
      setRefreshingHw(false);
    }
  };

  const handleCancelJob = async (jobId: string, sessionId: string) => {
    setErrorMsg(null);
    try {
      await api.cancelTranscode(jobId, sessionId);
      const updated = await api.listTranscodes();
      setJobs(updated);
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : 'Failed to cancel transcode job');
    }
  };

  return (
    <div className="mx-auto max-w-4xl space-y-6">
      {errorMsg && (
        <div
          role="alert"
          className="rounded-xl border border-red-500/30 bg-red-500/10 px-4 py-2.5 text-xs text-red-400"
        >
          {errorMsg}
        </div>
      )}
      {/* Playback Preferences */}
      <form onSubmit={handleSave} className="rounded-2xl border p-6 smp-surface">
        <div className="mb-4 flex items-center justify-between">
          <h2 className="text-base font-semibold smp-text-strong">{t.settings.prefsTitle}</h2>
          {savedNotice && (
            <span role="status" aria-live="polite" className="flex items-center gap-1 text-xs text-emerald-500">
              <CheckCircle2 className="h-3.5 w-3.5" aria-hidden="true" />
              {t.settings.savedNotice}
            </span>
          )}
        </div>

        <div className="grid gap-4 sm:grid-cols-2">
          <label className="flex items-center justify-between rounded-xl border px-4 py-3 text-sm cursor-pointer smp-surface-2">
            <span className="smp-text-strong">{t.settings.preferDirectPlay}</span>
            <input
              type="checkbox"
              checked={form.prefer_direct_play}
              onChange={(e) => setForm({ ...form, prefer_direct_play: e.target.checked })}
              className="h-4 w-4"
              style={{ accentColor: 'var(--smp-accent)' }}
            />
          </label>
          <label className="flex items-center justify-between rounded-xl border px-4 py-3 text-sm cursor-pointer smp-surface-2">
            <span className="smp-text-strong">{t.settings.preferHwAccel}</span>
            <input
              type="checkbox"
              checked={form.prefer_hardware_accel}
              onChange={(e) => setForm({ ...form, prefer_hardware_accel: e.target.checked })}
              className="h-4 w-4"
              style={{ accentColor: 'var(--smp-accent)' }}
            />
          </label>
          <label className="flex items-center justify-between rounded-xl border px-4 py-3 text-sm cursor-pointer smp-surface-2">
            <span className="smp-text-strong">{t.settings.allowSwFallback}</span>
            <input
              type="checkbox"
              checked={form.allow_software_fallback}
              onChange={(e) => setForm({ ...form, allow_software_fallback: e.target.checked })}
              className="h-4 w-4"
              style={{ accentColor: 'var(--smp-accent)' }}
            />
          </label>
          <div className="flex items-center justify-between rounded-xl border px-4 py-3 text-sm smp-surface-2">
            <label htmlFor="smp-set-subsize" className="smp-text-strong">
              {t.settings.defaultSubSize}
            </label>
            <input
              id="smp-set-subsize"
              type="number"
              min={14}
              max={40}
              value={form.subtitle_font_size}
              onChange={(e) => setForm({ ...form, subtitle_font_size: Number(e.target.value) })}
              className="smp-tabular w-20 rounded-lg border px-2 py-1 text-right font-mono text-xs smp-input"
            />
          </div>
          <div className="flex items-center justify-between rounded-xl border px-4 py-3 text-sm smp-surface-2">
            <label htmlFor="smp-set-height" className="smp-text-strong">
              {t.settings.maxTranscodeHeight}
            </label>
            <select
              id="smp-set-height"
              value={form.max_transcode_height}
              onChange={(e) => setForm({ ...form, max_transcode_height: Number(e.target.value) })}
              className="rounded-lg border px-2 py-1 text-xs smp-input"
            >
              <option value={2160}>2160p (4K)</option>
              <option value={1080}>1080p</option>
              <option value={720}>720p</option>
              <option value={480}>480p</option>
            </select>
          </div>
          <div className="flex items-center justify-between rounded-xl border px-4 py-3 text-sm smp-surface-2">
            <label htmlFor="smp-set-bitrate" className="smp-text-strong">
              {t.settings.maxBitrateKbps}
            </label>
            <input
              id="smp-set-bitrate"
              type="number"
              min={1000}
              max={25000}
              step={500}
              value={form.max_video_bitrate_kbps}
              onChange={(e) =>
                setForm({ ...form, max_video_bitrate_kbps: Number(e.target.value) })
              }
              className="smp-tabular w-24 rounded-lg border px-2 py-1 text-right font-mono text-xs smp-input"
            />
          </div>
        </div>

        <button
          type="submit"
          disabled={saving}
          className="mt-4 flex items-center gap-1.5 rounded-xl px-4 py-2 text-sm font-semibold transition smp-btn-primary"
        >
          <Save className="h-4 w-4" />
          {t.settings.saveBtn}
        </button>
      </form>

      {/* Server & Browser Hardware Capabilities */}
      <div className="grid gap-6 md:grid-cols-2">
        {/* Server HW */}
        <section className="rounded-2xl border p-5 smp-surface">
          <div className="mb-3 flex items-center justify-between">
            <div className="flex items-center gap-2">
              <Cpu className="h-4 w-4 smp-accent-text" />
              <h3 className="text-sm font-semibold smp-text-strong">{t.settings.serverHwTitle}</h3>
            </div>
            <button
              onClick={handleRefreshHw}
              disabled={refreshingHw}
              className="flex items-center gap-1 rounded-lg border px-2.5 py-1 text-xs transition smp-btn-ghost"
            >
              <RefreshCw className={`h-3 w-3 ${refreshingHw ? 'animate-spin' : ''}`} />
              {t.settings.reprobe}
            </button>
          </div>

          {hardware ? (
            <div className="space-y-2.5 text-xs">
              <div className="smp-muted">
                {t.settings.recommendedStrategy}
                <span className="ml-1 font-mono font-semibold uppercase text-emerald-500">
                  {hardware.recommended_acceleration}
                </span>
              </div>
              {hardware.devices.map((dev, i) => (
                <div key={i} className="rounded-xl border p-3 smp-surface-2">
                  <div className="flex items-center justify-between">
                    <span className="font-medium smp-text-strong">{dev.name}</span>
                    {dev.verified ? (
                      <span className="flex items-center gap-1 text-emerald-500">
                        <CheckCircle2 className="h-3.5 w-3.5" />
                        {t.settings.verified}
                      </span>
                    ) : (
                      <span className="flex items-center gap-1 text-amber-500">
                        <XCircle className="h-3.5 w-3.5" />
                        {t.settings.unverified}
                      </span>
                    )}
                  </div>
                  {dev.supported_encoders.length > 0 && (
                    <div className="mt-1 font-mono text-[11px] smp-muted">
                      {t.settings.encoders}: {dev.supported_encoders.join(', ')}
                    </div>
                  )}
                  {dev.notes && (
                    <div className="mt-1 text-[11px] smp-subtle">{dev.notes}</div>
                  )}
                </div>
              ))}
              {hardware.ffmpeg_version && (
                <div className="pt-1 font-mono text-[10px] smp-subtle">
                  {hardware.ffmpeg_version}
                </div>
              )}
            </div>
          ) : (
            <p className="text-xs smp-subtle">{t.settings.probingServerHw}</p>
          )}
        </section>

        {/* Client Browser HW Decode */}
        <section className="rounded-2xl border p-5 smp-surface">
          <div className="mb-3 flex items-center gap-2">
            <Monitor className="h-4 w-4 smp-accent-text" />
            <h3 className="text-sm font-semibold smp-text-strong">
              {t.settings.browserDecodeTitle}
            </h3>
          </div>
          {capabilities ? (
            <div className="space-y-2 text-xs">
              <div className="smp-muted">
                {t.settings.browserLabel}: {capabilities.user_agent_family || 'Modern Browser'} ·
                MSE:{' '}
                <span className="text-emerald-500 font-medium">
                  {capabilities.supports_mse ? t.settings.supported : t.settings.unsupported}
                </span>
              </div>
              <div className="grid grid-cols-2 gap-2 pt-1">
                {capabilities.video_codecs.map((c) => (
                  <div key={c.codec} className="rounded-xl border px-3 py-2 smp-surface-2">
                    <div className="flex items-center justify-between">
                      <span className="font-mono font-semibold uppercase smp-text-strong">
                        {c.codec}
                      </span>
                      <span className={c.supported ? 'text-emerald-500' : 'smp-subtle'}>
                        {c.supported
                          ? c.power_efficient
                            ? t.settings.hwDecode
                            : t.settings.swDecode
                          : t.settings.unsupported}
                      </span>
                    </div>
                  </div>
                ))}
              </div>
              <div className="pt-1 text-[11px] smp-subtle">
                {t.settings.supportedAudio}: {capabilities.audio_codecs.join(', ').toUpperCase()}
              </div>
            </div>
          ) : (
            <p className="text-xs smp-subtle">{t.settings.probingBrowser}</p>
          )}
        </section>
      </div>

      {/* Active Transcode Jobs */}
      {jobs.length > 0 && (
        <section className="rounded-2xl border p-5 smp-surface">
          <h3 className="mb-3 text-sm font-semibold smp-text-strong">{t.settings.recentJobs}</h3>
          <div className="space-y-2 text-xs">
            {jobs.slice(0, 6).map((j) => (
              <div
                key={j.job_id}
                className="flex items-center justify-between rounded-xl border px-3.5 py-2.5 smp-surface-2"
              >
                <div className="min-w-0">
                  <div className="flex items-center gap-2">
                    <span className="font-mono smp-accent-text">{j.job_id.slice(0, 8)}</span>
                    <span className="rounded px-1.5 py-0.5 uppercase text-[10px] smp-btn-ghost">
                      {j.status}
                    </span>
                    <span className="smp-muted">
                      {t.settings.accelPrefix}: {j.active_acceleration}
                      {j.decode_mode ? ` · ${j.decode_mode}` : ''}
                      {j.fallback_used ? t.settings.fallbackTag : ''}
                    </span>
                  </div>
                </div>
                {(j.status === 'running' || j.status === 'preparing') && (
                  <button
                    onClick={() => handleCancelJob(j.job_id, j.session_id)}
                    className="rounded-lg bg-red-500/15 px-2.5 py-1 text-red-500 hover:bg-red-500/25"
                  >
                    {t.settings.cancel}
                  </button>
                )}
              </div>
            ))}
          </div>
        </section>
      )}

      {/* Optional fframes Extension Card */}
      {fframes && (
        <section className="rounded-2xl border p-5 text-xs smp-surface">
          <div className="flex items-center justify-between">
            <div className="flex items-center gap-2">
              <Sparkles className="h-4 w-4 smp-accent-text" />
              <span className="font-semibold smp-text-strong">{t.settings.fframesTitle}</span>
            </div>
            <span
              className={`rounded-md px-2 py-0.5 font-medium ${
                fframes.available
                  ? 'bg-emerald-500/15 text-emerald-500'
                  : 'smp-surface-2 smp-muted'
              }`}
            >
              {fframes.available ? t.settings.installed : t.settings.optionalOff}
            </span>
          </div>
          <p className="mt-2 smp-muted">{fframes.policy_note}</p>
        </section>
      )}
    </div>
  );
};
