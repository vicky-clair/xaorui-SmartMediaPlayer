/**
 * 媒体服务器连接管理面板：支持新增、测试与移除 Emby / Jellyfin / Plex / WebDAV / Samba (SMB) 媒体源。
 */
import React, { useState } from 'react';
import {
  CheckCircle2,
  ExternalLink,
  FolderArchive,
  Globe,
  Loader2,
  Plus,
  Server,
  Trash2,
  AlertCircle,
} from 'lucide-react';
import type { MediaServer, MediaServerType } from '../types';
import type { Messages } from '../lib/i18n';
import { api } from '../lib/api';

interface ServersPanelProps {
  servers: MediaServer[];
  t: Messages;
  onRefresh: () => void;
}

export const ServersPanel: React.FC<ServersPanelProps> = ({ servers, t, onRefresh }) => {
  const [serverType, setServerType] = useState<MediaServerType>('emby');
  const [name, setName] = useState('');
  const [baseUrl, setBaseUrl] = useState('');
  const [authMode, setAuthMode] = useState<'password' | 'apikey'>('password');
  const [username, setUsername] = useState('');
  const [password, setPassword] = useState('');
  const [domain, setDomain] = useState('');
  const [apiKey, setApiKey] = useState('');
  const [plexToken, setPlexToken] = useState('');
  const [plexPin, setPlexPin] = useState<{
    id: number;
    code: string;
    auth_url: string;
    client_id: string;
  } | null>(null);

  const [testing, setTesting] = useState(false);
  const [saving, setSaving] = useState(false);
  const [statusMsg, setStatusMsg] = useState<{ ok: boolean; text: string } | null>(null);

  const handleTest = async () => {
    setTesting(true);
    setStatusMsg(null);
    try {
      const isEmbyLike = serverType === 'emby' || serverType === 'jellyfin';
      const isFileShare = serverType === 'webdav' || serverType === 'samba';
      const res = await api.testServer({
        server_type: serverType,
        base_url: baseUrl.trim(),
        username:
          (isEmbyLike && authMode === 'password') || (isFileShare && username.trim())
            ? username.trim()
            : undefined,
        password:
          (isEmbyLike && authMode === 'password') || (isFileShare && (username.trim() || password))
            ? password
            : undefined,
        api_key: isEmbyLike && authMode === 'apikey' ? apiKey : undefined,
        access_token: serverType === 'plex' ? plexToken : undefined,
        domain: serverType === 'samba' && domain.trim() ? domain.trim() : undefined,
      });
      setStatusMsg({
        ok: true,
        text: t.servers.testOk(res.server_info.name, res.server_info.version, res.authenticated),
      });
    } catch (err) {
      setStatusMsg({ ok: false, text: err instanceof Error ? err.message : t.servers.testFailed });
    } finally {
      setTesting(false);
    }
  };

  const handleCreate = async (e: React.FormEvent) => {
    e.preventDefault();
    setSaving(true);
    setStatusMsg(null);
    try {
      const isEmbyLike = serverType === 'emby' || serverType === 'jellyfin';
      const isFileShare = serverType === 'webdav' || serverType === 'samba';
      await api.createServer({
        name: name.trim() || undefined,
        server_type: serverType,
        base_url: baseUrl.trim(),
        username:
          (isEmbyLike && authMode === 'password') || (isFileShare && username.trim())
            ? username.trim()
            : undefined,
        password:
          (isEmbyLike && authMode === 'password') || (isFileShare && (username.trim() || password))
            ? password
            : undefined,
        api_key: isEmbyLike && authMode === 'apikey' ? apiKey : undefined,
        access_token: serverType === 'plex' ? plexToken : undefined,
        client_id: plexPin?.client_id,
        domain: serverType === 'samba' && domain.trim() ? domain.trim() : undefined,
      });
      setName('');
      setBaseUrl('');
      setUsername('');
      setPassword('');
      setDomain('');
      setApiKey('');
      setPlexToken('');
      setPlexPin(null);
      setStatusMsg({ ok: true, text: t.servers.savedOk });
      onRefresh();
    } catch (err) {
      setStatusMsg({ ok: false, text: err instanceof Error ? err.message : t.servers.saveFailed });
    } finally {
      setSaving(false);
    }
  };

  const handleStartPlexPin = async () => {
    setStatusMsg(null);
    try {
      const pin = await api.createPlexPin();
      setPlexPin(pin);
    } catch (err) {
      setStatusMsg({ ok: false, text: err instanceof Error ? err.message : t.servers.pinFailed });
    }
  };

  const handleCheckPlexPin = async () => {
    if (!plexPin) return;
    try {
      const res = await api.checkPlexPin(plexPin.id, plexPin.client_id);
      if (res.auth_token) {
        setPlexToken(res.auth_token);
        setStatusMsg({ ok: true, text: t.servers.pinSuccess });
      } else {
        setStatusMsg({ ok: false, text: t.servers.pinPending });
      }
    } catch (err) {
      setStatusMsg({ ok: false, text: err instanceof Error ? err.message : t.servers.pinFailed });
    }
  };

  const handleDelete = async (id: string) => {
    await api.deleteServer(id);
    onRefresh();
  };

  return (
    <div className="mx-auto max-w-4xl space-y-8">
      <section>
        <h2 className="smp-text-strong mb-4 text-lg font-semibold">{t.servers.connectedTitle}</h2>
        {servers.length === 0 ? (
          <div className="smp-surface-2 rounded-2xl border border-dashed p-8 text-center text-sm smp-muted">
            {t.servers.emptyServers}
          </div>
        ) : (
          <div className="grid gap-3 sm:grid-cols-2">
            {servers.map((srv) => (
              <div
                key={srv.id}
                className="smp-surface flex items-center justify-between rounded-xl border p-4"
              >
                <div className="min-w-0">
                  <div className="flex items-center gap-2">
                    {srv.server_type === 'webdav' ? (
                      <Globe className="smp-accent-text h-4 w-4 shrink-0" />
                    ) : srv.server_type === 'samba' ? (
                      <FolderArchive className="smp-accent-text h-4 w-4 shrink-0" />
                    ) : (
                      <Server className="smp-accent-text h-4 w-4 shrink-0" />
                    )}
                    <span className="smp-text-strong truncate font-medium">{srv.name}</span>
                    <span className="smp-accent-soft shrink-0 rounded px-1.5 py-0.5 text-[10px] font-semibold uppercase">
                      {srv.server_type}
                    </span>
                  </div>
                  <div className="mt-1 truncate font-mono text-xs smp-muted">{srv.base_url}</div>
                  <div className="mt-1 text-[11px] smp-subtle">
                    {srv.username
                      ? `${t.servers.userPrefix}: ${srv.username}`
                      : srv.server_type === 'webdav' || srv.server_type === 'samba'
                        ? t.servers.guestAuth
                        : t.servers.tokenAuth}
                    {srv.server_version ? ` · v${srv.server_version}` : ''}
                  </div>
                </div>
                <button
                  onClick={() => handleDelete(srv.id)}
                  className="ml-3 rounded-lg p-2 smp-muted hover:bg-red-500/15 hover:text-red-500 transition"
                  title={t.servers.deleteServer}
                >
                  <Trash2 className="h-4 w-4" />
                </button>
              </div>
            ))}
          </div>
        )}
      </section>

      <section className="smp-surface rounded-2xl border p-6 shadow-sm">
        <div className="mb-5 flex flex-wrap items-center justify-between gap-3">
          <h3 className="smp-text-strong text-base font-semibold">{t.servers.addTitle}</h3>
          <div className="smp-surface-2 flex flex-wrap gap-1 rounded-lg border p-1 text-xs">
            {(['emby', 'jellyfin', 'plex', 'webdav', 'samba'] as MediaServerType[]).map((type) => (
              <button
                key={type}
                type="button"
                onClick={() => {
                  setServerType(type);
                  setStatusMsg(null);
                }}
                className={`shrink-0 whitespace-nowrap rounded-md px-3 py-1.5 font-medium uppercase transition ${
                  serverType === type ? 'smp-btn-primary' : 'smp-muted'
                }`}
              >
                {type === 'webdav' ? 'WebDAV' : type === 'samba' ? 'Samba (SMB)' : type}
              </button>
            ))}
          </div>
        </div>

        <form onSubmit={handleCreate} className="space-y-4">
          <div className="grid gap-4 sm:grid-cols-2">
            <div>
              <label className="mb-1.5 block text-xs smp-muted">{t.servers.serverUrlLabel}</label>
              <input
                required
                value={baseUrl}
                onChange={(e) => setBaseUrl(e.target.value)}
                placeholder={
                  serverType === 'emby'
                    ? 'http://192.168.9.165:8077'
                    : serverType === 'jellyfin'
                      ? 'http://192.168.9.165:8096'
                      : serverType === 'plex'
                        ? 'http://192.168.9.165:32400'
                        : serverType === 'webdav'
                          ? t.servers.webdavUrlPlaceholder
                          : t.servers.smbUrlPlaceholder
                }
                className="smp-input w-full rounded-lg border px-3 py-2 text-sm focus:outline-none"
              />
            </div>
            <div>
              <label className="mb-1.5 block text-xs smp-muted">{t.servers.displayNameLabel}</label>
              <input
                value={name}
                onChange={(e) => setName(e.target.value)}
                placeholder={t.servers.displayNamePlaceholder}
                className="smp-input w-full rounded-lg border px-3 py-2 text-sm focus:outline-none"
              />
            </div>
          </div>

          {serverType === 'emby' || serverType === 'jellyfin' ? (
            <div className="space-y-3">
              <div className="flex gap-4 text-xs">
                <label className="flex items-center gap-1.5 cursor-pointer">
                  <input
                    type="radio"
                    checked={authMode === 'password'}
                    onChange={() => setAuthMode('password')}
                    style={{ accentColor: 'var(--smp-accent)' }}
                  />
                  {t.servers.authPassword}
                </label>
                <label className="flex items-center gap-1.5 cursor-pointer">
                  <input
                    type="radio"
                    checked={authMode === 'apikey'}
                    onChange={() => setAuthMode('apikey')}
                    style={{ accentColor: 'var(--smp-accent)' }}
                  />
                  {t.servers.authApiKey}
                </label>
              </div>
              {authMode === 'password' ? (
                <div className="grid gap-4 sm:grid-cols-2">
                  <div>
                    <label className="mb-1.5 block text-xs smp-muted">{t.servers.username}</label>
                    <input
                      required
                      value={username}
                      onChange={(e) => setUsername(e.target.value)}
                      className="smp-input w-full rounded-lg border px-3 py-2 text-sm focus:outline-none"
                    />
                  </div>
                  <div>
                    <label className="mb-1.5 block text-xs smp-muted">{t.servers.password}</label>
                    <input
                      type="password"
                      value={password}
                      onChange={(e) => setPassword(e.target.value)}
                      className="smp-input w-full rounded-lg border px-3 py-2 text-sm focus:outline-none"
                    />
                  </div>
                </div>
              ) : (
                <div>
                  <label className="mb-1.5 block text-xs smp-muted">
                    {serverType === 'jellyfin'
                      ? t.servers.jellyfinApiKeyLabel
                      : t.servers.apiKeyLabel}
                  </label>
                  <input
                    required
                    type="password"
                    value={apiKey}
                    onChange={(e) => setApiKey(e.target.value)}
                    placeholder={
                      serverType === 'jellyfin'
                        ? t.servers.jellyfinApiKeyPlaceholder
                        : t.servers.apiKeyPlaceholder
                    }
                    className="smp-input w-full rounded-lg border px-3 py-2 text-sm focus:outline-none"
                  />
                </div>
              )}
            </div>
          ) : serverType === 'webdav' || serverType === 'samba' ? (
            <div className="space-y-3">
              <div className="smp-surface-2 rounded-xl border px-3.5 py-2.5 text-xs smp-muted">
                {serverType === 'webdav' ? t.servers.webdavHint : t.servers.smbHint}
              </div>
              <div
                className={`grid gap-4 ${serverType === 'samba' ? 'sm:grid-cols-3' : 'sm:grid-cols-2'}`}
              >
                <div>
                  <label className="mb-1.5 block text-xs smp-muted">
                    {t.servers.username} <span className="smp-subtle">{t.servers.optionalAuthHint}</span>
                  </label>
                  <input
                    value={username}
                    onChange={(e) => setUsername(e.target.value)}
                    className="smp-input w-full rounded-lg border px-3 py-2 text-sm focus:outline-none"
                  />
                </div>
                <div>
                  <label className="mb-1.5 block text-xs smp-muted">
                    {t.servers.password} <span className="smp-subtle">{t.servers.optionalAuthHint}</span>
                  </label>
                  <input
                    type="password"
                    value={password}
                    onChange={(e) => setPassword(e.target.value)}
                    className="smp-input w-full rounded-lg border px-3 py-2 text-sm focus:outline-none"
                  />
                </div>
                {serverType === 'samba' && (
                  <div>
                    <label className="mb-1.5 block text-xs smp-muted">{t.servers.domainLabel}</label>
                    <input
                      value={domain}
                      onChange={(e) => setDomain(e.target.value)}
                      placeholder={t.servers.domainPlaceholder}
                      className="smp-input w-full rounded-lg border px-3 py-2 text-sm focus:outline-none"
                    />
                  </div>
                )}
              </div>
            </div>
          ) : (
            <div className="space-y-3">
              <div className="flex flex-wrap items-center gap-3">
                <button
                  type="button"
                  onClick={handleStartPlexPin}
                  className="smp-btn-ghost rounded-lg border px-3 py-1.5 text-xs font-medium transition"
                >
                  {t.servers.plexPinBtn}
                </button>
                {plexPin && (
                  <>
                    <a
                      href={plexPin.auth_url}
                      target="_blank"
                      rel="noreferrer"
                      className="smp-accent-text flex items-center gap-1 text-xs hover:underline"
                    >
                      {t.servers.plexOpenAuth(plexPin.code)}
                      <ExternalLink className="h-3 w-3" />
                    </a>
                    <button
                      type="button"
                      onClick={handleCheckPlexPin}
                      className="smp-accent-soft rounded-lg px-3 py-1.5 text-xs font-medium"
                    >
                      {t.servers.plexCheckPin}
                    </button>
                  </>
                )}
              </div>
              <div>
                <label className="mb-1.5 block text-xs smp-muted">X-Plex-Token</label>
                <input
                  required
                  type="password"
                  value={plexToken}
                  onChange={(e) => setPlexToken(e.target.value)}
                  placeholder={t.servers.plexTokenPlaceholder}
                  className="smp-input w-full rounded-lg border px-3 py-2 text-sm focus:outline-none"
                />
              </div>
            </div>
          )}

          {statusMsg && (
            <div
              className={`flex items-center gap-2 rounded-lg px-3.5 py-2.5 text-xs ${
                statusMsg.ok
                  ? 'bg-emerald-500/15 text-emerald-500 border border-emerald-500/25'
                  : 'bg-red-500/15 text-red-500 border border-red-500/25'
              }`}
            >
              {statusMsg.ok ? (
                <CheckCircle2 className="h-4 w-4 shrink-0" />
              ) : serverType === 'webdav' || serverType === 'samba' ? (
            <div className="space-y-3">
              <div className="smp-surface-2 rounded-xl border px-3.5 py-2.5 text-xs smp-muted">
                {serverType === 'webdav' ? t.servers.webdavHint : t.servers.smbHint}
              </div>
              <div
                className={`grid gap-4 ${serverType === 'samba' ? 'sm:grid-cols-3' : 'sm:grid-cols-2'}`}
              >
                <div>
                  <label className="mb-1.5 block text-xs smp-muted">
                    {t.servers.username} <span className="smp-subtle">{t.servers.optionalAuthHint}</span>
                  </label>
                  <input
                    value={username}
                    onChange={(e) => setUsername(e.target.value)}
                    className="smp-input w-full rounded-lg border px-3 py-2 text-sm focus:outline-none"
                  />
                </div>
                <div>
                  <label className="mb-1.5 block text-xs smp-muted">
                    {t.servers.password} <span className="smp-subtle">{t.servers.optionalAuthHint}</span>
                  </label>
                  <input
                    type="password"
                    value={password}
                    onChange={(e) => setPassword(e.target.value)}
                    className="smp-input w-full rounded-lg border px-3 py-2 text-sm focus:outline-none"
                  />
                </div>
                {serverType === 'samba' && (
                  <div>
                    <label className="mb-1.5 block text-xs smp-muted">{t.servers.domainLabel}</label>
                    <input
                      value={domain}
                      onChange={(e) => setDomain(e.target.value)}
                      placeholder={t.servers.domainPlaceholder}
                      className="smp-input w-full rounded-lg border px-3 py-2 text-sm focus:outline-none"
                    />
                  </div>
                )}
              </div>
            </div>
          ) : (
                <AlertCircle className="h-4 w-4 shrink-0" />
              )}
              <span>{statusMsg.text}</span>
            </div>
          )}

          <div className="flex items-center gap-3 pt-1">
            <button
              type="button"
              disabled={testing || !baseUrl.trim()}
              onClick={handleTest}
              className="smp-btn-ghost flex items-center gap-1.5 rounded-xl border px-4 py-2 text-sm font-medium disabled:opacity-50 transition"
            >
              {testing && <Loader2 className="h-4 w-4 animate-spin" />}
              {t.servers.testBtn}
            </button>
            <button
              type="submit"
              disabled={saving || !baseUrl.trim()}
              className="smp-btn-primary flex items-center gap-1.5 rounded-xl px-5 py-2 text-sm font-semibold disabled:opacity-50 transition"
            >
              {saving ? <Loader2 className="h-4 w-4 animate-spin" /> : <Plus className="h-4 w-4" />}
              {t.servers.saveBtn}
            </button>
          </div>
        </form>
      </section>
    </div>
  );
};
