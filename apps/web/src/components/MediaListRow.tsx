/**
 * 媒体库「详细列表」视图行组件：
 * 左侧展示 16:9 缩略图/封面（含时长角标与续播进度条），右侧展示视频标题、时长、修改/添加时间、
 * 发行年份、评分、分辨率/编码/封装/文件大小标签、简介或路径，以及快捷播放/进入按钮。
 */
import React, { useState } from 'react';
import {
  Calendar,
  Clock,
  Film,
  Folder,
  FolderOpen,
  HardDrive,
  Play,
  Star,
  Tv,
} from 'lucide-react';
import type { MediaItem } from '../types';
import type { Messages } from '../lib/i18n';
import { api } from '../lib/api';
import { formatTime } from '../lib/vtt';
import { extractParentFolderName, splitHighlightSegments } from '../lib/search';

interface MediaListRowProps {
  item: MediaItem;
  serverName?: string;
  highlightTerms?: string[];
  t: Messages;
  onSelect: (item: MediaItem) => void;
  onQuickPlay?: (item: MediaItem) => void;
  onOpenFolder?: (item: MediaItem) => void;
}

function renderHighlighted(text: string, terms?: string[]) {
  if (!terms || terms.length === 0) return text;
  const segs = splitHighlightSegments(text, terms);
  if (segs.length === 1 && !segs[0].hit) return text;
  return segs.map((seg, i) =>
    seg.hit ? (
      <mark key={i} className="rounded bg-amber-400/25 px-0.5 text-inherit font-semibold">
        {seg.text}
      </mark>
    ) : (
      <React.Fragment key={i}>{seg.text}</React.Fragment>
    ),
  );
}

function formatDateTime(iso?: string | null): string | null {
  if (!iso) return null;
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return null;
  const yyyy = d.getFullYear();
  const mm = String(d.getMonth() + 1).padStart(2, '0');
  const dd = String(d.getDate()).padStart(2, '0');
  const hh = String(d.getHours()).padStart(2, '0');
  const mi = String(d.getMinutes()).padStart(2, '0');
  return `${yyyy}-${mm}-${dd} ${hh}:${mi}`;
}

function formatBytes(bytes?: number | null): string | null {
  if (!bytes || bytes <= 0) return null;
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  let val = bytes;
  let idx = 0;
  while (val >= 1024 && idx < units.length - 1) {
    val /= 1024;
    idx += 1;
  }
  return `${val >= 100 || idx === 0 ? val.toFixed(0) : val.toFixed(1)} ${units[idx]}`;
}

function formatResolution(height?: number): string | null {
  if (!height || height <= 0) return null;
  if (height >= 2000) return '4K';
  if (height >= 1400) return '1440p';
  if (height >= 1000) return '1080p';
  if (height >= 700) return '720p';
  return `${height}p`;
}

export const MediaListRow: React.FC<MediaListRowProps> = ({
  item,
  serverName,
  highlightTerms,
  t,
  onSelect,
  onQuickPlay,
  onOpenFolder,
}) => {
  const [imgFailed, setImgFailed] = useState(false);

  const isFolder = item.item_type === 'folder';
  const parentFolder = extractParentFolderName(item.file_path);
  const isContainer =
    isFolder || item.item_type === 'series' || item.item_type === 'season';

  const source = item.media_sources[0];
  const video = source?.video_streams[0];
  const durationSecs = item.runtime_secs ?? source?.duration_secs ?? null;
  const resTag = formatResolution(video?.height);
  const sizeTag = formatBytes(source?.size_bytes);
  const modifiedText = formatDateTime(item.date_modified);
  const addedText = formatDateTime(item.date_added);

  const progressPct =
    item.resume_position_secs && durationSecs && durationSecs > 0
      ? Math.min(100, Math.round((item.resume_position_secs / durationSecs) * 100))
      : 0;

  const imgKind = item.has_backdrop ? 'backdrop' : item.has_poster ? 'poster' : null;
  const epBadge =
    item.season_number != null && item.episode_number != null
      ? `S${String(item.season_number).padStart(2, '0')}E${String(item.episode_number).padStart(2, '0')}`
      : null;

  return (
    <div
      role="button"
      tabIndex={0}
      onClick={() => onSelect(item)}
      onKeyDown={(e) => {
        if (e.key === 'Enter' || e.key === ' ') {
          e.preventDefault();
          onSelect(item);
        }
      }}
      className="group smp-surface flex cursor-pointer items-center gap-3.5 sm:gap-4 rounded-2xl border p-2.5 sm:p-3 transition-all duration-150 hover:shadow-md focus:outline-none"
    >
      {/* 左侧 16:9 缩略图 */}
      <div className="smp-surface-2 relative aspect-video w-28 sm:w-44 shrink-0 overflow-hidden rounded-xl border">
        {imgKind && !imgFailed ? (
          <img
            src={api.imageUrl(item.server_id, item.external_id, imgKind)}
            alt={item.title}
            loading="lazy"
            onError={() => setImgFailed(true)}
            className="h-full w-full object-cover transition-transform duration-300 group-hover:scale-105"
          />
        ) : (
          <div className="flex h-full w-full flex-col items-center justify-center p-2 text-center">
            {isFolder ? (
              <Folder className="h-8 w-8 smp-accent-text" />
            ) : item.item_type === 'series' ||
              item.item_type === 'season' ||
              item.item_type === 'episode' ? (
              <Tv className="h-8 w-8 smp-subtle" />
            ) : (
              <Film className="h-8 w-8 smp-subtle" />
            )}
          </div>
        )}

        {/* 悬浮播放 / 打开遮罩 */}
        <div className="absolute inset-0 flex items-center justify-center bg-black/40 opacity-0 transition-opacity duration-150 group-hover:opacity-100">
          <div className="smp-btn-primary flex h-9 w-9 items-center justify-center rounded-full shadow-lg">
            {isContainer ? (
              <FolderOpen className="h-4 w-4" />
            ) : (
              <Play className="ml-0.5 h-4 w-4 fill-current" />
            )}
          </div>
        </div>

        {/* 右下角时长角标 */}
        {durationSecs != null && durationSecs > 0 && (
          <div className="absolute bottom-1.5 right-1.5 rounded bg-black/75 px-1.5 py-0.5 font-mono text-[10px] font-medium text-white backdrop-blur-sm">
            {formatTime(durationSecs)}
          </div>
        )}

        {/* 续播进度条 */}
        {progressPct > 0 && (
          <div className="absolute inset-x-0 bottom-0 h-1 bg-black/60">
            <div
              className="h-full"
              style={{ width: `${progressPct}%`, backgroundColor: 'var(--smp-accent)' }}
            />
          </div>
        )}
      </div>

      {/* 中间标题与详细元数据区 */}
      <div className="min-w-0 flex-1 space-y-1.5">
        <div className="flex flex-wrap items-center gap-2">
          <h3 className="smp-text-strong truncate text-sm sm:text-base font-semibold">
            {renderHighlighted(item.title, highlightTerms)}
          </h3>
          {epBadge && (
            <span className="smp-accent-soft shrink-0 rounded px-1.5 py-0.5 font-mono text-[10px] font-semibold">
              {epBadge}
            </span>
          )}
          {isFolder && (
            <span className="smp-surface-2 smp-muted shrink-0 rounded border px-1.5 py-0.5 text-[10px] font-medium">
              {t.library.folderTag}
            </span>
          )}
          <span className="smp-accent-soft shrink-0 rounded px-1.5 py-0.5 text-[10px] font-semibold">
            {serverName ? `${serverName} · ${item.server_type.toUpperCase()}` : item.server_type.toUpperCase()}
          </span>
        </div>

        {/* 时长 / 日期 / 年份 / 评分 / 编码参数 */}
        <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs smp-muted">
          {durationSecs != null && durationSecs > 0 && (
            <span className="inline-flex items-center gap-1 whitespace-nowrap">
              <Clock className="h-3.5 w-3.5 shrink-0 smp-accent-text" />
              {formatTime(durationSecs)}
            </span>
          )}

          {modifiedText ? (
            <span className="inline-flex items-center gap-1 whitespace-nowrap">
              <Calendar className="h-3.5 w-3.5 shrink-0 smp-subtle" />
              <span>
                {t.library.modifiedAt}: {modifiedText}
              </span>
            </span>
          ) : addedText ? (
            <span className="inline-flex items-center gap-1 whitespace-nowrap">
              <Calendar className="h-3.5 w-3.5 shrink-0 smp-subtle" />
              <span>
                {t.library.addedAt}: {addedText}
              </span>
            </span>
          ) : null}

          {item.year != null && (
            <span className="whitespace-nowrap font-medium">{item.year}</span>
          )}

          {item.rating != null && item.rating > 0 && (
            <span className="inline-flex items-center gap-0.5 whitespace-nowrap text-amber-500">
              <Star className="h-3.5 w-3.5 fill-current" />
              {item.rating.toFixed(1)}
            </span>
          )}

          {resTag && (
            <span className="smp-surface-2 rounded border px-1.5 py-0.5 text-[10px] font-semibold uppercase">
              {resTag}
              {video?.is_hdr ? ' HDR' : ''}
            </span>
          )}

          {video?.codec && (
            <span className="smp-surface-2 rounded border px-1.5 py-0.5 text-[10px] font-medium uppercase">
              {video.codec}
            </span>
          )}

          {source?.container && (
            <span className="smp-surface-2 rounded border px-1.5 py-0.5 text-[10px] font-medium uppercase">
              {source.container}
            </span>
          )}

          {sizeTag && (
            <span className="inline-flex items-center gap-1 whitespace-nowrap text-[11px] smp-subtle">
              <HardDrive className="h-3 w-3 shrink-0" />
              {sizeTag}
            </span>
          )}
        </div>

        {/* 剧集名 / 简介 / 路径摘要 */}
        {(item.series_name || item.overview || item.file_path) && (
          <p className="line-clamp-2 text-xs smp-subtle">
            {item.series_name ? `${item.series_name} · ` : ''}
            {renderHighlighted(item.overview || item.file_path || '', highlightTerms)}
          </p>
        )}
      </div>

      {/* 右侧快捷操作按钮（不折行不挤压） */}
      <div className="hidden shrink-0 sm:flex items-center gap-2">
        {onOpenFolder && !isFolder && parentFolder && (
          <button
            type="button"
            onClick={(e) => {
              e.stopPropagation();
              onOpenFolder(item);
            }}
            className="smp-btn-ghost inline-flex shrink-0 items-center gap-1 whitespace-nowrap rounded-xl border px-2.5 py-2 text-xs font-medium transition hover:opacity-100"
            title={item.file_path ?? parentFolder}
          >
            <FolderOpen className="h-3.5 w-3.5 shrink-0 smp-accent-text" />
            <span>{t.library.openFolder}</span>
          </button>
        )}
        <button
          type="button"
          onClick={(e) => {
            e.stopPropagation();
            if (isContainer || !onQuickPlay) {
              onSelect(item);
            } else {
              onQuickPlay(item);
            }
          }}
          className="smp-btn-primary inline-flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-xl px-3.5 py-2 text-xs font-semibold shadow-sm transition hover:opacity-90"
        >
          {isContainer ? (
            <>
              <FolderOpen className="h-3.5 w-3.5 shrink-0" />
              <span>{t.library.openFolder}</span>
            </>
          ) : (
            <>
              <Play className="h-3.5 w-3.5 shrink-0 fill-current" />
              <span>{t.library.playNow}</span>
            </>
          )}
        </button>
      </div>
    </div>
  );
};
