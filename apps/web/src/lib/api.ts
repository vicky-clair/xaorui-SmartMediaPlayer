/**
 * SmartMediaPlayer 统一前端 API 客户端（/api/v1/*）。
 * 前端不直接接触任何 Emby / Jellyfin / Plex / WebDAV / Samba 厂商凭据或原始接口。
 */
import type {
  AppSettings,
  FframesClipInfo,
  FframesStatus,
  FileEntryInfo,
  FileListResponse,
  HardwareReport,
  Library,
  MediaItem,
  MediaListPage,
  MediaRootInfo,
  MediaServer,
  MediaServerType,
  MediaSortBy,
  PlaybackCapabilities,
  PlaybackHistoryItem,
  PlaybackMethod,
  PlaybackSession,
  SortOrder,
  TranscodeJob,
} from '../types';

let unauthorizedHandler: (() => void) | null = null;

/** 注册 401 未认证回调，供根组件在开启 SMP_ADMIN_TOKEN 时弹出管理口令解锁框。 */
export function setUnauthorizedHandler(handler: (() => void) | null): void {
  unauthorizedHandler = handler;
}

/** 判断异常是否由 AbortController 主动取消触发（用于静默丢弃过期请求错误，GFR-018）。 */
export function isAbortError(err: unknown): boolean {
  if (!err || typeof err !== 'object') return false;
  return (err as { name?: string }).name === 'AbortError';
}

async function request<T>(url: string, init?: RequestInit): Promise<T> {
  const res = await fetch(url, {
    credentials: 'same-origin',
    ...init,
    headers: {
      'Content-Type': 'application/json',
      ...(init?.headers ?? {}),
    },
  });
  if (res.status === 204) {
    return undefined as T;
  }
  const text = await res.text();
  if (!res.ok) {
    if (res.status === 401 && !url.startsWith('/api/v1/auth/login')) {
      unauthorizedHandler?.();
    }
    let msg = `请求失败 (${res.status})`;
    try {
      const parsed = JSON.parse(text);
      if (parsed?.message) msg = parsed.message;
    } catch {
      if (text) msg = text;
    }
    throw new Error(msg);
  }
  return text ? (JSON.parse(text) as T) : (undefined as T);
}

export const api = {
  health: () =>
    request<{ status: string; database: boolean; transcoder: boolean; version: string }>(
      '/api/v1/health',
    ),

  getAuthStatus: () =>
    request<{ auth_required: boolean; authenticated: boolean }>('/api/v1/auth/status'),

  loginAdmin: (token: string) =>
    request<{ auth_required: boolean; authenticated: boolean }>('/api/v1/auth/login', {
      method: 'POST',
      body: JSON.stringify({ token }),
    }),

  logoutAdmin: () =>
    request<void>('/api/v1/auth/logout', {
      method: 'POST',
    }),

  listServers: () => request<MediaServer[]>('/api/v1/servers'),

  testServer: (payload: {
    server_type: MediaServerType;
    base_url: string;
    username?: string;
    password?: string;
    api_key?: string;
    access_token?: string;
    plex_pin_id?: number;
    client_id?: string;
    domain?: string;
  }) =>
    request<{
      reachable: boolean;
      authenticated: boolean;
      server_info: { name: string; version: string; external_id: string };
      user?: { username: string };
    }>('/api/v1/servers/test', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),

  createServer: (payload: {
    name?: string;
    server_type: MediaServerType;
    base_url: string;
    username?: string;
    password?: string;
    api_key?: string;
    access_token?: string;
    plex_pin_id?: number;
    client_id?: string;
    domain?: string;
  }) =>
    request<MediaServer>('/api/v1/servers', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),

  deleteServer: (serverId: string) =>
    request<void>(`/api/v1/servers/${serverId}`, { method: 'DELETE' }),

  createPlexPin: () =>
    request<{ id: number; code: string; auth_url: string; client_id: string; authorized: boolean }>(
      '/api/v1/servers/plex/pin',
      { method: 'POST' },
    ),

  checkPlexPin: (pinId: number, clientId: string) =>
    request<{ id: number; code: string; auth_url: string; client_id: string; authorized: boolean }>(
      `/api/v1/servers/plex/pin/${pinId}?client_id=${encodeURIComponent(clientId)}`,
    ),

  listLibraries: (serverId?: string, signal?: AbortSignal) => {
    const qs = serverId ? `?server_id=${encodeURIComponent(serverId)}` : '';
    return request<Library[]>(`/api/v1/libraries${qs}`, { signal });
  },

  refreshLibrary: (serverId: string, libraryId?: string) =>
    request<{ ok: boolean }>('/api/v1/libraries/refresh', {
      method: 'POST',
      body: JSON.stringify({ server_id: serverId, library_id: libraryId }),
    }),

  listMedia: (params: {
    server_id?: string;
    library_id?: string;
    parent_id?: string;
    search?: string;
    resume?: boolean;
    latest?: boolean;
    folder_mode?: boolean;
    sort_by?: MediaSortBy;
    sort_order?: SortOrder;
    start_index?: number;
    limit?: number;
    signal?: AbortSignal;
  }) => {
    const sp = new URLSearchParams();
    if (params.server_id) sp.set('server_id', params.server_id);
    if (params.library_id) sp.set('library_id', params.library_id);
    if (params.parent_id) sp.set('parent_id', params.parent_id);
    if (params.search) sp.set('search', params.search);
    if (params.resume) sp.set('resume', 'true');
    if (params.latest) sp.set('latest', 'true');
    if (params.folder_mode) sp.set('folder_mode', 'true');
    if (params.sort_by) sp.set('sort_by', params.sort_by);
    if (params.sort_order) sp.set('sort_order', params.sort_order);
    if (params.start_index) sp.set('start_index', String(params.start_index));
    if (params.limit) sp.set('limit', String(params.limit));
    return request<MediaListPage>(`/api/v1/media?${sp.toString()}`, { signal: params.signal });
  },

  getMediaDetail: (serverId: string, externalId: string, signal?: AbortSignal) =>
    request<MediaItem>(
      `/api/v1/media/${encodeURIComponent(serverId)}/${encodeURIComponent(externalId)}`,
      { signal },
    ),

  updateMediaItem: (
    serverId: string,
    externalId: string,
    payload: { title?: string; overview?: string; year?: number; genres?: string[] },
  ) =>
    request<MediaItem>(
      `/api/v1/media/${encodeURIComponent(serverId)}/${encodeURIComponent(externalId)}`,
      {
        method: 'PATCH',
        body: JSON.stringify(payload),
      },
    ),

  deleteMediaItem: (serverId: string, externalId: string) =>
    request<void>(
      `/api/v1/media/${encodeURIComponent(serverId)}/${encodeURIComponent(externalId)}`,
      { method: 'DELETE' },
    ),

  listFileRoots: () => request<MediaRootInfo[]>('/api/v1/files/roots'),

  listFiles: (
    rootId: string,
    path = '',
    opts?: { search?: string; recursive?: boolean; signal?: AbortSignal },
  ) => {
    const sp = new URLSearchParams({ root_id: rootId, path });
    if (opts?.search?.trim()) sp.set('search', opts.search.trim());
    if (opts?.recursive) sp.set('recursive', 'true');
    return request<FileListResponse>(`/api/v1/files/list?${sp.toString()}`, {
      signal: opts?.signal,
    });
  },

  mkdirFile: (rootId: string, parentPath: string, name: string) =>
    request<FileEntryInfo>('/api/v1/files/mkdir', {
      method: 'POST',
      body: JSON.stringify({ root_id: rootId, parent_path: parentPath, name }),
    }),

  renameFile: (rootId: string, path: string, newName: string) =>
    request<FileEntryInfo>('/api/v1/files/rename', {
      method: 'POST',
      body: JSON.stringify({ root_id: rootId, path, new_name: newName }),
    }),

  moveFile: (rootId: string, path: string, targetDir: string) =>
    request<FileEntryInfo>('/api/v1/files/move', {
      method: 'POST',
      body: JSON.stringify({ root_id: rootId, path, target_dir: targetDir }),
    }),

  deleteFileEntry: (rootId: string, path: string) =>
    request<void>('/api/v1/files/entry', {
      method: 'DELETE',
      body: JSON.stringify({ root_id: rootId, path, confirm: true }),
    }),

  imageUrl: (serverId: string, externalId: string, kind: 'poster' | 'backdrop' = 'poster') =>
    `/api/v1/media/${encodeURIComponent(serverId)}/${encodeURIComponent(externalId)}/image?kind=${kind}`,

  startPlayback: (payload: {
    server_id: string;
    external_item_id: string;
    media_source_id?: string;
    audio_stream_index?: number;
    subtitle_stream_index?: number;
    force_method?: PlaybackMethod;
    max_height?: number;
    max_bitrate_kbps?: number;
    burn_in_subtitle?: boolean;
    start_position_secs?: number;
    capabilities: PlaybackCapabilities;
  }) =>
    request<PlaybackSession>('/api/v1/playback/sessions', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),

  getPlaybackSession: (sessionId: string) =>
    request<PlaybackSession>(`/api/v1/playback/sessions/${encodeURIComponent(sessionId)}`),

  reportProgress: (sessionId: string, position_secs: number, is_paused: boolean) =>
    request<{ ok: boolean; job_alive?: boolean }>(
      `/api/v1/playback/sessions/${encodeURIComponent(sessionId)}/progress`,
      {
        method: 'POST',
        body: JSON.stringify({ position_secs, is_paused }),
      },
    ),

  stopPlayback: (sessionId: string, positionSecs?: number) => {
    const qs = positionSecs != null ? `?position_secs=${positionSecs.toFixed(2)}` : '';
    return fetch(`/api/v1/playback/sessions/${encodeURIComponent(sessionId)}${qs}`, {
      method: 'DELETE',
      credentials: 'same-origin',
      keepalive: true,
    }).then(() => undefined);
  },

  listHistory: () => request<PlaybackHistoryItem[]>('/api/v1/playback/history'),
  listTranscodes: () => request<TranscodeJob[]>('/api/v1/transcodes'),
  cancelTranscode: (jobId: string, sessionId: string) =>
    request<TranscodeJob>(
      `/api/v1/transcodes/${encodeURIComponent(jobId)}/cancel?session_id=${encodeURIComponent(sessionId)}`,
      { method: 'POST' },
    ),

  getHardware: () => request<HardwareReport>('/api/v1/hardware'),
  refreshHardware: () => request<HardwareReport>('/api/v1/hardware/refresh', { method: 'POST' }),

  getSettings: () => request<AppSettings>('/api/v1/settings'),
  saveSettings: (settings: AppSettings) =>
    request<AppSettings>('/api/v1/settings', {
      method: 'PUT',
      body: JSON.stringify(settings),
    }),

  getFframesStatus: () => request<FframesStatus>('/api/v1/extensions/fframes'),
  renderFframesClip: (payload: {
    preset: 'cinema-intro' | 'av-sync';
    title: string;
    subtitle?: string;
    draft?: boolean;
  }) =>
    request<FframesClipInfo>('/api/v1/extensions/fframes/render', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),
  uploadAndRenderStudioClip: (
    payload: {
      file: File;
      title?: string;
      subtitle?: string;
      maxHeight: number;
      prependIntro: boolean;
      startSecs?: string;
      durationSecs?: string;
    },
    onUploadProgress?: (pct: number) => void,
  ): Promise<FframesClipInfo> =>
    new Promise((resolve, reject) => {
      const form = new FormData();
      form.append('file', payload.file);
      if (payload.title?.trim()) form.append('title', payload.title.trim());
      if (payload.subtitle?.trim()) form.append('subtitle', payload.subtitle.trim());
      form.append('max_height', String(payload.maxHeight));
      form.append('prepend_intro', payload.prependIntro ? 'true' : 'false');
      if (payload.startSecs?.trim()) form.append('start_secs', payload.startSecs.trim());
      if (payload.durationSecs?.trim()) form.append('duration_secs', payload.durationSecs.trim());

      const xhr = new XMLHttpRequest();
      xhr.open('POST', '/api/v1/extensions/fframes/render-upload');
      xhr.withCredentials = true;
      xhr.upload.onprogress = (evt) => {
        if (evt.lengthComputable && onUploadProgress) {
          onUploadProgress(Math.min(100, Math.round((evt.loaded / evt.total) * 100)));
        }
      };
      xhr.onload = () => {
        const text = xhr.responseText || '';
        if (xhr.status >= 200 && xhr.status < 300) {
          try {
            resolve(JSON.parse(text) as FframesClipInfo);
          } catch {
            reject(new Error('无法解析渲染结果'));
          }
          return;
        }
        if (xhr.status === 401) {
          unauthorizedHandler?.();
        }
        let msg = `上传渲染失败 (${xhr.status})`;
        try {
          const parsed = JSON.parse(text);
          if (parsed?.message) msg = parsed.message;
        } catch {
          if (text) msg = text;
        }
        reject(new Error(msg));
      };
      xhr.onerror = () => reject(new Error('网络异常，上传中断'));
      xhr.send(form);
    }),
  deleteFframesClip: (filename: string) =>
    request<void>(`/api/v1/extensions/fframes/clips/${encodeURIComponent(filename)}`, {
      method: 'DELETE',
    }),
};
