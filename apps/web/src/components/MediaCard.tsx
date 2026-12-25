/**
 * 海报网格媒体卡片组件：展示封面图、评分角标、续播进度条、搜索词高亮、一键打开所在目录与所属服务器标识。
 */
import React, { useState } from 'react';
import { Film, Folder, FolderOpen, Play, Star, Tv } from 'lucide-react';
import type { MediaItem } from '../types';
import { api } from '../lib/api';
import { formatTime } from '../lib/vtt';
import { extractParentFolderName, splitHighlightSegments } from '../lib/search';

interface MediaCardProps {
  item: MediaItem;
  serverName?: string;
  showPathHint?: boolean;
  highlightTerms?: string[];
  onSelect: (item: MediaItem) => void;
  onOpenFolder?: (item: MediaItem) => void;
}

function renderHighlighted(text: string, terms?: string[]) {
  if (!terms || terms.length === 0) return text;
  const segs = splitHighlightSegments(text, terms);
  if (segs.length === 1 && !segs[0].hit) return text;
  return segs.map((seg, i) =>
    seg.hit ? (
      <mark
        key={i}
        className="rounded bg-amber-400/25 px-0.5 text-inherit font-semibold"
      >
        {seg.text}
      </mark>
    ) : (
      <React.Fragment key={i}>{seg.text}</React.Fragment>
    ),
  );
}

export const MediaCard: React.FC<MediaCardProps> = ({
  item,
  serverName,
  showPathHint,
  highlightTerms,
  onSelect,
  onOpenFolder,
}) => {
  const [imgFailed, setImgFailed] = useState(false);

  const isFolder = item.item_type === 'folder';
  const parentFolder = extractParentFolderName(item.file_path);
  const durationSecs = item.runtime_secs ?? item.media_sources[0]?.duration_secs ?? null;
  const progressPct =
    item.resume_position_secs && durationSecs && durationSecs > 0
      ? Math.min(100, Math.round((item.resume_position_secs / durationSecs) * 100))
      : 0;

  return (
    <div className="group flex flex-col text-left">
      <button
        type="button"
        onClick={() => onSelect(item)}
        className="flex flex-col text-left rounded-xl"
      >
        <div className="smp-surface relative aspect-[2/3] w-full overflow-hidden rounded-xl border shadow-md transition-all duration-200 group-hover:-translate-y-1">
          {item.has_poster && !imgFailed ? (
            <img
              src={api.imageUrl(item.server_id, item.external_id, 'poster')}
              alt={item.title}
              loading="lazy"
              onError={() => setImgFailed(true)}
              className="h-full w-full object-cover transition-transform duration-300 group-hover:scale-105"
            />
          ) : (
            <div className="flex h-full w-full flex-col items-center justify-center p-4 text-center">
              {isFolder ? (
                <Folder className="mb-2 h-10 w-10 smp-accent-text" />
              ) : item.item_type === 'series' || item.item_type === 'episode' ? (
                <Tv className="mb-2 h-9 w-9 smp-subtle" />
              ) : (
                <Film className="mb-2 h-9 w-9 smp-subtle" />
              )}
              <span className="line-clamp-3 text-xs font-medium smp-muted">
                {renderHighlighted(item.title, highlightTerms)}
              </span>
            </div>
          )}

          <div className="absolute inset-0 flex items-center justify-center bg-black/45 opacity-0 transition-opacity duration-200 group-hover:opacity-100">
            <div className="smp-btn-primary flex h-12 w-12 items-center justify-center rounded-full shadow-xl">
              {isFolder ? (
                <FolderOpen className="h-5 w-5" />
              ) : (
                <Play className="h-5 w-5 ml-0.5 fill-current" />
              )}
            </div>
          </div>

          {durationSecs != null && durationSecs > 0 && (
            <div className="smp-tabular absolute bottom-2 right-2 rounded bg-black/75 px-1.5 py-0.5 font-mono text-[10px] font-medium text-white backdrop-blur-sm">
              {formatTime(durationSecs)}
            </div>
          )}

          {item.rating != null && item.rating > 0 && (
            <div className="smp-tabular absolute right-2 top-2 flex items-center gap-1 rounded-md bg-black/70 px-1.5 py-0.5 text-[11px] font-medium text-amber-300 backdrop-blur-sm">
              <Star className="h-3 w-3 fill-current" aria-hidden="true" />
              {item.rating.toFixed(1)}
            </div>
          )}

          {progressPct > 0 && (
            <div className="absolute inset-x-0 bottom-0 h-1 bg-black/60">
              <div
                className="h-full"
                style={{ width: `${progressPct}%`, backgroundColor: 'var(--smp-accent)' }}
              />
            </div>
          )}
        </div>

        <div className="mt-2 px-0.5">
          <div className="smp-text-strong truncate text-sm font-medium transition" title={item.title}>
            {renderHighlighted(item.title, highlightTerms)}
          </div>
        </div>
      </button>

      <div className="px-0.5">
        {showPathHint && parentFolder && (
          onOpenFolder && !isFolder ? (
            <button
              type="button"
              onClick={() => onOpenFolder(item)}
              className="mt-0.5 flex max-w-full items-center gap-1 truncate text-[11px] smp-accent-text hover:underline"
              title={item.file_path ?? parentFolder}
            >
              <FolderOpen className="h-3 w-3 shrink-0" />
              <span className="truncate">{renderHighlighted(parentFolder, highlightTerms)}</span>
            </button>
          ) : (
            <div
              className="mt-0.5 flex items-center gap-1 truncate text-[11px] smp-subtle"
              title={item.file_path ?? undefined}
            >
              <Folder className="h-3 w-3 shrink-0" />
              <span className="truncate">{renderHighlighted(parentFolder, highlightTerms)}</span>
            </div>
          )
        )}
        <div className="mt-0.5 flex items-center gap-2 text-xs smp-muted">
          {item.year && <span className="shrink-0">{item.year}</span>}
          {item.series_name && <span className="truncate">{item.series_name}</span>}
          <span className="ml-auto truncate text-[10px] smp-subtle">
            {serverName || item.server_type.toUpperCase()}
          </span>
        </div>
      </div>
    </div>
  );
};
