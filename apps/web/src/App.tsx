/**
 * SmartMediaPlayer 根组件：统一管理 6 色主题、中/英/日三语切换、自适应导航、
 * 首页轮播、媒体库浏览、双模式文件管理、影院工坊与全屏/影院播放器状态。
 */
import React, { useCallback, useEffect, useState } from 'react';
import {
  ArrowDownWideNarrow,
  ArrowUpNarrowWide,
  ChevronLeft,
  Cpu,
  FolderKanban,
  FolderOpen,
  Grid3x3,
  Home,
  LayoutGrid,
  List,
  Loader2,
  Play,
  RefreshCw,
  Search,
  Server,
  Settings,
  Sparkles,
} from 'lucide-react';
import type {
  AppSettings,
  FframesClipInfo,
  FframesStatus,
  FileEntryInfo,
  HardwareReport,
  Library,
  LibraryViewMode,
  MediaItem,
  MediaServer,
  MediaSortBy,
  PlaybackCapabilities,
  PlaybackSession,
  SortOrder,
} from './types';
import { api } from './lib/api';
import { probeClientCapabilities } from './lib/capabilities';
import {
  loadSavedLocale,
  MESSAGES,
  saveLocale,
  type Locale,
} from './lib/i18n';
import { applyTheme, loadSavedTheme, type ThemeId } from './lib/theme';
import { MediaCard } from './components/MediaCard';
import { MediaListRow } from './components/MediaListRow';
import { MediaDetailModal } from './components/MediaDetailModal';
import { VideoPlayer } from './components/VideoPlayer';
import { ServersPanel } from './components/ServersPanel';
import { SettingsPanel } from './components/SettingsPanel';
import { StudioPanel } from './components/StudioPanel';
import { FileManagerPanel } from './components/FileManagerPanel';
import { HomeHeroCarousel } from './components/HomeHeroCarousel';
import { ThemeLangControls } from './components/ThemeLangControls';

type NavTab = 'home' | 'library' | 'files' | 'studio' | 'servers' | 'settings';

type PlaybackQueue =
  | { kind: 'media'; items: MediaItem[]; index: number }
  | { kind: 'studio'; clips: FframesClipInfo[]; index: number }
  | { kind: 'local'; videos: FileEntryInfo[]; siblingSubs: FileEntryInfo[]; index: number };

function isPlayableMediaItem(item: MediaItem): boolean {
  return (
    item.item_type !== 'folder' &&
    item.item_type !== 'series' &&
    item.item_type !== 'season'
  );
}

const DEFAULT_SETTINGS: AppSettings = {
  prefer_direct_play: true,
  prefer_hardware_accel: true,
  allow_software_fallback: true,
  max_transcode_height: 1080,
  max_video_bitrate_kbps: 12000,
  default_subtitle_language: 'chi',
  default_audio_language: 'und',
  subtitle_font_size: 22,
};

const SORT_BY_STORAGE_KEY = 'smp_library_sort_by_v1';
const SORT_ORDER_STORAGE_KEY = 'smp_library_sort_order_v1';
const VIEW_MODE_STORAGE_KEY = 'smp_library_view_mode_v1';

function loadSavedSortBy(): MediaSortBy {
  try {
    const v = localStorage.getItem(SORT_BY_STORAGE_KEY) as MediaSortBy | null;
    if (
      v === 'title' ||
      v === 'date_added' ||
      v === 'date_modified' ||
      v === 'release_date' ||
      v === 'rating' ||
      v === 'runtime'
    ) {
      return v;
    }
  } catch {
    // ignore
  }
  return 'date_modified';
}

function loadSavedSortOrder(): SortOrder {
  try {
    const v = localStorage.getItem(SORT_ORDER_STORAGE_KEY);
    if (v === 'asc' || v === 'desc') return v;
  } catch {
    // ignore
  }
  return 'desc';
}

function loadSavedViewMode(): LibraryViewMode {
  try {
    const v = localStorage.getItem(VIEW_MODE_STORAGE_KEY);
    if (v === 'grid' || v === 'compact' || v === 'detail') return v;
  } catch {
    // ignore
  }
  return 'grid';
}

export const App: React.FC = () => {
  const [theme, setTheme] = useState<ThemeId>(loadSavedTheme);
  const [locale, setLocale] = useState<Locale>(loadSavedLocale);
  const t = MESSAGES[locale];

  const [tab, setTab] = useState<NavTab>('home');
  const [servers, setServers] = useState<MediaServer[]>([]);
  const [libraries, setLibraries] = useState<Library[]>([]);
  const [resumeItems, setResumeItems] = useState<MediaItem[]>([]);
  const [latestItems, setLatestItems] = useState<MediaItem[]>([]);
  const [browseItems, setBrowseItems] = useState<MediaItem[]>([]);
  const [browseTotalCount, setBrowseTotalCount] = useState<number>(0);
  const [sortBy, setSortBy] = useState<MediaSortBy>(loadSavedSortBy);
  const [sortOrder, setSortOrder] = useState<SortOrder>(loadSavedSortOrder);
  const [viewMode, setViewMode] = useState<LibraryViewMode>(loadSavedViewMode);
  const [selectedLibrary, setSelectedLibrary] = useState<Library | null>(null);
  const [parentTrail, setParentTrail] = useState<{ id: string; title: string; serverId: string }[]>(
    [],
  );
  const [searchText, setSearchText] = useState('');
  const [loading, setLoading] = useState(true);

  const [capabilities, setCapabilities] = useState<PlaybackCapabilities | null>(null);
  const [hardware, setHardware] = useState<HardwareReport | null>(null);
  const [settings, setSettings] = useState<AppSettings>(DEFAULT_SETTINGS);
  const [fframesStatus, setFframesStatus] = useState<FframesStatus | null>(null);

  const [detailItem, setDetailItem] = useState<MediaItem | null>(null);
  const [detailContextItems, setDetailContextItems] = useState<MediaItem[] | null>(null);
  const [activePlayback, setActivePlayback] = useState<{
    item: MediaItem;
    session: PlaybackSession;
    queue?: PlaybackQueue;
  } | null>(null);
  const [startingPlayback, setStartingPlayback] = useState(false);
  const [toastError, setToastError] = useState<string | null>(null);

  useEffect(() => {
    applyTheme(theme);
  }, [theme]);

  useEffect(() => {
    saveLocale(locale);
  }, [locale]);

  useEffect(() => {
    try {
      localStorage.setItem(SORT_BY_STORAGE_KEY, sortBy);
      localStorage.setItem(SORT_ORDER_STORAGE_KEY, sortOrder);
      localStorage.setItem(VIEW_MODE_STORAGE_KEY, viewMode);
    } catch {
      // ignore
    }
  }, [sortBy, sortOrder, viewMode]);

  const loadCoreData = useCallback(async () => {
    setLoading(true);
    try {
      const [srvs, libs, hw, cfg, ff] = await Promise.all([
        api.listServers().catch(() => []),
        api.listLibraries().catch(() => []),
        api.getHardware().catch(() => null),
        api.getSettings().catch(() => DEFAULT_SETTINGS),
        api.getFframesStatus().catch(() => null),
      ]);
      setServers(srvs);
      setLibraries(libs);
      setHardware(hw);
      setSettings(cfg);
      setFframesStatus(ff);

      if (srvs.length > 0) {
        const [resPage, latPage] = await Promise.all([
          api.listMedia({ resume: true, limit: 12 }).catch(() => ({ items: [], total_count: 0 })),
          api.listMedia({ latest: true, limit: 24 }).catch(() => ({ items: [], total_count: 0 })),
        ]);
        setResumeItems(resPage.items);
        setLatestItems(latPage.items);
      } else {
        setResumeItems([]);
        setLatestItems([]);
      }
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void probeClientCapabilities().then(setCapabilities);
    void loadCoreData();
  }, [loadCoreData]);

  // Browse library / search / series children
  const fetchBrowse = useCallback(
    async (opts: {
      library?: Library | null;
      parent?: { id: string; serverId: string } | null;
      search?: string;
      sortBy?: MediaSortBy;
      sortOrder?: SortOrder;
    }) => {
      setLoading(true);
      try {
        const page = await api.listMedia({
          server_id: opts.parent?.serverId ?? opts.library?.server_id,
          library_id: opts.parent ? undefined : opts.library?.external_id,
          parent_id: opts.parent?.id,
          search: opts.search?.trim() || undefined,
          sort_by: opts.sortBy ?? sortBy,
          sort_order: opts.sortOrder ?? sortOrder,
          limit: 60,
        });
        setBrowseItems(page.items);
        setBrowseTotalCount(page.total_count || page.items.length);
      } catch (err) {
        setToastError(err instanceof Error ? err.message : t.home.loadMediaError);
      } finally {
        setLoading(false);
      }
    },
    [sortBy, sortOrder, t.home.loadMediaError],
  );

  const openLibrary = (lib: Library) => {
    setSelectedLibrary(lib);
    setParentTrail([]);
    setTab('library');
    void fetchBrowse({ library: lib });
  };

  const handleSortChange = (nextSortBy: MediaSortBy, nextSortOrder: SortOrder) => {
    setSortBy(nextSortBy);
    setSortOrder(nextSortOrder);
    const currentParent =
      parentTrail.length > 0
        ? {
            id: parentTrail[parentTrail.length - 1].id,
            serverId: parentTrail[parentTrail.length - 1].serverId,
          }
        : null;
    void fetchBrowse({
      library: currentParent ? null : selectedLibrary,
      parent: currentParent,
      search: currentParent ? undefined : searchText,
      sortBy: nextSortBy,
      sortOrder: nextSortOrder,
    });
  };

  // 播放器关闭后仅在后台静默刷新「继续观看」，避免触发整页转圈重拉所有服务器
  const refreshResumeSilent = useCallback(async () => {
    if (servers.length === 0) return;
    try {
      const resPage = await api.listMedia({ resume: true, limit: 12 });
      setResumeItems(resPage.items);
    } catch {
      // ignore background refresh error
    }
  }, [servers.length]);

  const handleRefreshLibraryNow = async () => {
    const targetServerId =
      parentTrail.length > 0
        ? parentTrail[parentTrail.length - 1].serverId
        : selectedLibrary?.server_id;
    if (targetServerId) {
      await api
        .refreshLibrary(targetServerId, selectedLibrary?.external_id)
        .catch(() => {});
    }
    const currentParent =
      parentTrail.length > 0
        ? {
            id: parentTrail[parentTrail.length - 1].id,
            serverId: parentTrail[parentTrail.length - 1].serverId,
          }
        : null;
    void fetchBrowse({
      library: currentParent ? null : selectedLibrary,
      parent: currentParent,
      search: currentParent ? undefined : searchText,
    });
  };

  const handleSelectLibraryItem = (item: MediaItem) => {
    if (item.item_type === 'folder') {
      handleBrowseChildren(item);
    } else {
      setDetailContextItems(browseItems);
      setDetailItem(item);
    }
  };

  const handleSearchSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    if (!searchText.trim()) return;
    setSelectedLibrary(null);
    setParentTrail([]);
    setTab('library');
    void fetchBrowse({ search: searchText });
  };

  const handleBrowseChildren = (item: MediaItem) => {
    setDetailItem(null);
    const next = [...parentTrail, { id: item.external_id, title: item.title, serverId: item.server_id }];
    setParentTrail(next);
    setTab('library');
    void fetchBrowse({ parent: { id: item.external_id, serverId: item.server_id } });
  };

  const handleStepBack = () => {
    if (parentTrail.length > 1) {
      const next = parentTrail.slice(0, -1);
      setParentTrail(next);
      const top = next[next.length - 1];
      void fetchBrowse({ parent: { id: top.id, serverId: top.serverId } });
    } else {
      setParentTrail([]);
      void fetchBrowse({ library: selectedLibrary, search: searchText });
    }
  };

  const refreshStudio = useCallback(async () => {
    const ff = await api.getFframesStatus().catch(() => null);
    setFframesStatus(ff);
  }, []);

  const handlePlayStudioClip = async (clip: FframesClipInfo) => {
    const caps = capabilities ?? (await probeClientCapabilities());
    setCapabilities(caps);
    const hasSub = Boolean(clip.subtitle_url);
    const pseudoItem: MediaItem = {
      server_id: 'fframes-studio',
      server_type: 'emby',
      external_id: clip.filename,
      title: clip.title,
      item_type: 'video',
      overview: clip.subtitle,
      runtime_secs: clip.duration_secs,
      watched: false,
      genres: [],
      has_poster: false,
      has_backdrop: false,
      media_sources: [],
    };
    const pseudoSession: PlaybackSession = {
      session_id: `studio-${clip.filename}`,
      server_id: 'fframes-studio',
      server_type: 'emby',
      external_item_id: clip.filename,
      media_source_id: clip.filename,
      decision: {
        method: 'direct_play',
        target_container: 'mp4',
        subtitle_mode: hasSub ? 'sidecar_vtt' : 'none',
        selected_subtitle_stream_index: hasSub ? 0 : null,
        acceleration: 'none',
        reason: 'client_compatible_direct_play',
        explanation:
          clip.preset === 'av-sync'
            ? 'Direct Play fframes 1080p H.264/AAC + WebVTT sync subtitle track.'
            : 'Direct Play fframes 1080p H.264/AAC custom cinema intro.',
      },
      stream_type: 'native',
      playback_url: clip.playback_url,
      subtitles: hasSub
        ? [
            {
              stream_index: 0,
              language: locale === 'ja' ? 'jpn' : locale === 'en' ? 'eng' : 'chi',
              title: `${t.studio.vttTag} (Sync)`,
              codec: 'webvtt',
              is_default: true,
              is_forced: false,
              is_text_based: true,
              url: clip.subtitle_url,
            },
          ]
        : [],
      audio_tracks: [
        {
          index: 1,
          codec: 'aac',
          channels: 2,
          language: 'und',
          title: 'AAC 48kHz',
          is_default: true,
        },
      ],
      duration_secs: clip.duration_secs,
      start_position_secs: 0,
      created_at: clip.created_at,
    };
    const allClips = fframesStatus?.clips ?? [clip];
    const clipIdx = allClips.findIndex((c) => c.filename === clip.filename);
    const queue: PlaybackQueue | undefined =
      allClips.length > 1 && clipIdx >= 0
        ? { kind: 'studio', clips: allClips, index: clipIdx }
        : undefined;
    setActivePlayback({ item: pseudoItem, session: pseudoSession, queue });
  };

  const handlePlayLocalFile = async (
    entry: FileEntryInfo,
    siblingVttSubs: FileEntryInfo[],
    siblingVideos?: FileEntryInfo[],
  ) => {
    if (!entry.stream_url) return;
    const caps = capabilities ?? (await probeClientCapabilities());
    setCapabilities(caps);
    const stem = entry.name.replace(/\.[^.]+$/, '').toLowerCase();
    const matchedSubs = siblingVttSubs
      .filter((s) => s.stream_url)
      .sort((a, b) => {
        const aMatch = a.name.toLowerCase().startsWith(stem) ? 0 : 1;
        const bMatch = b.name.toLowerCase().startsWith(stem) ? 0 : 1;
        return aMatch - bMatch;
      });
    const pseudoItem: MediaItem = {
      server_id: 'fframes-studio',
      server_type: 'jellyfin',
      external_id: entry.rel_path,
      title: entry.name,
      item_type: 'video',
      watched: false,
      genres: [],
      has_poster: false,
      has_backdrop: false,
      file_path: entry.rel_path,
      media_sources: [],
    };
    const pseudoSession: PlaybackSession = {
      session_id: `local-${entry.rel_path}`,
      server_id: 'fframes-studio',
      server_type: 'jellyfin',
      external_item_id: entry.rel_path,
      media_source_id: entry.rel_path,
      decision: {
        method: 'direct_play',
        target_container: entry.extension || 'mp4',
        subtitle_mode: matchedSubs.length > 0 ? 'sidecar_vtt' : 'none',
        selected_subtitle_stream_index: matchedSubs.length > 0 ? 0 : null,
        acceleration: 'none',
        reason: 'client_compatible_direct_play',
        explanation: `Direct Play mounted media file (${entry.rel_path}) with HTTP 206 byte-range support.`,
      },
      stream_type: 'native',
      playback_url: entry.stream_url,
      subtitles: matchedSubs.map((s, idx) => ({
        stream_index: idx,
        language: 'und',
        title: s.name,
        codec: 'webvtt',
        is_default: idx === 0,
        is_forced: false,
        is_text_based: true,
        url: s.stream_url,
      })),
      audio_tracks: [],
      start_position_secs: 0,
      created_at: new Date().toISOString(),
    };
    const videosList =
      siblingVideos && siblingVideos.length > 0 ? siblingVideos : [entry];
    const videoIdx = videosList.findIndex((v) => v.rel_path === entry.rel_path);
    const queue: PlaybackQueue | undefined =
      videosList.length > 1 && videoIdx >= 0
        ? {
            kind: 'local',
            videos: videosList,
            siblingSubs: siblingVttSubs,
            index: videoIdx,
          }
        : undefined;
    setActivePlayback({ item: pseudoItem, session: pseudoSession, queue });
  };

  const resolveMediaQueue = (
    item: MediaItem,
    explicitQueue?: PlaybackQueue,
  ): PlaybackQueue | undefined => {
    if (explicitQueue) return explicitQueue;
    const candidates = [detailContextItems, browseItems, latestItems, resumeItems];
    for (const list of candidates) {
      if (!list || list.length === 0) continue;
      const playable = list.filter(isPlayableMediaItem);
      const idx = playable.findIndex(
        (it) => it.server_id === item.server_id && it.external_id === item.external_id,
      );
      if (idx >= 0) {
        return playable.length > 1
          ? { kind: 'media', items: playable, index: idx }
          : undefined;
      }
    }
    return undefined;
  };

  const handleStartPlay = async (
    item: MediaItem,
    opts: {
      audioStreamIndex?: number;
      subtitleStreamIndex?: number;
      startPositionSecs: number;
      queueOverride?: PlaybackQueue;
    },
  ) => {
    setStartingPlayback(true);
    setToastError(null);
    try {
      const caps = capabilities ?? (await probeClientCapabilities());
      const session = await api.startPlayback({
        server_id: item.server_id,
        external_item_id: item.external_id,
        audio_stream_index: opts.audioStreamIndex,
        subtitle_stream_index: opts.subtitleStreamIndex,
        start_position_secs: opts.startPositionSecs,
        capabilities: caps,
      });
      const queue = resolveMediaQueue(item, opts.queueOverride);
      setDetailItem(null);
      setActivePlayback({ item, session, queue });
    } catch (err) {
      setToastError(err instanceof Error ? err.message : t.home.startPlayError);
    } finally {
      setStartingPlayback(false);
    }
  };

  const getAdjacentPlayback = (delta: -1 | 1) => {
    const q = activePlayback?.queue;
    if (!q) return null;
    const nextIdx = q.index + delta;
    if (q.kind === 'media') {
      if (nextIdx < 0 || nextIdx >= q.items.length) return null;
      const target = q.items[nextIdx];
      return {
        title: target.series_name ? `${target.series_name} · ${target.title}` : target.title,
        play: () => {
          if (startingPlayback) return;
          void handleStartPlay(target, {
            startPositionSecs: 0,
            queueOverride: { kind: 'media', items: q.items, index: nextIdx },
          });
        },
      };
    }
    if (q.kind === 'studio') {
      if (nextIdx < 0 || nextIdx >= q.clips.length) return null;
      const target = q.clips[nextIdx];
      return {
        title: target.title,
        play: () => {
          if (startingPlayback) return;
          void handlePlayStudioClip(target);
        },
      };
    }
    if (nextIdx < 0 || nextIdx >= q.videos.length) return null;
    const target = q.videos[nextIdx];
    return {
      title: target.name,
      play: () => {
        if (startingPlayback) return;
        void handlePlayLocalFile(target, q.siblingSubs, q.videos);
      },
    };
  };

  const prevAdjacent = getAdjacentPlayback(-1);
  const nextAdjacent = getAdjacentPlayback(1);

  const hwBadge =
    hardware?.recommended_acceleration && hardware.recommended_acceleration !== 'software'
      ? t.nav.hwAccelBadge(hardware.recommended_acceleration)
      : t.nav.swReadyBadge;

  const navItems: { id: NavTab; label: string; icon: React.ComponentType<{ className?: string }> }[] = [
    { id: 'home', label: t.nav.home, icon: Home },
    { id: 'library', label: t.nav.library, icon: FolderOpen },
    { id: 'files', label: t.nav.files, icon: FolderKanban },
    { id: 'studio', label: t.nav.studio, icon: Sparkles },
    { id: 'servers', label: t.nav.servers, icon: Server },
    { id: 'settings', label: t.nav.settings, icon: Settings },
  ];

  return (
    <div className="min-h-screen smp-page">
      {/* Slim Responsive Top Navigation (Never wraps or squishes buttons at any width) */}
      <header className="sticky top-0 z-30 border-b backdrop-blur-xl smp-header">
        <div className="mx-auto flex h-14 sm:h-16 max-w-[1600px] items-center justify-between gap-2 sm:gap-4 px-3 sm:px-6 lg:px-8">
          {/* Brand + Desktop Nav */}
          <div className="flex items-center gap-4 xl:gap-6 min-w-0">
            <button
              onClick={() => setTab('home')}
              className="flex shrink-0 items-center gap-2 text-left whitespace-nowrap"
            >
              <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg shadow-md smp-btn-primary">
                <Play className="h-4 w-4 ml-0.5 fill-current" />
              </div>
              <span className="hidden text-sm font-bold tracking-tight smp-text-strong sm:inline whitespace-nowrap">
                SmartMediaPlayer
              </span>
            </button>

            <nav className="hidden items-center gap-1 xl:flex">
              {navItems.map(({ id, label, icon: Icon }) => (
                <button
                  key={id}
                  onClick={() => {
                    setTab(id);
                    if (id === 'library' && browseItems.length === 0 && libraries.length > 0) {
                      openLibrary(libraries[0]);
                    }
                  }}
                  className={`flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-lg px-3 py-1.5 text-xs font-medium transition ${
                    tab === id ? 'smp-accent-soft' : 'smp-muted hover:opacity-100'
                  }`}
                >
                  <Icon className="h-3.5 w-3.5 shrink-0" />
                  <span>{label}</span>
                </button>
              ))}
            </nav>
          </div>

          {/* Right Controls: Search + 6-Theme Swatches + Language + HW Badge */}
          <div className="flex items-center gap-2 sm:gap-2.5 shrink-0">
            {servers.length > 0 && (
              <form onSubmit={handleSearchSubmit} className="relative hidden md:block">
                <Search className="pointer-events-none absolute left-3 top-1/2 h-3.5 w-3.5 -translate-y-1/2 smp-subtle" />
                <input
                  value={searchText}
                  onChange={(e) => setSearchText(e.target.value)}
                  placeholder={t.nav.searchPlaceholder}
                  className="w-36 rounded-full border py-1.5 pl-8 pr-3 text-xs focus:w-48 focus:outline-none transition-all smp-input"
                />
              </form>
            )}

            <ThemeLangControls
              theme={theme}
              onThemeChange={setTheme}
              locale={locale}
              onLocaleChange={setLocale}
            />

            <button
              onClick={() => setTab('settings')}
              className="hidden shrink-0 items-center gap-1.5 whitespace-nowrap rounded-full border px-3 py-1.5 text-[11px] font-medium transition 2xl:flex smp-surface smp-muted hover:opacity-100"
              title={t.nav.hwTooltip}
            >
              <Cpu className="h-3 w-3 shrink-0 smp-accent-text" />
              <span>{hwBadge}</span>
            </button>
          </div>
        </div>

        {/* Clean Scrollable Secondary Nav Strip for <1280px (Tablet / Laptop / Mobile) */}
        <div
          className="no-scrollbar flex items-center gap-1.5 overflow-x-auto border-t px-3 py-1.5 sm:px-6 xl:hidden"
          style={{ borderColor: 'var(--smp-border)' }}
        >
          {navItems.map(({ id, label, icon: Icon }) => (
            <button
              key={id}
              onClick={() => {
                setTab(id);
                if (id === 'library' && browseItems.length === 0 && libraries.length > 0) {
                  openLibrary(libraries[0]);
                }
              }}
              className={`flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-lg px-3 py-1.5 text-xs font-medium transition ${
                tab === id ? 'smp-accent-soft' : 'smp-muted'
              }`}
            >
              <Icon className="h-3.5 w-3.5 shrink-0" />
              <span>{label}</span>
            </button>
          ))}
        </div>
      </header>

      {/* Toast Error */}
      {toastError && (
        <div className="mx-auto mt-4 max-w-[1600px] px-3 sm:px-6 lg:px-8">
          <div className="flex items-center justify-between gap-3 rounded-xl border border-red-500/30 bg-red-500/10 px-4 py-2.5 text-xs text-red-500">
            <span>{toastError}</span>
            <button
              onClick={() => setToastError(null)}
              className="shrink-0 whitespace-nowrap font-medium hover:underline"
            >
              {t.nav.close}
            </button>
          </div>
        </div>
      )}

      {/* Main Content */}
      <main className="mx-auto max-w-[1600px] px-3 py-5 sm:px-6 sm:py-7 lg:px-8 lg:py-8">
        {loading && tab === 'home' && servers.length === 0 ? (
          <div className="flex h-64 items-center justify-center">
            <Loader2 className="h-7 w-7 animate-spin smp-accent-text" />
          </div>
        ) : tab === 'home' ? (
          <div className="space-y-8 sm:space-y-10">
            {/* Cinematic Responsive Hero Banner Carousel */}
            <HomeHeroCarousel
              hasServers={servers.length > 0}
              resumeItems={resumeItems}
              latestItems={latestItems}
              studioClips={fframesStatus?.clips ?? []}
              t={t}
              onSelectMedia={setDetailItem}
              onQuickPlayMedia={(item) => {
                if (
                  item.item_type === 'folder' ||
                  item.item_type === 'series' ||
                  item.item_type === 'season'
                ) {
                  setDetailItem(item);
                } else {
                  void handleStartPlay(item, {
                    startPositionSecs: item.resume_position_secs ?? 0,
                  });
                }
              }}
              onPlayStudioClip={(clip) => void handlePlayStudioClip(clip)}
              onGoServers={() => setTab('servers')}
              onGoFiles={() => setTab('files')}
              onGoStudio={() => setTab('studio')}
            />

            {servers.length === 0 ? (
              /* Studio Showcase + Quick Actions below carousel when no server yet */
              fframesStatus && fframesStatus.clips.length > 0 ? (
                <section>
                  <div className="mb-3.5 flex items-center justify-between gap-3">
                    <h2 className="text-base font-semibold smp-text-strong">
                      {t.home.studioShowcase}
                    </h2>
                    <button
                      onClick={() => setTab('studio')}
                      className="shrink-0 whitespace-nowrap text-xs font-medium transition smp-accent-text hover:opacity-80"
                    >
                      {t.home.customizeRender}
                    </button>
                  </div>
                  <div className="grid gap-4 sm:gap-5 sm:grid-cols-2 lg:grid-cols-3">
                    {fframesStatus.clips.slice(0, 3).map((clip) => (
                      <button
                        key={clip.filename}
                        onClick={() => void handlePlayStudioClip(clip)}
                        className="group overflow-hidden rounded-2xl border text-left shadow-sm transition hover:-translate-y-1 smp-surface"
                      >
                        <div className="relative aspect-video w-full overflow-hidden bg-slate-950">
                          {clip.poster_url && (
                            <img
                              src={clip.poster_url}
                              alt={clip.title}
                              className="h-full w-full object-cover transition-transform duration-300 group-hover:scale-105"
                            />
                          )}
                          <div className="absolute inset-0 bg-gradient-to-t from-black/75 via-transparent to-transparent" />
                          <div className="absolute bottom-3 left-4 right-4 flex items-end justify-between gap-2">
                            <div className="min-w-0">
                              <div className="truncate text-sm font-semibold text-white">
                                {clip.title}
                              </div>
                              <div className="truncate text-xs text-slate-300">{clip.subtitle}</div>
                            </div>
                            <div className="flex h-10 w-10 shrink-0 items-center justify-center rounded-full shadow-lg smp-btn-primary">
                              <Play className="h-4 w-4 ml-0.5 fill-current" />
                            </div>
                          </div>
                        </div>
                      </button>
                    ))}
                  </div>
                </section>
              ) : null
            ) : (
              <>
                {/* Libraries Strip */}
                {libraries.length > 0 && (
                  <section>
                    <h2 className="mb-3.5 text-base font-semibold smp-text-strong">
                      {t.home.libraries}
                    </h2>
                    <div className="grid grid-cols-2 gap-3 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6">
                      {libraries.map((lib) => (
                        <button
                          key={`${lib.server_id}-${lib.external_id}`}
                          onClick={() => openLibrary(lib)}
                          className="group flex items-center justify-between gap-2 rounded-xl border px-3.5 py-3 text-left transition hover:-translate-y-0.5 smp-surface"
                        >
                          <div className="min-w-0">
                            <div className="truncate text-sm font-medium smp-text-strong">
                              {lib.name}
                            </div>
                            <div className="mt-0.5 truncate text-[11px] uppercase smp-subtle">
                              {lib.server_type} · {lib.collection_type}
                            </div>
                          </div>
                          <FolderOpen className="h-4 w-4 shrink-0 smp-subtle group-hover:smp-accent-text" />
                        </button>
                      ))}
                    </div>
                  </section>
                )}

                {/* Continue Watching */}
                {resumeItems.length > 0 && (
                  <section>
                    <h2 className="mb-3.5 text-base font-semibold smp-text-strong">
                      {t.home.continueWatching}
                    </h2>
                    <div className="grid grid-cols-2 gap-3.5 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6 2xl:grid-cols-7">
                      {resumeItems.map((it) => (
                        <MediaCard
                          key={`${it.server_id}-${it.external_id}`}
                          item={it}
                          onSelect={setDetailItem}
                        />
                      ))}
                    </div>
                  </section>
                )}

                {/* Recently Added */}
                <section>
                  <h2 className="mb-3.5 text-base font-semibold smp-text-strong">
                    {t.home.recentlyAdded}
                  </h2>
                  {latestItems.length === 0 ? (
                    <p className="text-sm smp-subtle">{t.home.emptyRecent}</p>
                  ) : (
                    <div className="grid grid-cols-2 gap-3.5 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6 2xl:grid-cols-7">
                      {latestItems.map((it) => (
                        <MediaCard
                          key={`${it.server_id}-${it.external_id}`}
                          item={it}
                          onSelect={setDetailItem}
                        />
                      ))}
                    </div>
                  )}
                </section>
              </>
            )}
          </div>
        ) : tab === 'library' ? (
          <div className="space-y-5">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div className="flex items-center gap-2.5 min-w-0">
                {parentTrail.length > 0 && (
                  <button
                    onClick={handleStepBack}
                    className="flex shrink-0 items-center gap-1 whitespace-nowrap rounded-lg border px-2.5 py-1.5 text-xs smp-btn-ghost"
                  >
                    <ChevronLeft className="h-3.5 w-3.5" />
                    {t.home.back}
                  </button>
                )}
                <h2 className="truncate text-lg font-semibold smp-text-strong">
                  {parentTrail.length > 0
                    ? parentTrail[parentTrail.length - 1].title
                    : selectedLibrary
                      ? selectedLibrary.name
                      : searchText
                        ? `${t.home.searchPrefix}: ${searchText}`
                        : t.home.allMedia}
                </h2>
                {!loading && browseItems.length > 0 && (
                  <span className="smp-surface-2 smp-subtle shrink-0 whitespace-nowrap rounded-full border px-2.5 py-0.5 text-[11px] font-medium">
                    {t.library.totalCount(browseTotalCount)}
                  </span>
                )}
              </div>

              {/* 排序方式 + 正序/倒序 + 多视图切换工具栏 */}
              <div className="flex flex-wrap items-center gap-2">
                <div className="flex items-center gap-1.5">
                  <select
                    aria-label={t.library.sortLabel}
                    value={sortBy}
                    onChange={(e) => handleSortChange(e.target.value as MediaSortBy, sortOrder)}
                    className="smp-input shrink-0 rounded-lg border px-2.5 py-1.5 text-xs font-medium focus:outline-none"
                  >
                    <option value="date_modified">{t.library.sortDateModified}</option>
                    <option value="date_added">{t.library.sortDateAdded}</option>
                    <option value="title">{t.library.sortTitle}</option>
                    <option value="release_date">{t.library.sortReleaseDate}</option>
                    <option value="runtime">{t.library.sortRuntime}</option>
                    <option value="rating">{t.library.sortRating}</option>
                  </select>

                  <button
                    type="button"
                    onClick={() =>
                      handleSortChange(sortBy, sortOrder === 'asc' ? 'desc' : 'asc')
                    }
                    className="smp-btn-ghost inline-flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-lg border px-2.5 py-1.5 text-xs font-medium transition"
                    title={sortOrder === 'asc' ? t.library.sortAsc : t.library.sortDesc}
                  >
                    {sortOrder === 'asc' ? (
                      <>
                        <ArrowUpNarrowWide className="h-3.5 w-3.5 shrink-0 smp-accent-text" />
                        <span>{t.library.sortAsc}</span>
                      </>
                    ) : (
                      <>
                        <ArrowDownWideNarrow className="h-3.5 w-3.5 shrink-0 smp-accent-text" />
                        <span>{t.library.sortDesc}</span>
                      </>
                    )}
                  </button>
                  <button
                    type="button"
                    onClick={() => void handleRefreshLibraryNow()}
                    disabled={loading}
                    className="smp-btn-ghost inline-flex shrink-0 items-center justify-center rounded-lg border p-1.5 text-xs font-medium transition disabled:opacity-50"
                    title={t.files.scanLibrary}
                  >
                    <RefreshCw className={`h-3.5 w-3.5 ${loading ? 'animate-spin' : ''}`} />
                  </button>
                </div>

                {/* 视图切换：海报网格 / 紧凑墙 / 详细列表 */}
                <div className="smp-surface-2 flex shrink-0 items-center gap-0.5 rounded-lg border p-0.5 text-xs">
                  {(
                    [
                      { id: 'grid', label: t.library.viewGrid, icon: LayoutGrid },
                      { id: 'compact', label: t.library.viewCompact, icon: Grid3x3 },
                      { id: 'detail', label: t.library.viewDetail, icon: List },
                    ] as {
                      id: LibraryViewMode;
                      label: string;
                      icon: React.ComponentType<{ className?: string }>;
                    }[]
                  ).map(({ id, label, icon: Icon }) => (
                    <button
                      key={id}
                      type="button"
                      onClick={() => setViewMode(id)}
                      title={label}
                      className={`inline-flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-md px-2.5 py-1 text-xs font-medium transition ${
                        viewMode === id ? 'smp-btn-primary' : 'smp-muted hover:opacity-100'
                      }`}
                    >
                      <Icon className="h-3.5 w-3.5 shrink-0" />
                      <span className="hidden sm:inline">{label}</span>
                    </button>
                  ))}
                </div>
              </div>
            </div>

            {/* 媒体库快捷切换胶囊条 */}
            {libraries.length > 0 && (
              <div className="no-scrollbar flex max-w-full items-center gap-1.5 overflow-x-auto pb-1">
                {libraries.map((lib) => (
                  <button
                    key={`${lib.server_id}-${lib.external_id}`}
                    onClick={() => openLibrary(lib)}
                    className={`shrink-0 whitespace-nowrap rounded-full px-3 py-1 text-xs font-medium transition ${
                      selectedLibrary?.external_id === lib.external_id &&
                      selectedLibrary?.server_id === lib.server_id
                        ? 'smp-btn-primary'
                        : 'border smp-btn-ghost'
                    }`}
                  >
                    {lib.name}
                  </button>
                ))}
              </div>
            )}

            {loading ? (
              <div className="flex h-48 items-center justify-center">
                <Loader2 className="h-6 w-6 animate-spin smp-accent-text" />
              </div>
            ) : browseItems.length === 0 ? (
              <div className="rounded-2xl border p-10 text-center text-sm smp-surface smp-muted">
                {t.home.emptyLibrary}
              </div>
            ) : viewMode === 'detail' ? (
              <div className="space-y-2.5">
                {browseItems.map((it) => (
                  <MediaListRow
                    key={`${it.server_id}-${it.external_id}`}
                    item={it}
                    t={t}
                    onSelect={handleSelectLibraryItem}
                    onQuickPlay={(media) =>
                      void handleStartPlay(media, {
                        startPositionSecs: media.resume_position_secs ?? 0,
                      })
                    }
                  />
                ))}
              </div>
            ) : viewMode === 'compact' ? (
              <div className="grid grid-cols-3 gap-2.5 sm:grid-cols-4 md:grid-cols-6 lg:grid-cols-7 xl:grid-cols-8 2xl:grid-cols-9">
                {browseItems.map((it) => (
                  <MediaCard
                    key={`${it.server_id}-${it.external_id}`}
                    item={it}
                    onSelect={handleSelectLibraryItem}
                  />
                ))}
              </div>
            ) : (
              <div className="grid grid-cols-2 gap-3.5 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6 2xl:grid-cols-7">
                {browseItems.map((it) => (
                  <MediaCard
                    key={`${it.server_id}-${it.external_id}`}
                    item={it}
                    onSelect={handleSelectLibraryItem}
                  />
                ))}
              </div>
            )}
          </div>
        ) : tab === 'files' ? (
          <FileManagerPanel
            servers={servers}
            libraries={libraries}
            t={t}
            onGoServers={() => setTab('servers')}
            onPlayServerItem={(it, siblings) => {
              setDetailContextItems(siblings ?? null);
              setDetailItem(it);
            }}
            onPlayLocalFile={(entry, subs, videos) =>
              void handlePlayLocalFile(entry, subs, videos)
            }
          />
        ) : tab === 'studio' ? (
          <StudioPanel
            status={fframesStatus}
            t={t}
            onRefresh={refreshStudio}
            onPlayClip={(c) => void handlePlayStudioClip(c)}
          />
        ) : tab === 'servers' ? (
          <ServersPanel servers={servers} t={t} onRefresh={loadCoreData} />
        ) : (
          <SettingsPanel
            settings={settings}
            hardware={hardware}
            capabilities={capabilities}
            t={t}
            onSettingsUpdated={setSettings}
            onHardwareUpdated={setHardware}
          />
        )}
      </main>

      {/* Media Detail Modal */}
      {detailItem && (
        <MediaDetailModal
          item={detailItem}
          t={t}
          onClose={() => setDetailItem(null)}
          onPlay={handleStartPlay}
          onBrowseChildren={handleBrowseChildren}
        />
      )}

      {/* Starting Playback Loading Curtain */}
      {startingPlayback && (
        <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 backdrop-blur-sm">
          <div className="flex items-center gap-3 rounded-2xl border px-6 py-4 shadow-2xl smp-surface">
            <Loader2 className="h-5 w-5 animate-spin smp-accent-text" />
            <span className="text-sm smp-text-strong">{t.home.preparingStream}</span>
          </div>
        </div>
      )}

      {/* Fullscreen Cinema Video Player */}
      {activePlayback && capabilities && (
        <VideoPlayer
          key={`${activePlayback.item.server_id}:${activePlayback.item.external_id}`}
          item={activePlayback.item}
          initialSession={activePlayback.session}
          capabilities={capabilities}
          defaultSubtitleFontSize={settings.subtitle_font_size}
          t={t}
          prevTitle={prevAdjacent?.title}
          nextTitle={nextAdjacent?.title}
          onPlayPrev={prevAdjacent?.play}
          onPlayNext={nextAdjacent?.play}
          onClose={() => {
            setActivePlayback(null);
            void refreshResumeSilent();
          }}
        />
      )}
    </div>
  );
};
