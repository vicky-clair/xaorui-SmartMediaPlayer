/**
 * 双模式媒体文件管理面板（ADR-0002 / ADR-0003）：
 * 1) 媒体库文件夹模式：按文件夹层级浏览 Emby/Jellyfin/Plex/WebDAV/Samba，支持编辑元数据/重命名、授权删除、扫库与含子目录递归搜索；
 * 2) 本地挂载目录模式：在受限路径沙箱内浏览、含子目录递归搜索、新建文件夹、重命名、移动、即点即播（含连续播放队列）与二次确认永久删除。
 */
import React, { useCallback, useEffect, useMemo, useState } from 'react';
import {
  AlertTriangle,
  Captions,
  ChevronRight,
  File,
  Film,
  Folder,
  FolderInput,
  FolderPlus,
  HardDrive,
  Image as ImageIcon,
  Loader2,
  Music,
  Pencil,
  Play,
  RefreshCw,
  Search,
  Server,
  Trash2,
  X,
} from 'lucide-react';
import type {
  FileEntryInfo,
  FileEntryKind,
  Library,
  MediaItem,
  MediaRootInfo,
  MediaServer,
} from '../types';
import type { Messages } from '../lib/i18n';
import { api } from '../lib/api';

interface FileManagerPanelProps {
  servers: MediaServer[];
  libraries: Library[];
  t: Messages;
  onGoServers: () => void;
  onPlayServerItem: (item: MediaItem, siblingItems?: MediaItem[]) => void;
  onPlayLocalFile: (
    entry: FileEntryInfo,
    siblingSubs: FileEntryInfo[],
    siblingVideos?: FileEntryInfo[],
  ) => void;
}

type ManagerMode = 'server' | 'local';
type LocalKindFilter = 'all' | 'video' | 'subtitle';
type LocalSortBy = 'name' | 'size' | 'modified';

interface ServerBreadcrumb {
  id: string;
  label: string;
  isLibrary: boolean;
}

function formatSize(bytes: number): string {
  if (bytes <= 0) return '—';
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

export const FileManagerPanel: React.FC<FileManagerPanelProps> = ({
  servers,
  libraries,
  t,
  onGoServers,
  onPlayServerItem,
  onPlayLocalFile,
}) => {
  const [mode, setMode] = useState<ManagerMode>(() => (servers.length > 0 ? 'server' : 'local'));
  const [filterText, setFilterText] = useState('');
  const [debouncedFilter, setDebouncedFilter] = useState('');
  const [recursiveFilter, setRecursiveFilter] = useState(false);
  const [statusNotice, setStatusNotice] = useState<{ ok: boolean; text: string } | null>(null);

  useEffect(() => {
    const id = window.setTimeout(() => setDebouncedFilter(filterText.trim()), 320);
    return () => window.clearTimeout(id);
  }, [filterText]);

  // Server Folder Mode state
  const [selectedServerId, setSelectedServerId] = useState<string>(() => servers[0]?.id ?? '');
  const [serverTrail, setServerTrail] = useState<ServerBreadcrumb[]>([]);
  const [serverItems, setServerItems] = useState<MediaItem[]>([]);
  const [serverLoading, setServerLoading] = useState(false);
  const [scanning, setScanning] = useState(false);

  // Local Mounted Directory Mode state
  const [roots, setRoots] = useState<MediaRootInfo[]>([]);
  const [selectedRootId, setSelectedRootId] = useState<string>('');
  const [localPath, setLocalPath] = useState<string>('');
  const [localEntries, setLocalEntries] = useState<FileEntryInfo[]>([]);
  const [localLoading, setLocalLoading] = useState(false);
  const [localKindFilter, setLocalKindFilter] = useState<LocalKindFilter>('all');
  const [localSortBy, setLocalSortBy] = useState<LocalSortBy>('name');

  // Action Modals
  const [mkdirOpen, setMkdirOpen] = useState(false);
  const [mkdirName, setMkdirName] = useState('');

  const [renameTarget, setRenameTarget] = useState<FileEntryInfo | null>(null);
  const [renameValue, setRenameValue] = useState('');

  const [moveTarget, setMoveTarget] = useState<FileEntryInfo | null>(null);
  const [moveDest, setMoveDest] = useState('');

  const [editItem, setEditItem] = useState<MediaItem | null>(null);
  const [editTitle, setEditTitle] = useState('');
  const [editYear, setEditYear] = useState('');
  const [editOverview, setEditOverview] = useState('');

  // Explicit Double-Confirmation Permanent Delete Modal
  const [deleteConfirm, setDeleteConfirm] = useState<
    | { kind: 'local'; entry: FileEntryInfo }
    | { kind: 'server'; item: MediaItem; serverName: string }
    | null
  >(null);
  const [actionBusy, setActionBusy] = useState(false);

  useEffect(() => {
    if (!selectedServerId && servers.length > 0) {
      setSelectedServerId(servers[0].id);
    }
  }, [servers, selectedServerId]);

  const activeServer = useMemo(
    () => servers.find((s) => s.id === selectedServerId) ?? null,
    [servers, selectedServerId],
  );

  const serverLibs = useMemo(
    () => libraries.filter((l) => l.server_id === selectedServerId),
    [libraries, selectedServerId],
  );

  const serverAbortRef = React.useRef<AbortController | null>(null);
  const localAbortRef = React.useRef<AbortController | null>(null);

  const loadServerFolder = useCallback(
    async (serverId: string, trail: ServerBreadcrumb[], recursiveSearch = '') => {
      serverAbortRef.current?.abort();
      const ctrl = new AbortController();
      serverAbortRef.current = ctrl;
      const kw = recursiveSearch.trim();
      if (!serverId || (trail.length === 0 && !kw)) {
        setServerItems([]);
        setServerLoading(false);
        return;
      }
      setServerLoading(true);
      setStatusNotice(null);
      try {
        const top = trail.length > 0 ? trail[trail.length - 1] : null;
        const page = await api.listMedia({
          server_id: serverId,
          library_id: top?.isLibrary ? top.id : undefined,
          parent_id: top && !top.isLibrary ? top.id : undefined,
          search: kw || undefined,
          folder_mode: !kw,
          limit: 200,
          signal: ctrl.signal,
        });
        if (ctrl.signal.aborted) return;
        setServerItems(page.items);
      } catch (err) {
        if (ctrl.signal.aborted || (err instanceof DOMException && err.name === 'AbortError')) {
          return;
        }
        setStatusNotice({
          ok: false,
          text: err instanceof Error ? err.message : t.files.opFailed,
        });
      } finally {
        if (!ctrl.signal.aborted) {
          setServerLoading(false);
        }
      }
    },
    [t.files.opFailed],
  );

  const loadLocalRoots = useCallback(async () => {
    try {
      const list = await api.listFileRoots();
      setRoots(list);
      const firstValid = list.find((r) => r.exists) ?? list[0];
      if (firstValid && !selectedRootId) {
        setSelectedRootId(firstValid.id);
      }
    } catch {
      setRoots([]);
    }
  }, [selectedRootId]);

  const loadLocalDir = useCallback(
    async (rootId: string, path: string, recursiveSearch = '') => {
      if (!rootId) return;
      localAbortRef.current?.abort();
      const ctrl = new AbortController();
      localAbortRef.current = ctrl;
      setLocalLoading(true);
      setStatusNotice(null);
      try {
        const kw = recursiveSearch.trim();
        const resp = await api.listFiles(
          rootId,
          path,
          kw ? { search: kw, recursive: true, signal: ctrl.signal } : { signal: ctrl.signal },
        );
        if (ctrl.signal.aborted) return;
        setLocalPath(resp.current_path);
        setLocalEntries(resp.entries);
      } catch (err) {
        if (ctrl.signal.aborted || (err instanceof DOMException && err.name === 'AbortError')) {
          return;
        }
        setStatusNotice({
          ok: false,
          text: err instanceof Error ? err.message : t.files.opFailed,
        });
        setLocalEntries([]);
      } finally {
        if (!ctrl.signal.aborted) {
          setLocalLoading(false);
        }
      }
    },
    [t.files.opFailed],
  );

  useEffect(() => {
    void loadLocalRoots();
  }, [loadLocalRoots]);

  useEffect(() => {
    if (mode === 'local' && selectedRootId) {
      const rootObj = roots.find((r) => r.id === selectedRootId);
      if (rootObj?.exists) {
        void loadLocalDir(selectedRootId, localPath, recursiveFilter ? debouncedFilter : '');
      }
    }
  }, [mode, selectedRootId, roots, localPath, recursiveFilter, debouncedFilter, loadLocalDir]);

  useEffect(() => {
    if (mode === 'server' && selectedServerId) {
      const kw = recursiveFilter ? debouncedFilter : '';
      if (serverTrail.length > 0 || kw) {
        void loadServerFolder(selectedServerId, serverTrail, kw);
      } else {
        setServerItems([]);
      }
    }
  }, [mode, selectedServerId, serverTrail, recursiveFilter, debouncedFilter, loadServerFolder]);

  const handleOpenServerLibrary = (lib: Library) => {
    setFilterText('');
    setServerTrail([{ id: lib.external_id, label: lib.name, isLibrary: true }]);
  };

  const handleOpenServerFolder = (item: MediaItem) => {
    setFilterText('');
    setServerTrail((prev) => [
      ...prev,
      { id: item.external_id, label: item.title, isLibrary: false },
    ]);
  };

  const handleTriggerScan = async () => {
    if (!selectedServerId) return;
    setScanning(true);
    setStatusNotice(null);
    try {
      const libId = serverTrail[0]?.isLibrary ? serverTrail[0].id : undefined;
      await api.refreshLibrary(selectedServerId, libId);
      setStatusNotice({ ok: true, text: t.files.scanTriggered });
    } catch (err) {
      setStatusNotice({
        ok: false,
        text: err instanceof Error ? err.message : t.files.opFailed,
      });
    } finally {
      setScanning(false);
    }
  };

  const handleCreateFolder = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!selectedRootId || !mkdirName.trim()) return;
    setActionBusy(true);
    try {
      await api.mkdirFile(selectedRootId, localPath, mkdirName.trim());
      setMkdirOpen(false);
      setMkdirName('');
      await loadLocalDir(selectedRootId, localPath);
    } catch (err) {
      setStatusNotice({
        ok: false,
        text: err instanceof Error ? err.message : t.files.opFailed,
      });
    } finally {
      setActionBusy(false);
    }
  };

  const handleRenameSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!renameTarget || !selectedRootId || !renameValue.trim()) return;
    setActionBusy(true);
    try {
      await api.renameFile(selectedRootId, renameTarget.rel_path, renameValue.trim());
      setRenameTarget(null);
      await loadLocalDir(selectedRootId, localPath);
    } catch (err) {
      setStatusNotice({
        ok: false,
        text: err instanceof Error ? err.message : t.files.opFailed,
      });
    } finally {
      setActionBusy(false);
    }
  };

  const handleMoveSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!moveTarget || !selectedRootId) return;
    setActionBusy(true);
    try {
      await api.moveFile(selectedRootId, moveTarget.rel_path, moveDest.trim());
      setMoveTarget(null);
      await loadLocalDir(selectedRootId, localPath);
    } catch (err) {
      setStatusNotice({
        ok: false,
        text: err instanceof Error ? err.message : t.files.opFailed,
      });
    } finally {
      setActionBusy(false);
    }
  };

  const handleSaveMetadata = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!editItem) return;
    setActionBusy(true);
    try {
      const parsedYear = editYear.trim() ? Number(editYear.trim()) : undefined;
      await api.updateMediaItem(editItem.server_id, editItem.external_id, {
        title: editTitle.trim() || undefined,
        overview: editOverview,
        year: parsedYear && Number.isFinite(parsedYear) ? parsedYear : undefined,
      });
      setEditItem(null);
      await loadServerFolder(selectedServerId, serverTrail);
    } catch (err) {
      setStatusNotice({
        ok: false,
        text: err instanceof Error ? err.message : t.files.opFailed,
      });
    } finally {
      setActionBusy(false);
    }
  };

  const handleConfirmedDelete = async () => {
    if (!deleteConfirm) return;
    setActionBusy(true);
    try {
      if (deleteConfirm.kind === 'local') {
        await api.deleteFileEntry(selectedRootId, deleteConfirm.entry.rel_path);
        setDeleteConfirm(null);
        await loadLocalDir(selectedRootId, localPath);
      } else {
        await api.deleteMediaItem(deleteConfirm.item.server_id, deleteConfirm.item.external_id);
        setDeleteConfirm(null);
        await loadServerFolder(selectedServerId, serverTrail);
      }
    } catch (err) {
      setStatusNotice({
        ok: false,
        text: err instanceof Error ? err.message : t.files.opFailed,
      });
      setDeleteConfirm(null);
    } finally {
      setActionBusy(false);
    }
  };

  const kindLabel = (kind: FileEntryKind) => {
    switch (kind) {
      case 'folder':
        return t.files.kindFolder;
      case 'video':
        return t.files.kindVideo;
      case 'audio':
        return t.files.kindAudio;
      case 'subtitle':
        return t.files.kindSubtitle;
      case 'image':
        return t.files.kindImage;
      default:
        return t.files.kindOther;
    }
  };

  const kindIcon = (kind: FileEntryKind) => {
    switch (kind) {
      case 'folder':
        return <Folder className="h-4 w-4 text-amber-500 shrink-0" />;
      case 'video':
        return <Film className="h-4 w-4 smp-accent-text shrink-0" />;
      case 'audio':
        return <Music className="h-4 w-4 text-emerald-500 shrink-0" />;
      case 'subtitle':
        return <Captions className="h-4 w-4 text-purple-400 shrink-0" />;
      case 'image':
        return <ImageIcon className="h-4 w-4 text-pink-400 shrink-0" />;
      default:
        return <File className="h-4 w-4 smp-subtle shrink-0" />;
    }
  };

  // 弹窗打开时支持 Esc 快捷键关闭并锁定背后页面滚动
  const hasOpenModal = Boolean(
    mkdirOpen || renameTarget || moveTarget || editItem || deleteConfirm,
  );
  useEffect(() => {
    if (!hasOpenModal) return;
    const prevOverflow = document.body.style.overflow;
    document.body.style.overflow = 'hidden';
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key !== 'Escape' || actionBusy) return;
      e.preventDefault();
      setMkdirOpen(false);
      setRenameTarget(null);
      setMoveTarget(null);
      setEditItem(null);
      setDeleteConfirm(null);
    };
    window.addEventListener('keydown', onKeyDown);
    return () => {
      document.body.style.overflow = prevOverflow;
      window.removeEventListener('keydown', onKeyDown);
    };
  }, [hasOpenModal, actionBusy]);

  const localSegments = localPath ? localPath.split('/').filter(Boolean) : [];
  const filteredLocalEntries = useMemo(() => {
    let list = localEntries;
    if (!recursiveFilter) {
      const tokens = filterText.trim().toLowerCase().split(/\s+/).filter(Boolean);
      if (tokens.length > 0) {
        list = list.filter((e) => {
          const hay = `${e.name} ${e.rel_path}`.toLowerCase();
          return tokens.every((tok) => hay.includes(tok));
        });
      }
    }
    if (localKindFilter === 'video') {
      list = list.filter((e) => e.is_dir || e.kind === 'video' || e.kind === 'audio');
    } else if (localKindFilter === 'subtitle') {
      list = list.filter((e) => e.is_dir || e.kind === 'subtitle');
    }
    const sorted = [...list];
    sorted.sort((a, b) => {
      if (a.is_dir !== b.is_dir) return a.is_dir ? -1 : 1;
      if (localSortBy === 'size') {
        return b.size_bytes - a.size_bytes || a.name.localeCompare(b.name);
      }
      if (localSortBy === 'modified') {
        const ta = a.modified_at ? Date.parse(a.modified_at) : 0;
        const tb = b.modified_at ? Date.parse(b.modified_at) : 0;
        return tb - ta || a.name.localeCompare(b.name);
      }
      return a.name.localeCompare(b.name);
    });
    return sorted;
  }, [localEntries, filterText, recursiveFilter, localKindFilter, localSortBy]);

  const filteredServerItems = useMemo(() => {
    if (recursiveFilter) return serverItems;
    const tokens = filterText.trim().toLowerCase().split(/\s+/).filter(Boolean);
    if (tokens.length === 0) return serverItems;
    return serverItems.filter((it) => {
      const hay = `${it.title} ${it.file_path ?? ''}`.toLowerCase();
      return tokens.every((tok) => hay.includes(tok));
    });
  }, [serverItems, filterText, recursiveFilter]);

  const localSubfolders = useMemo(
    () => localEntries.filter((e) => e.is_dir && e.rel_path !== moveTarget?.rel_path),
    [localEntries, moveTarget],
  );

  const localSubtitles = useMemo(
    () => localEntries.filter((e) => e.kind === 'subtitle' && e.extension === 'vtt'),
    [localEntries],
  );

  const localPlayableEntries = useMemo(
    () =>
      filteredLocalEntries.filter(
        (e) => !e.is_dir && (e.kind === 'video' || e.kind === 'audio'),
      ),
    [filteredLocalEntries],
  );

  const serverPlayableItems = useMemo(
    () =>
      filteredServerItems.filter(
        (it) =>
          it.item_type !== 'folder' &&
          it.item_type !== 'series' &&
          it.item_type !== 'season',
      ),
    [filteredServerItems],
  );

  return (
    <div className="mx-auto max-w-6xl space-y-6">
      {/* Header + Dual Mode Switcher */}
      <div className="flex flex-wrap items-end justify-between gap-4">
        <div>
          <h1 className="text-2xl font-bold tracking-tight smp-text-strong">{t.files.title}</h1>
          <p className="mt-1 text-xs smp-muted">{t.files.desc}</p>
        </div>

        <div className="smp-surface-2 flex shrink-0 rounded-xl border p-1 text-xs">
          <button
            type="button"
            onClick={() => {
              setMode('server');
              setStatusNotice(null);
            }}
            className={`flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-lg px-3.5 py-1.5 font-medium transition ${
              mode === 'server' ? 'smp-btn-primary' : 'smp-muted'
            }`}
          >
            <Server className="h-3.5 w-3.5 shrink-0" />
            <span>{t.files.modeServer}</span>
          </button>
          <button
            type="button"
            onClick={() => {
              setMode('local');
              setStatusNotice(null);
            }}
            className={`flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-lg px-3.5 py-1.5 font-medium transition ${
              mode === 'local' ? 'smp-btn-primary' : 'smp-muted'
            }`}
          >
            <HardDrive className="h-3.5 w-3.5 shrink-0" />
            <span>{t.files.modeLocal}</span>
          </button>
        </div>
      </div>

      {statusNotice && (
        <div
          role="status"
          aria-live="polite"
          className={`flex items-center justify-between rounded-xl border px-4 py-2.5 text-xs ${
            statusNotice.ok
              ? 'border-emerald-500/30 bg-emerald-500/10 text-emerald-500'
              : 'border-red-500/30 bg-red-500/10 text-red-500'
          }`}
        >
          <span>{statusNotice.text}</span>
          <button
            type="button"
            onClick={() => setStatusNotice(null)}
            aria-label={t.files.cancel}
          >
            <X className="h-3.5 w-3.5" aria-hidden="true" />
          </button>
        </div>
      )}

      {/* MODE 1: MEDIA SERVER FOLDER BROWSER */}
      {mode === 'server' ? (
        servers.length === 0 ? (
          <div className="smp-surface rounded-2xl border p-10 text-center space-y-4">
            <Server className="mx-auto h-10 w-10 smp-subtle" />
            <p className="text-sm smp-muted">{t.files.noServers}</p>
            <button
              onClick={onGoServers}
              className="smp-btn-primary inline-flex items-center gap-1.5 rounded-xl px-4 py-2 text-xs font-semibold transition"
            >
              {t.files.goAddServer}
            </button>
          </div>
        ) : (
          <div className="smp-surface overflow-hidden rounded-2xl border shadow-sm">
            {/* Toolbar */}
            <div
              className="flex flex-wrap items-center justify-between gap-3 border-b px-4 py-3"
              style={{ borderColor: 'var(--smp-border)' }}
            >
              <div className="flex flex-wrap items-center gap-2">
                <select
                  value={selectedServerId}
                  onChange={(e) => {
                    setSelectedServerId(e.target.value);
                    setServerTrail([]);
                    setServerItems([]);
                  }}
                  aria-label={t.files.selectServer}
                  className="smp-input rounded-lg border px-2.5 py-1.5 text-xs font-medium focus:outline-none"
                >
                  {servers.map((srv) => (
                    <option key={srv.id} value={srv.id}>
                      {srv.name} ({srv.server_type.toUpperCase()})
                    </option>
                  ))}
                </select>

                {/* Breadcrumbs */}
                <div className="flex items-center gap-1 text-xs">
                  <button
                    onClick={() => {
                      setServerTrail([]);
                      setServerItems([]);
                    }}
                    className="rounded-md px-2 py-1 font-medium smp-accent-text hover:underline"
                  >
                    {t.files.rootLabel}
                  </button>
                  {serverTrail.map((crumb, idx) => (
                    <React.Fragment key={`${crumb.id}-${idx}`}>
                      <ChevronRight className="h-3.5 w-3.5 smp-subtle" />
                      <button
                        onClick={() => setServerTrail(serverTrail.slice(0, idx + 1))}
                        className="max-w-44 truncate rounded-md px-1.5 py-1 font-medium smp-text-strong hover:underline"
                      >
                        {crumb.label}
                      </button>
                    </React.Fragment>
                  ))}
                </div>
              </div>

              <div className="flex flex-wrap items-center gap-2">
                <div className="relative">
                  <Search className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 smp-subtle" />
                  <input
                    value={filterText}
                    onChange={(e) => setFilterText(e.target.value)}
                    placeholder={
                      recursiveFilter
                        ? t.files.filterRecursivePlaceholder
                        : t.files.filterPlaceholder
                    }
                    className="smp-input w-44 sm:w-52 rounded-lg border py-1.5 pl-8 pr-7 text-xs focus:outline-none"
                  />
                  {filterText && (
                    <button
                      type="button"
                      onClick={() => setFilterText('')}
                      className="absolute right-2 top-1/2 -translate-y-1/2 smp-subtle hover:opacity-100"
                      aria-label={t.library.clearSearch}
                    >
                      <X className="h-3.5 w-3.5" />
                    </button>
                  )}
                </div>
                <div className="smp-surface-2 flex shrink-0 rounded-lg border p-0.5 text-[11px]">
                  <button
                    type="button"
                    onClick={() => setRecursiveFilter(false)}
                    className={`whitespace-nowrap rounded-md px-2 py-1 font-medium transition ${
                      !recursiveFilter ? 'smp-btn-primary' : 'smp-muted'
                    }`}
                  >
                    {t.files.filterCurrentOnly}
                  </button>
                  <button
                    type="button"
                    onClick={() => setRecursiveFilter(true)}
                    className={`whitespace-nowrap rounded-md px-2 py-1 font-medium transition ${
                      recursiveFilter ? 'smp-btn-primary' : 'smp-muted'
                    }`}
                  >
                    {t.files.filterRecursive}
                  </button>
                </div>
                <button
                  onClick={() => void handleTriggerScan()}
                  disabled={scanning}
                  className="smp-btn-ghost flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-lg border px-3 py-1.5 text-xs font-medium transition"
                >
                  <RefreshCw className={`h-3.5 w-3.5 ${scanning ? 'animate-spin' : ''}`} />
                  {t.files.scanLibrary}
                </button>
              </div>
            </div>

            {/* Body */}
            {serverTrail.length === 0 && !(recursiveFilter && debouncedFilter) ? (
              <div className="divide-y" style={{ borderColor: 'var(--smp-border)' }}>
                {serverLibs.length === 0 ? (
                  <div className="p-10 text-center text-sm smp-muted">{t.files.emptyFolder}</div>
                ) : (
                  serverLibs.map((lib) => (
                    <div
                      key={lib.external_id}
                      onClick={() => handleOpenServerLibrary(lib)}
                      className="flex cursor-pointer items-center justify-between gap-4 px-4 py-3 transition hover:bg-[var(--smp-hover)]"
                    >
                      <div className="flex items-center gap-3 min-w-0">
                        <Folder className="h-5 w-5 text-amber-500 shrink-0" />
                        <div className="min-w-0">
                          <div className="truncate text-sm font-medium smp-text-strong">
                            {lib.name}
                          </div>
                          <div className="text-[11px] uppercase smp-subtle">
                            {lib.server_type} · {lib.collection_type}
                          </div>
                        </div>
                      </div>
                      <ChevronRight className="h-4 w-4 smp-subtle" />
                    </div>
                  ))
                )}
              </div>
            ) : serverLoading ? (
              <div className="flex h-48 items-center justify-center">
                <Loader2 className="h-6 w-6 animate-spin smp-accent-text" />
              </div>
            ) : filteredServerItems.length === 0 ? (
              <div className="p-10 text-center text-sm smp-muted">{t.files.emptyFolder}</div>
            ) : (
              <div className="overflow-x-auto">
                <table className="w-full text-left text-xs">
                  <thead>
                    <tr
                      className="border-b smp-surface-2 smp-muted"
                      style={{ borderColor: 'var(--smp-border)' }}
                    >
                      <th className="px-4 py-2.5 font-medium">{t.files.colName}</th>
                      <th className="px-3 py-2.5 font-medium">{t.files.colType}</th>
                      <th className="px-3 py-2.5 font-medium">{t.files.colSize}</th>
                      <th className="px-4 py-2.5 text-right font-medium">{t.files.colActions}</th>
                    </tr>
                  </thead>
                  <tbody className="divide-y" style={{ borderColor: 'var(--smp-border)' }}>
                    {filteredServerItems.map((it) => {
                      const isFolderLike =
                        it.item_type === 'folder' ||
                        it.item_type === 'series' ||
                        it.item_type === 'season';
                      const src = it.media_sources[0];
                      return (
                        <tr
                          key={it.external_id}
                          className="transition hover:bg-[var(--smp-hover)]"
                        >
                          <td className="px-4 py-2.5">
                            <button
                              onClick={() =>
                                isFolderLike
                                  ? handleOpenServerFolder(it)
                                  : onPlayServerItem(it, serverPlayableItems)
                              }
                              className="flex items-center gap-2.5 text-left min-w-0 max-w-md"
                            >
                              {isFolderLike ? (
                                <Folder className="h-4 w-4 text-amber-500 shrink-0" />
                              ) : (
                                <Film className="h-4 w-4 smp-accent-text shrink-0" />
                              )}
                              <div className="min-w-0">
                                <div className="truncate font-medium smp-text-strong hover:underline">
                                  {it.title}
                                  {it.year ? ` (${it.year})` : ''}
                                </div>
                                {it.file_path && (
                                  <div className="truncate font-mono text-[10px] smp-subtle">
                                    {it.file_path}
                                  </div>
                                )}
                              </div>
                            </button>
                          </td>
                          <td className="px-3 py-2.5 uppercase smp-muted">
                            {isFolderLike
                              ? it.item_type
                              : src?.container || it.item_type}
                          </td>
                          <td className="px-3 py-2.5 font-mono smp-muted">
                            {formatSize(src?.size_bytes ?? 0)}
                          </td>
                          <td className="px-4 py-2.5">
                            <div className="flex items-center justify-end gap-1">
                              {isFolderLike ? (
                                <button
                                  onClick={() => handleOpenServerFolder(it)}
                                  className="smp-btn-ghost rounded-lg border px-2 py-1 text-[11px]"
                                >
                                  {t.files.openFolder}
                                </button>
                              ) : (
                                <button
                                  onClick={() => onPlayServerItem(it, serverPlayableItems)}
                                  className="smp-accent-soft rounded-lg p-1.5 transition hover:opacity-80"
                                  title={t.files.play}
                                >
                                  <Play className="h-3.5 w-3.5 fill-current" />
                                </button>
                              )}
                              {it.item_type !== 'folder' && (
                                <button
                                  onClick={() => {
                                    setEditItem(it);
                                    setEditTitle(it.title);
                                    setEditYear(it.year ? String(it.year) : '');
                                    setEditOverview(it.overview ?? '');
                                  }}
                                  className="rounded-lg p-1.5 smp-muted hover:bg-[var(--smp-hover)] hover:text-[var(--smp-text-strong)] transition"
                                  title={t.files.editMeta}
                                >
                                  <Pencil className="h-3.5 w-3.5" />
                                </button>
                              )}
                              <button
                                onClick={() =>
                                  setDeleteConfirm({
                                    kind: 'server',
                                    item: it,
                                    serverName: activeServer?.name ?? it.server_type,
                                  })
                                }
                                className="rounded-lg p-1.5 smp-muted hover:bg-red-500/15 hover:text-red-500 transition"
                                title={t.files.deleteBtn}
                              >
                                <Trash2 className="h-3.5 w-3.5" />
                              </button>
                            </div>
                          </td>
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
              </div>
            )}
          </div>
        )
      ) : (
        /* MODE 2: LOCAL MOUNTED MEDIA DIRECTORY MANAGER */
        <div className="smp-surface overflow-hidden rounded-2xl border shadow-sm">
          {roots.filter((r) => r.exists).length === 0 ? (
            <div className="p-10 text-center space-y-2">
              <HardDrive className="mx-auto h-10 w-10 smp-subtle" />
              <p className="text-sm smp-muted">{t.files.noRoots}</p>
            </div>
          ) : (
            <>
              {/* Toolbar */}
              <div
                className="flex flex-wrap items-center justify-between gap-3 border-b px-4 py-3"
                style={{ borderColor: 'var(--smp-border)' }}
              >
                <div className="flex flex-wrap items-center gap-2">
                  {roots.filter((r) => r.exists).length > 1 && (
                    <select
                      value={selectedRootId}
                      onChange={(e) => {
                        setSelectedRootId(e.target.value);
                        setLocalPath('');
                      }}
                      className="smp-input rounded-lg border px-2.5 py-1.5 text-xs font-medium focus:outline-none"
                    >
                      {roots
                        .filter((r) => r.exists)
                        .map((r) => (
                          <option key={r.id} value={r.id}>
                            /{r.name}
                          </option>
                        ))}
                    </select>
                  )}

                  {/* Breadcrumbs */}
                  <div className="flex flex-wrap items-center gap-1 text-xs">
                    <button
                      onClick={() => setLocalPath('')}
                      className="rounded-md px-2 py-1 font-medium smp-accent-text hover:underline"
                    >
                      /{roots.find((r) => r.id === selectedRootId)?.name ?? 'media'}
                    </button>
                    {localSegments.map((seg, idx) => {
                      const targetPath = localSegments.slice(0, idx + 1).join('/');
                      return (
                        <React.Fragment key={targetPath}>
                          <ChevronRight className="h-3.5 w-3.5 smp-subtle" />
                          <button
                            onClick={() => setLocalPath(targetPath)}
                            className="max-w-44 truncate rounded-md px-1.5 py-1 font-medium smp-text-strong hover:underline"
                          >
                            {seg}
                          </button>
                        </React.Fragment>
                      );
                    })}
                  </div>
                </div>

                <div className="flex flex-wrap items-center gap-2">
                  <div className="relative">
                    <Search className="pointer-events-none absolute left-2.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 smp-subtle" />
                    <input
                      value={filterText}
                      onChange={(e) => setFilterText(e.target.value)}
                      placeholder={
                        recursiveFilter
                          ? t.files.filterRecursivePlaceholder
                          : t.files.filterPlaceholder
                      }
                      className="smp-input w-44 sm:w-52 rounded-lg border py-1.5 pl-8 pr-7 text-xs focus:outline-none"
                    />
                    {filterText && (
                      <button
                        type="button"
                        onClick={() => setFilterText('')}
                        className="absolute right-2 top-1/2 -translate-y-1/2 smp-subtle hover:opacity-100"
                        aria-label={t.library.clearSearch}
                      >
                        <X className="h-3.5 w-3.5" />
                      </button>
                    )}
                  </div>
                  <div className="smp-surface-2 flex shrink-0 rounded-lg border p-0.5 text-[11px]">
                    <button
                      type="button"
                      onClick={() => setRecursiveFilter(false)}
                      className={`whitespace-nowrap rounded-md px-2 py-1 font-medium transition ${
                        !recursiveFilter ? 'smp-btn-primary' : 'smp-muted'
                      }`}
                    >
                      {t.files.filterCurrentOnly}
                    </button>
                    <button
                      type="button"
                      onClick={() => setRecursiveFilter(true)}
                      className={`whitespace-nowrap rounded-md px-2 py-1 font-medium transition ${
                        recursiveFilter ? 'smp-btn-primary' : 'smp-muted'
                      }`}
                    >
                      {t.files.filterRecursive}
                    </button>
                  </div>
                  <div className="smp-surface-2 flex shrink-0 rounded-lg border p-0.5 text-[11px]">
                    {(
                      [
                        { id: 'all', label: t.files.kindOther === 'Other' ? 'All' : '全部' },
                        { id: 'video', label: t.files.kindVideo },
                        { id: 'subtitle', label: t.files.kindSubtitle },
                      ] as { id: LocalKindFilter; label: string }[]
                    ).map((opt) => (
                      <button
                        key={opt.id}
                        type="button"
                        onClick={() => setLocalKindFilter(opt.id)}
                        className={`whitespace-nowrap rounded-md px-2 py-1 font-medium transition ${
                          localKindFilter === opt.id ? 'smp-btn-primary' : 'smp-muted'
                        }`}
                      >
                        {opt.label}
                      </button>
                    ))}
                  </div>
                  <select
                    value={localSortBy}
                    onChange={(e) => setLocalSortBy(e.target.value as LocalSortBy)}
                    className="smp-input rounded-lg border px-2 py-1.5 text-[11px] font-medium focus:outline-none"
                    aria-label="Sort local files"
                  >
                    <option value="name">{t.files.colName}</option>
                    <option value="size">{t.files.colSize}</option>
                    <option value="modified">
                      {t.files.kindOther === 'Other' ? 'Modified' : '修改时间'}
                    </option>
                  </select>
                  <button
                    onClick={() => {
                      setMkdirName('');
                      setMkdirOpen(true);
                    }}
                    className="smp-btn-primary flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-lg px-3 py-1.5 text-xs font-semibold transition"
                  >
                    <FolderPlus className="h-3.5 w-3.5" />
                    {t.files.newFolder}
                  </button>
                  <button
                    onClick={() =>
                      void loadLocalDir(
                        selectedRootId,
                        localPath,
                        recursiveFilter ? debouncedFilter : '',
                      )
                    }
                    className="smp-btn-ghost rounded-lg border p-1.5 transition"
                    title="Refresh"
                  >
                    <RefreshCw className={`h-3.5 w-3.5 ${localLoading ? 'animate-spin' : ''}`} />
                  </button>
                </div>
              </div>

              {localLoading ? (
                <div className="flex h-48 items-center justify-center">
                  <Loader2 className="h-6 w-6 animate-spin smp-accent-text" />
                </div>
              ) : filteredLocalEntries.length === 0 ? (
                <div className="p-10 text-center space-y-2">
                  <Folder className="mx-auto h-9 w-9 smp-subtle" />
                  <p className="text-sm font-medium smp-text-strong">{t.files.emptyFolder}</p>
                  <p className="mx-auto max-w-md text-xs smp-muted">{t.files.emptyLocalHint}</p>
                </div>
              ) : (
                <div className="overflow-x-auto">
                  <table className="w-full text-left text-xs">
                    <thead>
                      <tr
                        className="border-b smp-surface-2 smp-muted"
                        style={{ borderColor: 'var(--smp-border)' }}
                      >
                        <th className="px-4 py-2.5 font-medium">{t.files.colName}</th>
                        <th className="px-3 py-2.5 font-medium">{t.files.colType}</th>
                        <th className="px-3 py-2.5 font-medium">{t.files.colSize}</th>
                        <th className="px-4 py-2.5 text-right font-medium">{t.files.colActions}</th>
                      </tr>
                    </thead>
                    <tbody className="divide-y" style={{ borderColor: 'var(--smp-border)' }}>
                      {filteredLocalEntries.map((entry) => {
                        const playable = entry.kind === 'video' || entry.kind === 'audio';
                        return (
                          <tr
                            key={entry.rel_path}
                            className="transition hover:bg-[var(--smp-hover)]"
                          >
                            <td className="px-4 py-2.5">
                              <button
                                onClick={() => {
                                  if (entry.is_dir) {
                                    setFilterText('');
                                    setLocalPath(entry.rel_path);
                                  } else if (playable) {
                                    onPlayLocalFile(entry, localSubtitles, localPlayableEntries);
                                  }
                                }}
                                className="flex items-center gap-2.5 text-left min-w-0 max-w-md"
                              >
                                {kindIcon(entry.kind)}
                                <span className="truncate font-medium smp-text-strong hover:underline">
                                  {entry.name}
                                </span>
                              </button>
                            </td>
                            <td className="px-3 py-2.5 smp-muted">
                              {kindLabel(entry.kind)}
                              {entry.extension ? ` · ${entry.extension.toUpperCase()}` : ''}
                            </td>
                            <td className="px-3 py-2.5 font-mono smp-muted">
                              {formatSize(entry.size_bytes)}
                            </td>
                            <td className="px-4 py-2.5">
                              <div className="flex items-center justify-end gap-1">
                                {playable && (
                                  <button
                                    onClick={() =>
                                      onPlayLocalFile(entry, localSubtitles, localPlayableEntries)
                                    }
                                    className="smp-accent-soft rounded-lg p-1.5 transition hover:opacity-80"
                                    title={t.files.play}
                                  >
                                    <Play className="h-3.5 w-3.5 fill-current" />
                                  </button>
                                )}
                                <button
                                  onClick={() => {
                                    setRenameTarget(entry);
                                    setRenameValue(entry.name);
                                  }}
                                  className="rounded-lg p-1.5 smp-muted hover:bg-[var(--smp-hover)] hover:text-[var(--smp-text-strong)] transition"
                                  title={t.files.rename}
                                >
                                  <Pencil className="h-3.5 w-3.5" />
                                </button>
                                <button
                                  onClick={() => {
                                    setMoveTarget(entry);
                                    setMoveDest(localPath);
                                  }}
                                  className="rounded-lg p-1.5 smp-muted hover:bg-[var(--smp-hover)] hover:text-[var(--smp-text-strong)] transition"
                                  title={t.files.move}
                                >
                                  <FolderInput className="h-3.5 w-3.5" />
                                </button>
                                <button
                                  onClick={() => setDeleteConfirm({ kind: 'local', entry })}
                                  className="rounded-lg p-1.5 smp-muted hover:bg-red-500/15 hover:text-red-500 transition"
                                  title={t.files.deleteBtn}
                                >
                                  <Trash2 className="h-3.5 w-3.5" />
                                </button>
                              </div>
                            </td>
                          </tr>
                        );
                      })}
                    </tbody>
                  </table>
                </div>
              )}
            </>
          )}
        </div>
      )}

      {/* New Folder Modal */}
      {mkdirOpen && (
        <div
          role="dialog"
          aria-modal="true"
          aria-labelledby="smp-fm-mkdir-title"
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/65 p-4 backdrop-blur-sm"
          onClick={() => setMkdirOpen(false)}
        >
          <form
            onClick={(e) => e.stopPropagation()}
            onSubmit={handleCreateFolder}
            className="smp-surface w-full max-w-md rounded-2xl border p-5 shadow-2xl space-y-4"
          >
            <h3 id="smp-fm-mkdir-title" className="text-sm font-semibold smp-text-strong">
              {t.files.newFolderTitle}
            </h3>
            <input
              autoFocus
              required
              value={mkdirName}
              onChange={(e) => setMkdirName(e.target.value)}
              placeholder={t.files.newFolderPlaceholder}
              className="smp-input w-full rounded-xl border px-3.5 py-2 text-sm focus:outline-none"
            />
            <div className="flex justify-end gap-2">
              <button
                type="button"
                onClick={() => setMkdirOpen(false)}
                className="smp-btn-ghost rounded-xl border px-4 py-1.5 text-xs"
              >
                {t.files.cancel}
              </button>
              <button
                type="submit"
                disabled={actionBusy}
                className="smp-btn-primary rounded-xl px-4 py-1.5 text-xs font-semibold"
              >
                {t.files.create}
              </button>
            </div>
          </form>
        </div>
      )}

      {/* Rename Modal */}
      {renameTarget && (
        <div
          role="dialog"
          aria-modal="true"
          aria-labelledby="smp-fm-rename-title"
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/65 p-4 backdrop-blur-sm"
          onClick={() => setRenameTarget(null)}
        >
          <form
            onClick={(e) => e.stopPropagation()}
            onSubmit={handleRenameSubmit}
            className="smp-surface w-full max-w-md rounded-2xl border p-5 shadow-2xl space-y-4"
          >
            <h3 id="smp-fm-rename-title" className="text-sm font-semibold smp-text-strong">
              {t.files.renameTitle}
            </h3>
            <input
              autoFocus
              required
              value={renameValue}
              onChange={(e) => setRenameValue(e.target.value)}
              className="smp-input w-full rounded-xl border px-3.5 py-2 text-sm focus:outline-none"
            />
            <div className="flex justify-end gap-2">
              <button
                type="button"
                onClick={() => setRenameTarget(null)}
                className="smp-btn-ghost rounded-xl border px-4 py-1.5 text-xs"
              >
                {t.files.cancel}
              </button>
              <button
                type="submit"
                disabled={actionBusy}
                className="smp-btn-primary rounded-xl px-4 py-1.5 text-xs font-semibold"
              >
                {t.files.save}
              </button>
            </div>
          </form>
        </div>
      )}

      {/* Move Modal */}
      {moveTarget && (
        <div
          role="dialog"
          aria-modal="true"
          aria-labelledby="smp-fm-move-title"
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/65 p-4 backdrop-blur-sm"
          onClick={() => setMoveTarget(null)}
        >
          <form
            onClick={(e) => e.stopPropagation()}
            onSubmit={handleMoveSubmit}
            className="smp-surface w-full max-w-md rounded-2xl border p-5 shadow-2xl space-y-4"
          >
            <h3 id="smp-fm-move-title" className="text-sm font-semibold smp-text-strong">
              {t.files.moveTitle}: <span className="font-mono">{moveTarget.name}</span>
            </h3>
            <div className="space-y-2">
              <label className="block text-xs smp-muted">{t.files.moveTargetLabel}</label>
              <input
                value={moveDest}
                onChange={(e) => setMoveDest(e.target.value)}
                placeholder="Movies/Sci-Fi"
                className="smp-input w-full rounded-xl border px-3.5 py-2 font-mono text-xs focus:outline-none"
              />
              <div className="flex flex-wrap gap-1.5 pt-1">
                <button
                  type="button"
                  onClick={() => setMoveDest('')}
                  className="smp-btn-ghost rounded-full border px-2.5 py-1 text-[11px]"
                >
                  {t.files.moveRootOption}
                </button>
                {localSubfolders.map((dir) => (
                  <button
                    key={dir.rel_path}
                    type="button"
                    onClick={() => setMoveDest(dir.rel_path)}
                    className="smp-btn-ghost rounded-full border px-2.5 py-1 text-[11px]"
                  >
                    /{dir.rel_path}
                  </button>
                ))}
              </div>
            </div>
            <div className="flex justify-end gap-2">
              <button
                type="button"
                onClick={() => setMoveTarget(null)}
                className="smp-btn-ghost rounded-xl border px-4 py-1.5 text-xs"
              >
                {t.files.cancel}
              </button>
              <button
                type="submit"
                disabled={actionBusy}
                className="smp-btn-primary rounded-xl px-4 py-1.5 text-xs font-semibold"
              >
                {t.files.move}
              </button>
            </div>
          </form>
        </div>
      )}

      {/* Edit Server Metadata Modal */}
      {editItem && (
        <div
          role="dialog"
          aria-modal="true"
          aria-labelledby="smp-fm-edit-title"
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/65 p-4 backdrop-blur-sm"
          onClick={() => setEditItem(null)}
        >
          <form
            onClick={(e) => e.stopPropagation()}
            onSubmit={handleSaveMetadata}
            className="smp-surface w-full max-w-lg rounded-2xl border p-5 shadow-2xl space-y-4"
          >
            <h3 id="smp-fm-edit-title" className="text-sm font-semibold smp-text-strong">
              {t.files.editMetaTitle}
            </h3>
            <div className="space-y-3">
              <div>
                <label className="mb-1 block text-xs smp-muted">{t.files.metaTitleLabel}</label>
                <input
                  required
                  value={editTitle}
                  onChange={(e) => setEditTitle(e.target.value)}
                  className="smp-input w-full rounded-xl border px-3 py-2 text-sm focus:outline-none"
                />
              </div>
              <div>
                <label className="mb-1 block text-xs smp-muted">{t.files.metaYearLabel}</label>
                <input
                  type="number"
                  value={editYear}
                  onChange={(e) => setEditYear(e.target.value)}
                  className="smp-input w-36 rounded-xl border px-3 py-2 text-sm focus:outline-none"
                />
              </div>
              <div>
                <label className="mb-1 block text-xs smp-muted">{t.files.metaOverviewLabel}</label>
                <textarea
                  rows={4}
                  value={editOverview}
                  onChange={(e) => setEditOverview(e.target.value)}
                  className="smp-input w-full rounded-xl border px-3 py-2 text-xs focus:outline-none"
                />
              </div>
            </div>
            <div className="flex justify-end gap-2">
              <button
                type="button"
                onClick={() => setEditItem(null)}
                className="smp-btn-ghost rounded-xl border px-4 py-1.5 text-xs"
              >
                {t.files.cancel}
              </button>
              <button
                type="submit"
                disabled={actionBusy}
                className="smp-btn-primary rounded-xl px-4 py-1.5 text-xs font-semibold"
              >
                {t.files.save}
              </button>
            </div>
          </form>
        </div>
      )}

      {/* Explicit Double-Confirmation Permanent Delete Modal */}
      {deleteConfirm && (
        <div
          role="dialog"
          aria-modal="true"
          aria-labelledby="smp-fm-delete-title"
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/70 p-4 backdrop-blur-sm"
          onClick={() => !actionBusy && setDeleteConfirm(null)}
        >
          <div
            onClick={(e) => e.stopPropagation()}
            className="smp-surface w-full max-w-md rounded-2xl border border-red-500/35 p-6 shadow-2xl space-y-4"
          >
            <div className="flex items-center gap-2.5 text-red-500">
              <AlertTriangle className="h-5 w-5 shrink-0" aria-hidden="true" />
              <h3 id="smp-fm-delete-title" className="text-sm font-semibold">
                {t.files.confirmDeleteTitle}
              </h3>
            </div>
            <p className="text-xs leading-relaxed smp-muted">
              {deleteConfirm.kind === 'local'
                ? t.files.confirmDeleteLocalWarn(
                    deleteConfirm.entry.rel_path,
                    deleteConfirm.entry.is_dir,
                  )
                : t.files.confirmDeleteServerWarn(
                    deleteConfirm.item.title,
                    deleteConfirm.serverName,
                  )}
            </p>
            <div className="flex justify-end gap-2 pt-1">
              <button
                type="button"
                disabled={actionBusy}
                onClick={() => setDeleteConfirm(null)}
                className="smp-btn-ghost rounded-xl border px-4 py-2 text-xs"
              >
                {t.files.cancel}
              </button>
              <button
                type="button"
                disabled={actionBusy}
                onClick={() => void handleConfirmedDelete()}
                className="flex items-center gap-1.5 rounded-xl bg-red-600 px-4 py-2 text-xs font-semibold text-white hover:bg-red-500 disabled:opacity-50 transition"
              >
                {actionBusy && <Loader2 className="h-3.5 w-3.5 animate-spin" />}
                {t.files.confirmPermanentBtn}
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
};
