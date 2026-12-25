/**
 * SmartMediaPlayer 根组件：统一管理 6 色主题、中/英/日三语切换、自适应导航、
 * 首页轮播、媒体库浏览、双模式文件管理、影院工坊与全屏/影院播放器状态。
 */
import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  ArrowDownWideNarrow,
  ArrowUpNarrowWide,
  ChevronLeft,
  ChevronRight,
  Clock,
  Cpu,
  Folder,
  FolderKanban,
  FolderOpen,
  Globe,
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
  SlidersHorizontal,
  Sparkles,
  X,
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
import { api, isAbortError, setUnauthorizedHandler } from './lib/api';
import { probeClientCapabilities } from './lib/capabilities';
import {
  loadSavedLocale,
  MESSAGES,
  saveLocale,
  type Locale,
} from './lib/i18n';
import { applyTheme, loadSavedTheme, type ThemeId } from './lib/theme';
import {
  activeExtFilterInQuery,
  clearSearchHistory,
  encodeBase64UrlUtf8,
  extractHighlightTerms,
  extractParentFolderName,
  extractParentRelPath,
  loadSearchHistory,
  removeSearchHistoryTerm,
  saveSearchHistoryTerm,
  toggleExtFilterInQuery,
} from './lib/search';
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
import { AdminUnlockModal } from './components/AdminUnlockModal';
import { ErrorBoundary } from './components/ErrorBoundary';

type NavTab = 'home' | 'library' | 'files' | 'studio' | 'servers' | 'settings';
type SearchScope = 'current' | 'server' | 'all';
type LibraryTypeFilter = 'all' | 'video' | 'folder';
const PAGE_SIZE_OPTIONS = [60, 120, 200] as const;
const QUICK_EXT_FILTERS = ['mp4', 'mkv', 'avi', 'rmvb', 'flv'] as const;

const FOLDER_MODE_STORAGE_KEY = 'smp_library_folder_mode_v1';
const PAGE_SIZE_STORAGE_KEY = 'smp_library_page_size_v1';

function loadSavedFolderMode(): boolean {
  try {
    return localStorage.getItem(FOLDER_MODE_STORAGE_KEY) === 'true';
  } catch {
    return false;
  }
}

function loadSavedPageSize(): number {
  try {
    const n = Number(localStorage.getItem(PAGE_SIZE_STORAGE_KEY));
    if (n === 60 || n === 120 || n === 200) return n;
  } catch {
    // ignore
  }
  return 60;
}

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
  const [browseOffset, setBrowseOffset] = useState<number>(0);
  const [loadingMore, setLoadingMore] = useState<boolean>(false);
  const [sortBy, setSortBy] = useState<MediaSortBy>(loadSavedSortBy);
  const [sortOrder, setSortOrder] = useState<SortOrder>(loadSavedSortOrder);
  const [viewMode, setViewMode] = useState<LibraryViewMode>(loadSavedViewMode);
  const [selectedServerId, setSelectedServerId] = useState<string | null>(null);
  const [selectedLibrary, setSelectedLibrary] = useState<Library | null>(null);
  const [parentTrail, setParentTrail] = useState<{ id: string; title: string; serverId: string }[]>(
    [],
  );
  const [foldersExpanded, setFoldersExpanded] = useState<boolean>(false);
  const [searchText, setSearchText] = useState('');
  const [activeSearch, setActiveSearch] = useState('');
  const [searchScope, setSearchScope] = useState<SearchScope>('current');
  const [searchHistory, setSearchHistory] = useState<string[]>(() => loadSearchHistory());
  const [searchFocused, setSearchFocused] = useState(false);
  const [filtersOpen, setFiltersOpen] = useState(false);
  const [libraryTypeFilter, setLibraryTypeFilter] = useState<LibraryTypeFilter>('all');
  const librarySearchInputRef = useRef<HTMLInputElement | null>(null);
  const [folderMode, setFolderMode] = useState<boolean>(() => loadSavedFolderMode());
  const [pageSize, setPageSize] = useState<number>(() => loadSavedPageSize());
  const [currentPage, setCurrentPage] = useState<number>(1);
  const [jumpPageInput, setJumpPageInput] = useState<string>('');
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
  const [adminAuthRequired, setAdminAuthRequired] = useState(false);
  /** 单一 AbortController 守卫：切目录/连续搜索时即时中止旧请求并丢弃过期响应（GFR-018） */
  const browseAbortRef = useRef<AbortController | null>(null);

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
      localStorage.setItem(FOLDER_MODE_STORAGE_KEY, String(folderMode));
      localStorage.setItem(PAGE_SIZE_STORAGE_KEY, String(pageSize));
    } catch {
      // ignore
    }
  }, [sortBy, sortOrder, viewMode, folderMode, pageSize]);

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
    setUnauthorizedHandler(() => setAdminAuthRequired(true));
    return () => {
      setUnauthorizedHandler(null);
      browseAbortRef.current?.abort();
    };
  }, []);

  useEffect(() => {
    void probeClientCapabilities().then(setCapabilities);
    void loadCoreData();
  }, [loadCoreData]);

  const serverNameMap = useMemo(
    () => new Map(servers.map((s) => [s.id, s.name])),
    [servers],
  );

  const visibleLibraries = useMemo(
    () =>
      selectedServerId
        ? libraries.filter((l) => l.server_id === selectedServerId)
        : libraries,
    [libraries, selectedServerId],
  );

  // Browse library / search / series children (supports folder original view, scoped search & jump-to-page)
  const fetchBrowse = useCallback(
    async (opts: {
      serverId?: string | null;
      library?: Library | null;
      parent?: { id: string; serverId: string } | null;
      search?: string;
      scope?: SearchScope;
      sortBy?: MediaSortBy;
      sortOrder?: SortOrder;
      folderMode?: boolean;
      pageSize?: number;
      startIndex?: number;
      append?: boolean;
    }) => {
      // 中止尚未完成的前序浏览/搜索请求，防止慢响应覆盖最新目录状态（GFR-018）
      browseAbortRef.current?.abort();
      const ctrl = new AbortController();
      browseAbortRef.current = ctrl;

      const isAppend = Boolean(opts.append);
      const effectivePageSize = opts.pageSize ?? pageSize;
      const effectiveFolderMode = opts.folderMode ?? folderMode;
      if (isAppend) {
        setLoadingMore(true);
      } else {
        setLoadingMore(false);
        setLoading(true);
      }
      try {
        const kw = opts.search?.trim() || undefined;
        const effectiveScope: SearchScope = opts.scope ?? 'current';
        const startIdx = opts.startIndex ?? 0;

        let reqServerId: string | undefined;
        let reqLibraryId: string | undefined;
        let reqParentId: string | undefined;

        if (kw) {
          if (effectiveScope === 'all') {
            reqServerId = undefined;
            reqLibraryId = undefined;
            reqParentId = undefined;
          } else if (effectiveScope === 'server') {
            reqServerId =
              opts.parent?.serverId ??
              opts.library?.server_id ??
              opts.serverId ??
              undefined;
            reqLibraryId = undefined;
            reqParentId = undefined;
          } else {
            reqServerId =
              opts.parent?.serverId ??
              opts.library?.server_id ??
              opts.serverId ??
              undefined;
            reqLibraryId = opts.parent ? undefined : opts.library?.external_id;
            reqParentId = opts.parent?.id;
          }
        } else {
          reqServerId =
            opts.parent?.serverId ??
            opts.library?.server_id ??
            opts.serverId ??
            undefined;
          reqLibraryId = opts.parent ? undefined : opts.library?.external_id;
          reqParentId = opts.parent?.id;
        }

        const page = await api.listMedia({
          server_id: reqServerId,
          library_id: reqLibraryId,
          parent_id: reqParentId,
          search: kw,
          folder_mode: kw ? false : effectiveFolderMode,
          sort_by: opts.sortBy ?? sortBy,
          sort_order: opts.sortOrder ?? sortOrder,
          start_index: startIdx,
          limit: effectivePageSize,
          signal: ctrl.signal,
        });

        if (ctrl.signal.aborted) return;

        if (isAppend) {
          setBrowseItems((prev) => {
            const seen = new Set(prev.map((x) => `${x.server_id}:${x.external_id}`));
            const merged = [...prev];
            for (const it of page.items) {
              const k = `${it.server_id}:${it.external_id}`;
              if (!seen.has(k)) {
                seen.add(k);
                merged.push(it);
              }
            }
            return merged;
          });
        } else {
          setBrowseItems(page.items);
          setCurrentPage(Math.floor(startIdx / effectivePageSize) + 1);
        }
        setBrowseOffset(startIdx + effectivePageSize);
        setBrowseTotalCount((prev) =>
          isAppend
            ? Math.max(prev, page.total_count || 0)
            : page.total_count || page.items.length,
        );
      } catch (err) {
        if (ctrl.signal.aborted || isAbortError(err)) return;
        setToastError(err instanceof Error ? err.message : t.home.loadMediaError);
      } finally {
        if (!ctrl.signal.aborted) {
          if (isAppend) {
            setLoadingMore(false);
          } else {
            setLoading(false);
          }
        }
      }
    },
    [folderMode, pageSize, sortBy, sortOrder, t.home.loadMediaError],
  );

  const currentParentObj =
    parentTrail.length > 0
      ? {
          id: parentTrail[parentTrail.length - 1].id,
          serverId: parentTrail[parentTrail.length - 1].serverId,
        }
      : null;

  const effectiveServerId =
    currentParentObj?.serverId ?? selectedLibrary?.server_id ?? selectedServerId;
  const effectiveServerName = effectiveServerId
    ? serverNameMap.get(effectiveServerId) ?? ''
    : '';
  const hasFolderContext = Boolean(currentParentObj || selectedLibrary);
  const resolvedSearchScope: SearchScope =
    searchScope === 'current' && !hasFolderContext
      ? effectiveServerId
        ? 'server'
        : 'all'
      : searchScope === 'server' && !effectiveServerId
        ? 'all'
        : searchScope;

  const currentFolderName = currentParentObj
    ? parentTrail[parentTrail.length - 1].title
    : selectedLibrary?.name ?? (effectiveServerName || t.library.allServers);

  const activeScopeLabel =
    resolvedSearchScope === 'all'
      ? t.library.allServers
      : resolvedSearchScope === 'server'
        ? effectiveServerName || t.library.allServers
        : currentFolderName;

  const openLibrary = (lib: Library) => {
    setSelectedServerId(lib.server_id);
    setSelectedLibrary(lib);
    setParentTrail([]);
    setSearchText('');
    setActiveSearch('');
    setSearchScope('current');
    setTab('library');
    void fetchBrowse({ serverId: lib.server_id, library: lib });
  };

  const handleSelectServer = (srvId: string | null) => {
    setSelectedServerId(srvId);
    setSelectedLibrary(null);
    setParentTrail([]);
    setFoldersExpanded(false);
    setTab('library');
    if (activeSearch.trim()) {
      const nextScope: SearchScope = srvId ? 'server' : 'all';
      setSearchScope(nextScope);
      void fetchBrowse({
        serverId: srvId,
        search: activeSearch,
        scope: nextScope,
      });
    } else if (srvId) {
      const firstLib = libraries.find((l) => l.server_id === srvId) ?? null;
      setSelectedLibrary(firstLib);
      setSearchScope('current');
      void fetchBrowse({ serverId: srvId, library: firstLib });
    } else {
      setSearchScope('all');
      void fetchBrowse({});
    }
  };

  const handleSortChange = (nextSortBy: MediaSortBy, nextSortOrder: SortOrder) => {
    setSortBy(nextSortBy);
    setSortOrder(nextSortOrder);
    void fetchBrowse({
      serverId: selectedServerId,
      library: currentParentObj ? null : selectedLibrary,
      parent: currentParentObj,
      search: activeSearch || undefined,
      scope: resolvedSearchScope,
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
    const targetServerId = effectiveServerId;
    if (targetServerId) {
      await api
        .refreshLibrary(targetServerId, selectedLibrary?.external_id)
        .catch(() => {});
    }
    void fetchBrowse({
      serverId: selectedServerId,
      library: currentParentObj ? null : selectedLibrary,
      parent: currentParentObj,
      search: activeSearch || undefined,
      scope: resolvedSearchScope,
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

  const runSearch = (rawTerm: string, scopeOverride?: SearchScope) => {
    const trimmed = rawTerm.trim();
    if (!trimmed) {
      handleClearSearch();
      return;
    }
    const nextScope = scopeOverride ?? resolvedSearchScope;
    setSearchText(trimmed);
    setActiveSearch(trimmed);
    setSearchScope(nextScope);
    setSearchHistory(saveSearchHistoryTerm(trimmed));
    setSearchFocused(false);
    setTab('library');
    void fetchBrowse({
      serverId: selectedServerId,
      library: currentParentObj ? null : selectedLibrary,
      parent: currentParentObj,
      search: trimmed,
      scope: nextScope,
    });
  };

  /** 切换媒体库搜索框中的 `ext:<格式>` 快捷筛选标签并立即重新检索。 */
  const handleToggleExtChip = (ext: string | null) => {
    const nextQuery = toggleExtFilterInQuery(searchText || activeSearch, ext);
    if (!nextQuery.trim()) {
      handleClearSearch();
      return;
    }
    runSearch(nextQuery);
  };

  /**
   * 从搜索结果一键定位文件所在目录：
   * - Samba / WebDAV：按父目录相对路径计算 Base64URL 外部 ID，直接打开精确文件夹；
   * - 剧集单集（含 series_id）：直接进入所属剧集目录；
   * - Emby / Jellyfin / Plex：优先匹配同名顶层媒体库，否则以父文件夹名在当前服务器内快速定位。
   */
  const handleOpenContainingFolder = (item: MediaItem) => {
    const parentName = extractParentFolderName(item.file_path);
    setDetailItem(null);
    setSearchText('');
    setActiveSearch('');
    setLibraryTypeFilter('all');
    setSearchScope('current');
    setSelectedServerId(item.server_id);
    setTab('library');

    if (item.server_type === 'samba' || item.server_type === 'webdav') {
      const parentRel = extractParentRelPath(item.file_path);
      const parentId = encodeBase64UrlUtf8(parentRel);
      const label = parentName || '/';
      setSelectedLibrary(null);
      setFolderMode(true);
      const nextTrail =
        parentId === 'root' ? [] : [{ id: parentId, title: label, serverId: item.server_id }];
      setParentTrail(nextTrail);
      void fetchBrowse({
        serverId: item.server_id,
        library: null,
        parent: parentId === 'root' ? null : { id: parentId, serverId: item.server_id },
        folderMode: true,
        startIndex: 0,
      });
      return;
    }

    if (item.series_id) {
      const label = item.series_name || parentName || item.title;
      setParentTrail([{ id: item.series_id, title: label, serverId: item.server_id }]);
      void fetchBrowse({
        serverId: item.server_id,
        parent: { id: item.series_id, serverId: item.server_id },
        startIndex: 0,
      });
      return;
    }

    if (parentName) {
      const matchedLib = libraries.find(
        (l) =>
          l.server_id === item.server_id &&
          l.name.trim().toLowerCase() === parentName.trim().toLowerCase(),
      );
      if (matchedLib) {
        setSelectedLibrary(matchedLib);
        setParentTrail([]);
        setFolderMode(true);
        void fetchBrowse({
          serverId: item.server_id,
          library: matchedLib,
          parent: null,
          folderMode: true,
          startIndex: 0,
        });
        return;
      }
      // Emby / Jellyfin / Plex：用父文件夹名在当前服务器内快速定位同目录文件
      setFolderMode(true);
      setParentTrail([]);
      setSearchText(parentName);
      setActiveSearch(parentName);
      setSearchScope('server');
      void fetchBrowse({
        serverId: item.server_id,
        library: null,
        parent: null,
        search: parentName,
        scope: 'server',
        folderMode: true,
        startIndex: 0,
      });
    }
  };

  const highlightTerms = useMemo(() => extractHighlightTerms(activeSearch), [activeSearch]);
  const activeExtFilter = useMemo(
    () => activeExtFilterInQuery(activeSearch || searchText),
    [activeSearch, searchText],
  );
  const activeFilterCount =
    (libraryTypeFilter !== 'all' ? 1 : 0) + (activeExtFilter ? 1 : 0);
  const showFilterBar = filtersOpen || Boolean(activeSearch) || activeFilterCount > 0;

  /** 移动端顶栏快捷搜索入口：切换至媒体库页、展开筛选条并自动聚焦搜索框。 */
  const handleOpenMobileSearch = () => {
    setTab('library');
    setFiltersOpen(true);
    window.setTimeout(() => {
      librarySearchInputRef.current?.focus();
    }, 60);
  };

  const displayedBrowseItems = useMemo(() => {
    if (libraryTypeFilter === 'all') return browseItems;
    if (libraryTypeFilter === 'folder') {
      return browseItems.filter(
        (it) =>
          it.item_type === 'folder' || it.item_type === 'series' || it.item_type === 'season',
      );
    }
    return browseItems.filter(isPlayableMediaItem);
  }, [browseItems, libraryTypeFilter]);

  const handleClearSearch = () => {
    setSearchText('');
    setActiveSearch('');
    void fetchBrowse({
      serverId: selectedServerId,
      library: currentParentObj ? null : selectedLibrary,
      parent: currentParentObj,
    });
  };

  const handleHeaderSearchSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    if (!searchText.trim()) return;
    // 在媒体库页内提交时尊重当前范围；从首页或其他页发起搜索时默认搜全部媒体源
    const targetScope: SearchScope = tab === 'library' ? resolvedSearchScope : 'all';
    runSearch(searchText, targetScope);
  };

  const handleLibrarySearchSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    runSearch(searchText);
  };

  const handleChangeSearchScope = (nextScope: SearchScope) => {
    setSearchScope(nextScope);
    if (activeSearch.trim()) {
      void fetchBrowse({
        serverId: selectedServerId,
        library: currentParentObj ? null : selectedLibrary,
        parent: currentParentObj,
        search: activeSearch,
        scope: nextScope,
      });
    }
  };

  const handleToggleFolderMode = (nextFolderMode: boolean) => {
    setFolderMode(nextFolderMode);
    setParentTrail([]);
    setCurrentPage(1);
    void fetchBrowse({
      serverId: selectedServerId,
      library: selectedLibrary,
      parent: null,
      search: activeSearch || undefined,
      scope: resolvedSearchScope,
      folderMode: nextFolderMode,
      startIndex: 0,
    });
  };

  const handlePageSizeChange = (nextSize: number) => {
    setPageSize(nextSize);
    setCurrentPage(1);
    void fetchBrowse({
      serverId: selectedServerId,
      library: currentParentObj ? null : selectedLibrary,
      parent: currentParentObj,
      search: activeSearch || undefined,
      scope: resolvedSearchScope,
      pageSize: nextSize,
      startIndex: 0,
    });
  };

  const handleGoToPage = (targetPage: number) => {
    if (loading || loadingMore) return;
    const safePage = Math.max(1, Math.floor(targetPage));
    const startIdx = (safePage - 1) * pageSize;
    void fetchBrowse({
      serverId: selectedServerId,
      library: currentParentObj ? null : selectedLibrary,
      parent: currentParentObj,
      search: activeSearch || undefined,
      scope: resolvedSearchScope,
      startIndex: startIdx,
      append: false,
    });
    window.scrollTo({ top: 0, behavior: 'smooth' });
  };

  const handleLoadMore = () => {
    if (loadingMore || loading) return;
    void fetchBrowse({
      serverId: selectedServerId,
      library: currentParentObj ? null : selectedLibrary,
      parent: currentParentObj,
      search: activeSearch || undefined,
      scope: resolvedSearchScope,
      startIndex: browseOffset,
      append: true,
    });
  };

  const handleBrowseChildren = (item: MediaItem) => {
    setDetailItem(null);
    setSelectedServerId(item.server_id);
    setSearchText('');
    setActiveSearch('');
    setSearchScope('current');
    const next = [...parentTrail, { id: item.external_id, title: item.title, serverId: item.server_id }];
    setParentTrail(next);
    setTab('library');
    void fetchBrowse({
      serverId: item.server_id,
      parent: { id: item.external_id, serverId: item.server_id },
    });
  };

  const handleJumpTrail = (index: number) => {
    setSearchText('');
    setActiveSearch('');
    setSearchScope('current');
    if (index < 0) {
      setParentTrail([]);
      void fetchBrowse({ serverId: selectedServerId, library: selectedLibrary });
      return;
    }
    const next = parentTrail.slice(0, index + 1);
    setParentTrail(next);
    const top = next[next.length - 1];
    void fetchBrowse({
      serverId: top.serverId,
      parent: { id: top.id, serverId: top.serverId },
    });
  };

  const handleStepBack = () => {
    if (parentTrail.length > 1) {
      handleJumpTrail(parentTrail.length - 2);
    } else {
      handleJumpTrail(-1);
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

            <nav className="hidden items-center gap-1 xl:flex" aria-label="Main navigation">
              {navItems.map(({ id, label, icon: Icon }) => (
                <button
                  key={id}
                  type="button"
                  aria-current={tab === id ? 'page' : undefined}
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
                  <Icon className="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
                  <span>{label}</span>
                </button>
              ))}
            </nav>
          </div>

          {/* Right Controls: Non-duplicate Quick Search + Mobile Search + 6-Theme Swatches + Language + HW Badge */}
          <div className="flex items-center gap-2 sm:gap-2.5 shrink-0">
            {servers.length > 0 && tab !== 'library' && (
              <>
                <form onSubmit={handleHeaderSearchSubmit} className="relative hidden md:block">
                  <Search
                    aria-hidden="true"
                    className="pointer-events-none absolute left-3 top-1/2 h-3.5 w-3.5 -translate-y-1/2 smp-subtle"
                  />
                  <input
                    value={searchText}
                    onChange={(e) => setSearchText(e.target.value)}
                    placeholder={t.nav.searchPlaceholder}
                    aria-label={t.nav.searchPlaceholder}
                    className="w-36 rounded-full border py-1.5 pl-8 pr-7 text-xs focus:w-52 transition-all smp-input"
                  />
                  {searchText && (
                    <button
                      type="button"
                      onClick={() => {
                        if (activeSearch) {
                          handleClearSearch();
                        } else {
                          setSearchText('');
                        }
                      }}
                      className="absolute right-2.5 top-1/2 -translate-y-1/2 smp-subtle hover:opacity-100"
                      aria-label={t.library.clearSearch}
                    >
                      <X className="h-3.5 w-3.5" aria-hidden="true" />
                    </button>
                  )}
                </form>
                <button
                  type="button"
                  onClick={handleOpenMobileSearch}
                  aria-label={t.library.searchBtn}
                  title={t.library.searchBtn}
                  className="flex h-8 w-8 items-center justify-center rounded-full border md:hidden smp-surface smp-muted hover:opacity-100"
                >
                  <Search className="h-4 w-4" aria-hidden="true" />
                </button>
              </>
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
        <nav
          aria-label="Mobile navigation"
          className="no-scrollbar flex items-center gap-1.5 overflow-x-auto border-t px-3 py-1.5 sm:px-6 xl:hidden"
          style={{ borderColor: 'var(--smp-border)' }}
        >
          {navItems.map(({ id, label, icon: Icon }) => (
            <button
              key={id}
              type="button"
              aria-current={tab === id ? 'page' : undefined}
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
              <Icon className="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
              <span>{label}</span>
            </button>
          ))}
        </nav>
      </header>

      {/* Toast Error */}
      {toastError && (
        <div role="alert" className="mx-auto mt-4 max-w-[1600px] px-3 sm:px-6 lg:px-8">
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
        <ErrorBoundary locale={locale} onReset={() => void loadCoreData()}>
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
          <div className="space-y-4">
            {/* 顶部：面包屑标题 + 排序/视图工具栏 */}
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div className="flex flex-wrap items-center gap-2 min-w-0">
                {parentTrail.length > 0 && (
                  <button
                    onClick={handleStepBack}
                    className="flex shrink-0 items-center gap-1 whitespace-nowrap rounded-lg border px-2.5 py-1.5 text-xs smp-btn-ghost"
                  >
                    <ChevronLeft className="h-3.5 w-3.5" />
                    {t.home.back}
                  </button>
                )}
                <div className="flex flex-wrap items-center gap-1 min-w-0">
                  {activeSearch ? (
                    <h2 className="truncate text-lg font-semibold smp-text-strong">
                      {t.home.searchPrefix}: 「{activeSearch}」
                      <span className="ml-2 text-xs font-normal smp-muted">
                        · {activeScopeLabel}
                      </span>
                    </h2>
                  ) : (
                    <>
                      {effectiveServerName && (
                        <button
                          type="button"
                          onClick={() => handleSelectServer(effectiveServerId)}
                          className="truncate text-sm font-medium smp-accent-text hover:underline"
                        >
                          {effectiveServerName}
                        </button>
                      )}
                      {selectedLibrary && (
                        <>
                          {effectiveServerName && (
                            <ChevronRight className="h-3.5 w-3.5 shrink-0 smp-subtle" />
                          )}
                          <button
                            type="button"
                            onClick={() => handleJumpTrail(-1)}
                            className={`truncate text-base sm:text-lg font-semibold ${
                              parentTrail.length === 0
                                ? 'smp-text-strong'
                                : 'smp-muted hover:underline'
                            }`}
                          >
                            {selectedLibrary.name}
                          </button>
                        </>
                      )}
                      {parentTrail.map((crumb, idx) => (
                        <React.Fragment key={`${crumb.id}-${idx}`}>
                          <ChevronRight className="h-3.5 w-3.5 shrink-0 smp-subtle" />
                          <button
                            type="button"
                            onClick={() => handleJumpTrail(idx)}
                            className={`max-w-52 truncate text-base sm:text-lg font-semibold ${
                              idx === parentTrail.length - 1
                                ? 'smp-text-strong'
                                : 'smp-muted hover:underline'
                            }`}
                          >
                            {crumb.title}
                          </button>
                        </React.Fragment>
                      ))}
                      {!effectiveServerName && !selectedLibrary && parentTrail.length === 0 && (
                        <h2 className="truncate text-lg font-semibold smp-text-strong">
                          {t.home.allMedia}
                        </h2>
                      )}
                    </>
                  )}
                </div>
                {!loading && browseItems.length > 0 && (
                  <span className="smp-surface-2 smp-subtle shrink-0 whitespace-nowrap rounded-full border px-2.5 py-0.5 text-[11px] font-medium">
                    {browseTotalCount > browseItems.length
                      ? t.library.showingCount(browseItems.length, browseTotalCount)
                      : t.library.totalCount(browseTotalCount)}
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

                {/* 文件夹原貌 / 全部平铺 切换（支持按真实目录完整查看 Emby/Jellyfin/Plex 所有子目录与未刮削视频） */}
                <div className="smp-surface-2 flex shrink-0 items-center gap-0.5 rounded-lg border p-0.5 text-xs">
                  <button
                    type="button"
                    onClick={() => handleToggleFolderMode(true)}
                    className={`inline-flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-md px-2.5 py-1 text-xs font-medium transition ${
                      folderMode ? 'smp-btn-primary' : 'smp-muted hover:opacity-100'
                    }`}
                  >
                    <FolderOpen className="h-3.5 w-3.5 shrink-0" />
                    <span>{locale === 'zh' ? '文件夹原貌' : locale === 'ja' ? 'フォルダ原形' : 'Folders'}</span>
                  </button>
                  <button
                    type="button"
                    onClick={() => handleToggleFolderMode(false)}
                    className={`inline-flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-md px-2.5 py-1 text-xs font-medium transition ${
                      !folderMode ? 'smp-btn-primary' : 'smp-muted hover:opacity-100'
                    }`}
                  >
                    <LayoutGrid className="h-3.5 w-3.5 shrink-0" />
                    <span>{locale === 'zh' ? '全部平铺' : locale === 'ja' ? '一覧表示' : 'All Flat'}</span>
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

            {/* 媒体库内联搜索栏 + 范围联动切换（当前目录 / 当前服务器 / 全部媒体源） */}
            <div className="smp-surface rounded-2xl border p-3 space-y-2.5">
              <form
                onSubmit={handleLibrarySearchSubmit}
                className="flex flex-wrap items-center gap-2"
              >
                <div className="relative min-w-[200px] flex-1">
                  <Search
                    aria-hidden="true"
                    className="pointer-events-none absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 smp-subtle"
                  />
                  <input
                    ref={librarySearchInputRef}
                    value={searchText}
                    onChange={(e) => setSearchText(e.target.value)}
                    onFocus={() => setSearchFocused(true)}
                    onBlur={() => window.setTimeout(() => setSearchFocused(false), 150)}
                    placeholder={t.library.searchPlaceholderScope(activeScopeLabel)}
                    aria-label={t.library.searchPlaceholderScope(activeScopeLabel)}
                    className="smp-input w-full rounded-xl border py-2 pl-9 pr-8 text-xs sm:text-sm"
                  />
                  {(searchText || activeSearch) && (
                    <button
                      type="button"
                      onClick={handleClearSearch}
                      className="absolute right-2.5 top-1/2 -translate-y-1/2 rounded-full p-0.5 smp-subtle hover:opacity-100"
                      title={t.library.clearSearch}
                    >
                      <X className="h-4 w-4" />
                    </button>
                  )}

                  {/* 最近搜索历史下拉（纯本地 localStorage，零服务端开销） */}
                  {searchFocused && searchHistory.length > 0 && (
                    <div
                      className="smp-surface absolute left-0 right-0 top-full z-30 mt-1.5 rounded-xl border p-2.5 shadow-xl"
                      style={{ borderColor: 'var(--smp-border)' }}
                      onMouseDown={(e) => e.preventDefault()}
                    >
                      <div className="mb-1.5 flex items-center justify-between text-[11px] smp-muted">
                        <span className="inline-flex items-center gap-1 font-medium">
                          <Clock className="h-3 w-3" />
                          {locale === 'zh'
                            ? '最近搜索'
                            : locale === 'ja'
                              ? '最近の検索'
                              : 'Recent searches'}
                        </span>
                        <button
                          type="button"
                          onClick={() => setSearchHistory(clearSearchHistory())}
                          className="hover:underline smp-accent-text"
                        >
                          {locale === 'zh' ? '清空' : locale === 'ja' ? 'クリア' : 'Clear'}
                        </button>
                      </div>
                      <div className="flex flex-wrap gap-1.5">
                        {searchHistory.map((term) => (
                          <span
                            key={term}
                            className="smp-surface-2 inline-flex max-w-full items-center gap-1 rounded-full border px-2.5 py-1 text-xs"
                          >
                            <button
                              type="button"
                              onClick={() => runSearch(term)}
                              className="max-w-48 truncate hover:underline smp-text-strong"
                            >
                              {term}
                            </button>
                            <button
                              type="button"
                              onClick={() => setSearchHistory(removeSearchHistoryTerm(term))}
                              className="smp-subtle hover:opacity-100"
                              aria-label="Remove history item"
                            >
                              <X className="h-3 w-3" />
                            </button>
                          </span>
                        ))}
                      </div>
                    </div>
                  )}
                </div>

                {/* 搜索范围 3 档快捷切换 */}
                <div className="smp-surface-2 flex shrink-0 items-center gap-0.5 rounded-xl border p-0.5 text-xs">
                  {hasFolderContext && (
                    <button
                      type="button"
                      onClick={() => handleChangeSearchScope('current')}
                      className={`inline-flex shrink-0 items-center gap-1 whitespace-nowrap rounded-lg px-2.5 py-1.5 font-medium transition ${
                        resolvedSearchScope === 'current'
                          ? 'smp-btn-primary'
                          : 'smp-muted hover:opacity-100'
                      }`}
                    >
                      <Folder className="h-3.5 w-3.5 shrink-0" />
                      <span>{t.library.searchScopeCurrent}</span>
                    </button>
                  )}
                  {effectiveServerId && (
                    <button
                      type="button"
                      onClick={() => handleChangeSearchScope('server')}
                      className={`inline-flex shrink-0 items-center gap-1 whitespace-nowrap rounded-lg px-2.5 py-1.5 font-medium transition ${
                        resolvedSearchScope === 'server'
                          ? 'smp-btn-primary'
                          : 'smp-muted hover:opacity-100'
                      }`}
                    >
                      <Server className="h-3.5 w-3.5 shrink-0" />
                      <span>{t.library.searchScopeServer}</span>
                    </button>
                  )}
                  <button
                    type="button"
                    onClick={() => handleChangeSearchScope('all')}
                    className={`inline-flex shrink-0 items-center gap-1 whitespace-nowrap rounded-lg px-2.5 py-1.5 font-medium transition ${
                      resolvedSearchScope === 'all'
                        ? 'smp-btn-primary'
                        : 'smp-muted hover:opacity-100'
                    }`}
                  >
                    <Globe className="h-3.5 w-3.5 shrink-0" />
                    <span>{t.library.searchScopeAll}</span>
                  </button>
                </div>

                <button
                  type="submit"
                  className="smp-btn-primary shrink-0 whitespace-nowrap rounded-xl px-4 py-2 text-xs font-semibold transition"
                >
                  {t.library.searchBtn}
                </button>

                <button
                  type="button"
                  onClick={() => setFiltersOpen((v) => !v)}
                  aria-expanded={showFilterBar}
                  className={`inline-flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-xl border px-3 py-2 text-xs font-medium transition ${
                    showFilterBar || activeFilterCount > 0
                      ? 'smp-accent-soft smp-accent-ring'
                      : 'smp-btn-ghost'
                  }`}
                >
                  <SlidersHorizontal className="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
                  <span>
                    {locale === 'zh' ? '筛选' : locale === 'ja' ? '絞り込み' : 'Filters'}
                  </span>
                  {activeFilterCount > 0 && (
                    <span className="smp-btn-primary smp-tabular inline-flex h-4 min-w-4 items-center justify-center rounded-full px-1 text-[10px] font-bold">
                      {activeFilterCount}
                    </span>
                  )}
                </button>
              </form>

              {/* 零硬件开销快捷筛选条（搜索中或展开筛选时显示，日常浏览保持清爽不臃肿） */}
              {showFilterBar && (
              <div className="flex flex-wrap items-center justify-between gap-2 text-[11px]">
                <div className="flex flex-wrap items-center gap-1.5">
                  <div className="smp-surface-2 inline-flex items-center gap-0.5 rounded-lg border p-0.5">
                    {(
                      [
                        {
                          id: 'all',
                          label:
                            locale === 'zh' ? '全部' : locale === 'ja' ? 'すべて' : 'All',
                        },
                        {
                          id: 'video',
                          label:
                            locale === 'zh'
                              ? '仅视频'
                              : locale === 'ja'
                                ? '動画のみ'
                                : 'Videos',
                        },
                        {
                          id: 'folder',
                          label:
                            locale === 'zh'
                              ? '仅文件夹'
                              : locale === 'ja'
                                ? 'フォルダのみ'
                                : 'Folders',
                        },
                      ] as { id: LibraryTypeFilter; label: string }[]
                    ).map((opt) => (
                      <button
                        key={opt.id}
                        type="button"
                        aria-pressed={libraryTypeFilter === opt.id}
                        onClick={() => setLibraryTypeFilter(opt.id)}
                        className={`rounded-md px-2 py-0.5 font-medium transition ${
                          libraryTypeFilter === opt.id
                            ? 'smp-btn-primary'
                            : 'smp-muted hover:opacity-100'
                        }`}
                      >
                        {opt.label}
                      </button>
                    ))}
                  </div>

                  <span className="smp-subtle hidden sm:inline">|</span>

                  <div className="flex flex-wrap items-center gap-1">
                    {QUICK_EXT_FILTERS.map((ext) => {
                      const active = activeExtFilter === ext;
                      return (
                        <button
                          key={ext}
                          type="button"
                          aria-pressed={active}
                          onClick={() => handleToggleExtChip(ext)}
                          className={`rounded-md px-2 py-0.5 font-mono uppercase transition ${
                            active
                              ? 'smp-btn-primary'
                              : 'border smp-btn-ghost smp-muted hover:opacity-100'
                          }`}
                          title={`ext:${ext}`}
                        >
                          {ext}
                        </button>
                      );
                    })}
                    {activeExtFilter && (
                      <button
                        type="button"
                        onClick={() => handleToggleExtChip(null)}
                        className="rounded-md px-1.5 py-0.5 smp-accent-text hover:underline"
                      >
                        {locale === 'zh' ? '清除格式' : 'Clear ext'}
                      </button>
                    )}
                  </div>
                </div>

                <span className="smp-subtle hidden md:inline">
                  {locale === 'zh'
                    ? '语法：空格多词 · -排除词 · ext:mkv · 简繁互通'
                    : locale === 'ja'
                      ? '構文: 複数語 · -除外 · ext:mkv · 簡繁対応'
                      : 'Tips: multi-word · -exclude · ext:mkv · Simp/Trad CJK'}
                </span>
              </div>
              )}

              {/* 第 1 层：按媒体服务器分组选择 */}
              {servers.length > 0 && (
                <div className="flex flex-wrap items-center gap-1.5">
                  <button
                    type="button"
                    onClick={() => handleSelectServer(null)}
                    className={`inline-flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-full px-3 py-1 text-xs font-medium transition ${
                      selectedServerId === null
                        ? 'smp-btn-primary'
                        : 'border smp-btn-ghost'
                    }`}
                  >
                    <Globe className="h-3 w-3 shrink-0" />
                    <span>{t.library.allServers}</span>
                  </button>
                  {servers.map((srv) => {
                    const count = libraries.filter((l) => l.server_id === srv.id).length;
                    const active = selectedServerId === srv.id;
                    return (
                      <button
                        key={srv.id}
                        type="button"
                        onClick={() => handleSelectServer(srv.id)}
                        className={`inline-flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-full px-3 py-1 text-xs font-medium transition ${
                          active ? 'smp-btn-primary' : 'border smp-btn-ghost'
                        }`}
                      >
                        <Server className="h-3 w-3 shrink-0" />
                        <span>{srv.name}</span>
                        <span className="text-[10px] opacity-75">
                          {srv.server_type.toUpperCase()} · {count}
                        </span>
                      </button>
                    );
                  })}
                </div>
              )}

              {/* 第 2 层：当前所选服务器的媒体库 / 顶层目录（超过 10 个默认折叠避免撑满屏幕） */}
              {visibleLibraries.length > 0 && (
                <div
                  className="flex flex-wrap items-center gap-1.5 border-t pt-2.5"
                  style={{ borderColor: 'var(--smp-border)' }}
                >
                  {(foldersExpanded ? visibleLibraries : visibleLibraries.slice(0, 10)).map(
                    (lib) => {
                      const isLibActive =
                        selectedLibrary?.external_id === lib.external_id &&
                        selectedLibrary?.server_id === lib.server_id;
                      const showSrvPrefix = selectedServerId === null && servers.length > 1;
                      return (
                        <button
                          key={`${lib.server_id}-${lib.external_id}`}
                          type="button"
                          onClick={() => openLibrary(lib)}
                          title={lib.name}
                          className={`inline-flex max-w-64 items-center gap-1.5 truncate rounded-lg px-2.5 py-1 text-xs font-medium transition ${
                            isLibActive ? 'smp-accent-soft ring-1 ring-[var(--smp-accent)]' : 'border smp-btn-ghost'
                          }`}
                        >
                          <FolderOpen className="h-3.5 w-3.5 shrink-0 opacity-80" />
                          <span className="truncate">
                            {showSrvPrefix
                              ? `${serverNameMap.get(lib.server_id) ?? lib.server_type} · ${lib.name}`
                              : lib.name}
                          </span>
                        </button>
                      );
                    },
                  )}
                  {visibleLibraries.length > 10 && (
                    <button
                      type="button"
                      onClick={() => setFoldersExpanded((v) => !v)}
                      className="shrink-0 whitespace-nowrap rounded-lg px-2.5 py-1 text-xs font-medium smp-accent-text hover:underline"
                    >
                      {foldersExpanded
                        ? t.library.collapseFolders
                        : t.library.expandFolders(visibleLibraries.length)}
                    </button>
                  )}
                </div>
              )}
            </div>

            {loading ? (
              viewMode === 'detail' ? (
                <div className="space-y-2.5" aria-busy="true" aria-label="Loading media list">
                  {Array.from({ length: 6 }).map((_, idx) => (
                    <div
                      key={idx}
                      className="smp-surface flex items-center gap-4 rounded-xl border p-3"
                    >
                      <div className="smp-skeleton h-16 w-12 shrink-0 rounded-lg" />
                      <div className="flex-1 space-y-2">
                        <div className="smp-skeleton h-4 w-2/5 rounded" />
                        <div className="smp-skeleton h-3 w-3/5 rounded" />
                      </div>
                    </div>
                  ))}
                </div>
              ) : (
                <div
                  aria-busy="true"
                  aria-label="Loading media posters"
                  className={
                    viewMode === 'compact'
                      ? 'grid grid-cols-3 gap-2.5 sm:grid-cols-4 md:grid-cols-6 lg:grid-cols-7 xl:grid-cols-8 2xl:grid-cols-9'
                      : 'grid grid-cols-2 gap-3.5 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6 2xl:grid-cols-7'
                  }
                >
                  {Array.from({ length: viewMode === 'compact' ? 18 : 14 }).map((_, idx) => (
                    <div key={idx} className="space-y-2">
                      <div className="smp-skeleton aspect-[2/3] w-full rounded-xl border" style={{ borderColor: 'var(--smp-border)' }} />
                      <div className="smp-skeleton h-3.5 w-4/5 rounded" />
                      <div className="smp-skeleton h-3 w-2/5 rounded" />
                    </div>
                  ))}
                </div>
              )
            ) : displayedBrowseItems.length === 0 ? (
              <div className="rounded-2xl border p-10 text-center space-y-3 smp-surface smp-muted">
                <p className="text-sm">
                  {libraryTypeFilter !== 'all' && browseItems.length > 0
                    ? locale === 'zh'
                      ? '当前页没有符合类型筛选的条目，可切换为「全部」查看。'
                      : 'No items on this page match the type filter.'
                    : activeSearch
                      ? t.library.searchEmptyHint(activeSearch, activeScopeLabel)
                      : t.home.emptyLibrary}
                </p>
                {libraryTypeFilter !== 'all' && browseItems.length > 0 && (
                  <button
                    type="button"
                    onClick={() => setLibraryTypeFilter('all')}
                    className="smp-btn-primary inline-flex items-center gap-1.5 rounded-xl px-4 py-2 text-xs font-semibold transition"
                  >
                    <span>{locale === 'zh' ? '显示全部类型' : 'Show all types'}</span>
                  </button>
                )}
                {activeSearch && resolvedSearchScope !== 'all' && browseItems.length === 0 && (
                  <button
                    type="button"
                    onClick={() => handleChangeSearchScope('all')}
                    className="smp-btn-primary inline-flex items-center gap-1.5 rounded-xl px-4 py-2 text-xs font-semibold transition"
                  >
                    <Globe className="h-3.5 w-3.5" />
                    <span>{t.library.trySearchAll}</span>
                  </button>
                )}
              </div>
            ) : viewMode === 'detail' ? (
              <div className="space-y-2.5">
                {displayedBrowseItems.map((it) => (
                  <MediaListRow
                    key={`${it.server_id}-${it.external_id}`}
                    item={it}
                    serverName={serverNameMap.get(it.server_id)}
                    highlightTerms={highlightTerms}
                    t={t}
                    onSelect={handleSelectLibraryItem}
                    onOpenFolder={activeSearch ? handleOpenContainingFolder : undefined}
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
                {displayedBrowseItems.map((it) => (
                  <MediaCard
                    key={`${it.server_id}-${it.external_id}`}
                    item={it}
                    serverName={serverNameMap.get(it.server_id)}
                    showPathHint={Boolean(activeSearch) || selectedServerId === null}
                    highlightTerms={highlightTerms}
                    onSelect={handleSelectLibraryItem}
                    onOpenFolder={activeSearch ? handleOpenContainingFolder : undefined}
                  />
                ))}
              </div>
            ) : (
              <div className="grid grid-cols-2 gap-3.5 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 xl:grid-cols-6 2xl:grid-cols-7">
                {displayedBrowseItems.map((it) => (
                  <MediaCard
                    key={`${it.server_id}-${it.external_id}`}
                    item={it}
                    serverName={serverNameMap.get(it.server_id)}
                    showPathHint={Boolean(activeSearch) || selectedServerId === null}
                    highlightTerms={highlightTerms}
                    onSelect={handleSelectLibraryItem}
                    onOpenFolder={activeSearch ? handleOpenContainingFolder : undefined}
                  />
                ))}
              </div>
            )}

            {/* 完整分页栏：支持 每页 60/120/200、上一页/下一页、任意页码直达跳转 与 追加加载 */}
            {!loading && browseItems.length > 0 && (
              <div className="smp-surface flex flex-wrap items-center justify-between gap-3 rounded-2xl border px-4 py-3 text-xs">
                <div className="flex flex-wrap items-center gap-2 smp-muted">
                  <span>
                    {locale === 'zh'
                      ? `第 ${currentPage} 页`
                      : locale === 'ja'
                        ? `${currentPage} ページ`
                        : `Page ${currentPage}`}
                    {browseTotalCount > (currentPage - 1) * pageSize + browseItems.length + 1
                      ? locale === 'zh'
                        ? ` / 共 ${Math.max(1, Math.ceil(browseTotalCount / pageSize))} 页（${browseTotalCount} 项）`
                        : ` / ${Math.max(1, Math.ceil(browseTotalCount / pageSize))} (${browseTotalCount})`
                      : browseTotalCount > (currentPage - 1) * pageSize + browseItems.length
                        ? locale === 'zh'
                          ? '（还有更多）'
                          : ' (+ more)'
                        : locale === 'zh'
                          ? `（本页 ${browseItems.length} 项）`
                          : ` (${browseItems.length} items)`}
                  </span>
                  <select
                    value={pageSize}
                    onChange={(e) => handlePageSizeChange(Number(e.target.value))}
                    className="smp-input rounded-lg border px-2 py-1 text-xs focus:outline-none"
                    aria-label="Page size"
                  >
                    {PAGE_SIZE_OPTIONS.map((sz) => (
                      <option key={sz} value={sz}>
                        {locale === 'zh' ? `每页 ${sz} 条` : `${sz} / page`}
                      </option>
                    ))}
                  </select>
                </div>

                <div className="flex flex-wrap items-center gap-1.5">
                  <button
                    type="button"
                    disabled={currentPage <= 1 || loading}
                    onClick={() => handleGoToPage(1)}
                    className="smp-btn-ghost rounded-lg border px-2.5 py-1.5 font-medium transition disabled:opacity-40"
                  >
                    {locale === 'zh' ? '首页' : 'First'}
                  </button>
                  <button
                    type="button"
                    disabled={currentPage <= 1 || loading}
                    onClick={() => handleGoToPage(currentPage - 1)}
                    className="smp-btn-ghost inline-flex items-center gap-1 rounded-lg border px-2.5 py-1.5 font-medium transition disabled:opacity-40"
                  >
                    <ChevronLeft className="h-3.5 w-3.5" />
                    <span>{locale === 'zh' ? '上一页' : 'Prev'}</span>
                  </button>
                  <button
                    type="button"
                    disabled={
                      loading ||
                      (currentPage - 1) * pageSize + browseItems.length >= browseTotalCount
                    }
                    onClick={() => handleGoToPage(currentPage + 1)}
                    className="smp-btn-ghost inline-flex items-center gap-1 rounded-lg border px-2.5 py-1.5 font-medium transition disabled:opacity-40"
                  >
                    <span>{locale === 'zh' ? '下一页' : 'Next'}</span>
                    <ChevronRight className="h-3.5 w-3.5" />
                  </button>
                  {browseTotalCount > (currentPage - 1) * pageSize + browseItems.length + 1 && (
                    <button
                      type="button"
                      disabled={loading}
                      onClick={() =>
                        handleGoToPage(Math.max(1, Math.ceil(browseTotalCount / pageSize)))
                      }
                      className="smp-btn-ghost rounded-lg border px-2.5 py-1.5 font-medium transition disabled:opacity-40"
                    >
                      {locale === 'zh' ? '末页' : 'Last'}
                    </button>
                  )}

                  <form
                    onSubmit={(e) => {
                      e.preventDefault();
                      const n = Number(jumpPageInput.trim());
                      if (Number.isFinite(n) && n >= 1) {
                        handleGoToPage(n);
                        setJumpPageInput('');
                      }
                    }}
                    className="ml-1 flex items-center gap-1"
                  >
                    <input
                      type="number"
                      min={1}
                      value={jumpPageInput}
                      onChange={(e) => setJumpPageInput(e.target.value)}
                      placeholder={locale === 'zh' ? '页码' : 'Page'}
                      className="smp-input w-16 rounded-lg border px-2 py-1 text-center text-xs focus:outline-none"
                    />
                    <button
                      type="submit"
                      disabled={!jumpPageInput.trim() || loading}
                      className="smp-btn-primary rounded-lg px-2.5 py-1.5 text-xs font-medium transition disabled:opacity-40"
                    >
                      {locale === 'zh' ? '跳转' : 'Go'}
                    </button>
                  </form>

                  {(currentPage - 1) * pageSize + browseItems.length < browseTotalCount && (
                    <button
                      type="button"
                      disabled={loadingMore}
                      onClick={handleLoadMore}
                      className="smp-btn-ghost ml-1 inline-flex items-center gap-1.5 whitespace-nowrap rounded-lg border px-2.5 py-1.5 font-medium transition disabled:opacity-50"
                    >
                      {loadingMore && <Loader2 className="h-3 w-3 animate-spin" />}
                      <span>
                        {loadingMore
                          ? t.library.loadingMore
                          : locale === 'zh'
                            ? '追加下一页'
                            : 'Append'}
                      </span>
                    </button>
                  )}
                </div>
              </div>
            )}
          </div>
        ) : tab === 'files' ? (
          <ErrorBoundary locale={locale}>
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
          </ErrorBoundary>
        ) : tab === 'studio' ? (
          <ErrorBoundary locale={locale} onReset={refreshStudio}>
            <StudioPanel
              status={fframesStatus}
              t={t}
              onRefresh={refreshStudio}
              onPlayClip={(c) => void handlePlayStudioClip(c)}
            />
          </ErrorBoundary>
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
        </ErrorBoundary>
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

      {/* Optional Admin Token Unlock Modal (triggered only on 401 when SMP_ADMIN_TOKEN is enabled) */}
      {adminAuthRequired && (
        <AdminUnlockModal
          locale={locale}
          onUnlocked={() => {
            setAdminAuthRequired(false);
            void loadCoreData();
          }}
        />
      )}

      {/* Fullscreen Cinema Video Player */}
      {activePlayback && capabilities && (
        <ErrorBoundary
          locale={locale}
          overlay
          onReset={() => {
            setActivePlayback(null);
            void refreshResumeSilent();
          }}
        >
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
        </ErrorBoundary>
      )}
    </div>
  );
};
