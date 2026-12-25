/**
 * 首页沉浸式宽幅轮播组件：支持媒体库精选、继续观看、影院工坊片源与本地目录快捷入口，
 * 内置自动轮播、悬停暂停、触摸滑动与多主题高对比度渐变遮罩。
 */
import React, { useEffect, useMemo, useRef, useState } from 'react';
import {
  ChevronLeft,
  ChevronRight,
  Clock,
  Film,
  FolderKanban,
  Info,
  Pause,
  Play,
  Server,
  Sparkles,
  Star,
} from 'lucide-react';
import type { FframesClipInfo, MediaItem } from '../types';
import type { Messages } from '../lib/i18n';
import { api } from '../lib/api';
import { formatTime } from '../lib/vtt';

interface HomeHeroCarouselProps {
  hasServers: boolean;
  resumeItems: MediaItem[];
  latestItems: MediaItem[];
  studioClips: FframesClipInfo[];
  t: Messages;
  onSelectMedia: (item: MediaItem) => void;
  onQuickPlayMedia: (item: MediaItem) => void;
  onPlayStudioClip: (clip: FframesClipInfo) => void;
  onGoServers: () => void;
  onGoFiles: () => void;
  onGoStudio: () => void;
}

interface HeroSlide {
  id: string;
  badge: string;
  title: string;
  description: string;
  imageUrl?: string | null;
  accentGradient: string;
  meta: { year?: number | null; rating?: number | null; duration?: number | null; tag?: string };
  primaryLabel: string;
  primaryIcon: 'play' | 'server' | 'files';
  onPrimary: () => void;
  secondaryLabel?: string;
  onSecondary?: () => void;
}

export const HomeHeroCarousel: React.FC<HomeHeroCarouselProps> = ({
  hasServers,
  resumeItems,
  latestItems,
  studioClips,
  t,
  onSelectMedia,
  onQuickPlayMedia,
  onPlayStudioClip,
  onGoServers,
  onGoFiles,
  onGoStudio,
}) => {
  const [activeIdx, setActiveIdx] = useState(0);
  const [hoverPaused, setHoverPaused] = useState(false);
  const [focusPaused, setFocusPaused] = useState(false);
  const [userPaused, setUserPaused] = useState(false);
  const [reducedMotion, setReducedMotion] = useState(false);
  const [failedImages, setFailedImages] = useState<Record<string, boolean>>({});
  const touchStartX = useRef<number | null>(null);

  useEffect(() => {
    if (typeof window === 'undefined' || !window.matchMedia) return;
    const mq = window.matchMedia('(prefers-reduced-motion: reduce)');
    const sync = () => setReducedMotion(mq.matches);
    sync();
    mq.addEventListener?.('change', sync);
    return () => mq.removeEventListener?.('change', sync);
  }, []);

  const slides: HeroSlide[] = useMemo(() => {
    const out: HeroSlide[] = [];

    if (hasServers) {
      const seen = new Set<string>();
      const candidates = [...resumeItems, ...latestItems].filter((it) => {
        const key = `${it.server_id}:${it.external_id}`;
        if (seen.has(key)) return false;
        seen.add(key);
        return true;
      });

      // Prefer items that have backdrop/poster art first
      const sorted = [...candidates].sort((a, b) => {
        const score = (x: MediaItem) => (x.has_backdrop ? 2 : 0) + (x.has_poster ? 1 : 0);
        return score(b) - score(a);
      });

      for (const item of sorted.slice(0, 5)) {
        const isResume = Boolean(item.resume_position_secs && item.resume_position_secs > 5);
        const imgUrl = item.has_backdrop
          ? api.imageUrl(item.server_id, item.external_id, 'backdrop')
          : item.has_poster
            ? api.imageUrl(item.server_id, item.external_id, 'poster')
            : null;
        out.push({
          id: `media-${item.server_id}-${item.external_id}`,
          badge: isResume ? t.carousel.resumeBadge : t.carousel.featuredBadge,
          title: item.series_name ? `${item.series_name} · ${item.title}` : item.title,
          description: item.overview || t.home.welcomeDesc,
          imageUrl: imgUrl,
          accentGradient: 'from-[#0d1b36] via-[#13203d] to-[#080d18]',
          meta: {
            year: item.year,
            rating: item.rating,
            duration: item.runtime_secs,
            tag: item.server_type.toUpperCase(),
          },
          primaryLabel: t.carousel.playNow,
          primaryIcon: 'play',
          onPrimary: () => onQuickPlayMedia(item),
          secondaryLabel: t.carousel.viewDetails,
          onSecondary: () => onSelectMedia(item),
        });
      }
    }

    // Add rendered fframes cinema studio clips (gorgeous 1080p posters!)
    for (const clip of studioClips.slice(0, hasServers ? 1 : 2)) {
      out.push({
        id: `studio-${clip.filename}`,
        badge: t.carousel.studioBadge,
        title: clip.title,
        description: clip.subtitle,
        imageUrl: clip.poster_url,
        accentGradient:
          clip.preset === 'av-sync'
            ? 'from-[#1f1633] via-[#15182d] to-[#080b14]'
            : 'from-[#0b1f33] via-[#11192e] to-[#070a12]',
        meta: {
          duration: clip.duration_secs,
          tag: clip.preset === 'av-sync' ? t.studio.syncTag : t.studio.introTag,
        },
        primaryLabel: t.carousel.playNow,
        primaryIcon: 'play',
        onPrimary: () => onPlayStudioClip(clip),
        secondaryLabel: t.home.openStudio,
        onSecondary: onGoStudio,
      });
    }

    // Add local mounted media slide if not already full
    if (!hasServers || out.length < 2) {
      out.unshift({
        id: 'welcome-hero',
        badge: 'SmartMediaPlayer',
        title: t.home.welcomeTitle,
        description: t.home.welcomeDesc,
        imageUrl: null,
        accentGradient: 'from-[#0c2340] via-[#172554] to-[#090d1a]',
        meta: { tag: 'Emby · Jellyfin · Plex' },
        primaryLabel: t.home.connectServer,
        primaryIcon: 'server',
        onPrimary: onGoServers,
        secondaryLabel: t.carousel.openFiles,
        onSecondary: onGoFiles,
      });

      out.push({
        id: 'local-files-hero',
        badge: t.carousel.localBadge,
        title: t.carousel.localSlideTitle,
        description: t.carousel.localSlideDesc,
        imageUrl: null,
        accentGradient: 'from-[#0f2c24] via-[#0e2229] to-[#080d14]',
        meta: { tag: 'HTTP 206 · Direct Play' },
        primaryLabel: t.carousel.openFiles,
        primaryIcon: 'files',
        onPrimary: onGoFiles,
        secondaryLabel: t.home.openStudio,
        onSecondary: onGoStudio,
      });
    }

    return out;
  }, [
    hasServers,
    latestItems,
    onGoFiles,
    onGoServers,
    onGoStudio,
    onPlayStudioClip,
    onQuickPlayMedia,
    onSelectMedia,
    resumeItems,
    studioClips,
    t,
  ]);

  const count = slides.length;
  const safeIdx = count > 0 ? activeIdx % count : 0;
  const effectivePaused = hoverPaused || focusPaused || userPaused || reducedMotion;

  useEffect(() => {
    if (count <= 1 || effectivePaused) return;
    const timer = window.setInterval(() => {
      setActiveIdx((prev) => (prev + 1) % count);
    }, 6500);
    return () => window.clearInterval(timer);
  }, [count, effectivePaused]);

  if (count === 0) return null;
  const slide = slides[safeIdx];

  const goPrev = () => setActiveIdx((prev) => (prev - 1 + count) % count);
  const goNext = () => setActiveIdx((prev) => (prev + 1) % count);

  return (
    <section
      aria-roledescription="carousel"
      onMouseEnter={() => setHoverPaused(true)}
      onMouseLeave={() => setHoverPaused(false)}
      onFocusCapture={() => setFocusPaused(true)}
      onBlurCapture={(e) => {
        if (!e.currentTarget.contains(e.relatedTarget as Node | null)) {
          setFocusPaused(false);
        }
      }}
      onTouchStart={(e) => {
        touchStartX.current = e.touches[0]?.clientX ?? null;
      }}
      onTouchEnd={(e) => {
        if (touchStartX.current == null) return;
        const dx = (e.changedTouches[0]?.clientX ?? 0) - touchStartX.current;
        if (Math.abs(dx) > 45) {
          if (dx > 0) goPrev();
          else goNext();
        }
        touchStartX.current = null;
      }}
      className="group relative overflow-hidden rounded-2xl sm:rounded-3xl border shadow-2xl select-none"
      style={{ borderColor: 'var(--smp-border-strong)' }}
    >
      {/* Responsive Cinematic Height across Mobile -> 4K */}
      <div className="relative min-h-[260px] sm:min-h-[340px] md:min-h-[400px] lg:min-h-[440px] xl:min-h-[480px] w-full overflow-hidden bg-slate-950">
        {/* Slides Crossfade Background Layer */}
        {slides.map((s, idx) => {
          const isActive = idx === safeIdx;
          const showImg = Boolean(s.imageUrl) && !failedImages[s.id];
          return (
            <div
              key={s.id}
              aria-hidden={!isActive}
              className={`absolute inset-0 transition-opacity duration-700 ease-out ${
                isActive ? 'opacity-100' : 'opacity-0 pointer-events-none'
              }`}
            >
              {showImg ? (
                <img
                  src={s.imageUrl!}
                  alt=""
                  onError={() =>
                    setFailedImages((prev) => ({
                      ...prev,
                      [s.id]: true,
                    }))
                  }
                  className={`h-full w-full object-cover transition-transform duration-[6500ms] ease-out ${
                    isActive && !reducedMotion ? 'scale-105' : 'scale-100'
                  }`}
                />
              ) : (
                <div
                  className={`h-full w-full bg-gradient-to-br ${s.accentGradient} relative overflow-hidden`}
                >
                  {/* Subtle decorative ambient cinema glow */}
                  <div
                    className="absolute -right-20 -top-24 h-80 w-80 rounded-full opacity-25 blur-3xl"
                    style={{ backgroundColor: 'var(--smp-accent)' }}
                  />
                  <div className="absolute -bottom-24 left-1/3 h-64 w-64 rounded-full bg-indigo-500/20 blur-3xl" />
                  <div className="absolute right-10 top-1/2 hidden -translate-y-1/2 opacity-[0.07] md:block">
                    <Film className="h-56 w-56 text-white" />
                  </div>
                </div>
              )}
            </div>
          );
        })}

        {/* Multi-directional dark scrim guarantees crisp white text in ALL 6 themes */}
        <div className="absolute inset-0 bg-gradient-to-t from-black/90 via-black/45 to-black/15" />
        <div className="absolute inset-0 bg-gradient-to-r from-black/80 via-black/40 to-transparent" />

        {/* Foreground Content */}
        <div className="relative z-10 flex h-full min-h-[260px] sm:min-h-[340px] md:min-h-[400px] lg:min-h-[440px] xl:min-h-[480px] flex-col justify-end p-5 sm:p-8 md:p-10 lg:p-12">
          <div className="max-w-2xl space-y-3 sm:space-y-4">
            {/* Badge + Meta Row */}
            <div className="flex flex-wrap items-center gap-2 text-xs">
              <span
                className="inline-flex items-center gap-1.5 whitespace-nowrap rounded-full px-3 py-1 text-[11px] font-semibold shadow-sm"
                style={{
                  backgroundColor: 'var(--smp-accent)',
                  color: 'var(--smp-accent-fg)',
                }}
              >
                <Sparkles className="h-3 w-3 shrink-0" />
                {slide.badge}
              </span>
              {slide.meta.tag && (
                <span className="whitespace-nowrap rounded-full border border-white/20 bg-black/45 px-2.5 py-0.5 text-[11px] font-medium text-slate-200 backdrop-blur-md">
                  {slide.meta.tag}
                </span>
              )}
              {slide.meta.year && (
                <span className="whitespace-nowrap text-slate-300">{slide.meta.year}</span>
              )}
              {slide.meta.rating != null && slide.meta.rating > 0 && (
                <span className="inline-flex items-center gap-1 whitespace-nowrap text-amber-300 font-medium">
                  <Star className="h-3.5 w-3.5 fill-current" />
                  {slide.meta.rating.toFixed(1)}
                </span>
              )}
              {slide.meta.duration != null && slide.meta.duration > 0 && (
                <span className="inline-flex items-center gap-1 whitespace-nowrap text-slate-300">
                  <Clock className="h-3.5 w-3.5" />
                  {formatTime(slide.meta.duration)}
                </span>
              )}
            </div>

            {/* Title */}
            <h1 className="text-xl font-bold tracking-tight text-white sm:text-3xl md:text-4xl line-clamp-2 drop-shadow">
              {slide.title}
            </h1>

            {/* Description */}
            <p className="max-w-xl text-xs leading-relaxed text-slate-200/90 sm:text-sm line-clamp-2 sm:line-clamp-3">
              {slide.description}
            </p>

            {/* Action Buttons (never wrap or squish!) */}
            <div className="flex flex-wrap items-center gap-2.5 pt-1 sm:pt-2">
              <button
                type="button"
                onClick={slide.onPrimary}
                className="smp-btn-primary inline-flex shrink-0 items-center gap-2 whitespace-nowrap rounded-xl px-5 py-2.5 text-xs font-semibold shadow-lg transition hover:brightness-110 sm:px-6 sm:py-3 sm:text-sm"
              >
                {slide.primaryIcon === 'play' ? (
                  <Play className="h-4 w-4 shrink-0 fill-current" />
                ) : slide.primaryIcon === 'server' ? (
                  <Server className="h-4 w-4 shrink-0" />
                ) : (
                  <FolderKanban className="h-4 w-4 shrink-0" />
                )}
                <span>{slide.primaryLabel}</span>
              </button>

              {slide.secondaryLabel && slide.onSecondary && (
                <button
                  type="button"
                  onClick={slide.onSecondary}
                  className="inline-flex shrink-0 items-center gap-2 whitespace-nowrap rounded-xl border border-white/25 bg-white/12 px-4 py-2.5 text-xs font-medium text-white backdrop-blur-md transition hover:bg-white/20 sm:px-5 sm:py-3 sm:text-sm"
                >
                  <Info className="h-4 w-4 shrink-0" />
                  <span>{slide.secondaryLabel}</span>
                </button>
              )}
            </div>
          </div>

          {/* Slide Indicators + Pause/Play Control */}
          {count > 1 && (
            <div className="mt-5 flex items-center justify-between gap-3 sm:mt-0 sm:absolute sm:bottom-5 sm:right-8">
              <div className="flex items-center gap-0.5">
                {slides.map((s, idx) => (
                  <button
                    key={s.id}
                    type="button"
                    aria-label={`Slide ${idx + 1}`}
                    aria-current={idx === safeIdx ? 'true' : undefined}
                    onClick={() => setActiveIdx(idx)}
                    className="flex items-center justify-center px-1 py-2.5"
                  >
                    <span
                      aria-hidden="true"
                      className={`block h-1.5 rounded-full transition-all duration-300 ${
                        idx === safeIdx ? 'w-7' : 'w-2 bg-white/40 hover:bg-white/75'
                      }`}
                      style={
                        idx === safeIdx ? { backgroundColor: 'var(--smp-accent)' } : undefined
                      }
                    />
                  </button>
                ))}
              </div>
              <button
                type="button"
                onClick={() => setUserPaused((v) => !v)}
                aria-pressed={userPaused}
                aria-label={userPaused ? 'Resume slideshow' : 'Pause slideshow'}
                title={userPaused ? 'Resume slideshow' : 'Pause slideshow'}
                className="flex h-7 w-7 items-center justify-center rounded-full border border-white/20 bg-black/45 text-white/85 backdrop-blur-md transition hover:bg-black/75 hover:text-white"
              >
                {userPaused || reducedMotion ? (
                  <Play className="h-3 w-3 ml-0.5 fill-current" aria-hidden="true" />
                ) : (
                  <Pause className="h-3 w-3 fill-current" aria-hidden="true" />
                )}
              </button>
              <span className="smp-tabular font-mono text-[11px] text-white/70">
                {safeIdx + 1} / {count}
              </span>
            </div>
          )}
        </div>

        {/* Prev / Next Floating Controls (reachable via hover, keyboard focus, or touch) */}
        {count > 1 && (
          <>
            <button
              type="button"
              onClick={goPrev}
              aria-label={t.carousel.prevSlide}
              className="absolute left-3 top-1/2 z-20 hidden h-10 w-10 -translate-y-1/2 items-center justify-center rounded-full border border-white/15 bg-black/45 text-white backdrop-blur-md opacity-0 transition group-hover:opacity-100 focus-visible:opacity-100 hover:bg-black/75 sm:flex"
            >
              <ChevronLeft className="h-5 w-5" aria-hidden="true" />
            </button>
            <button
              type="button"
              onClick={goNext}
              aria-label={t.carousel.nextSlide}
              className="absolute right-3 top-1/2 z-20 hidden h-10 w-10 -translate-y-1/2 items-center justify-center rounded-full border border-white/15 bg-black/45 text-white backdrop-blur-md opacity-0 transition group-hover:opacity-100 focus-visible:opacity-100 hover:bg-black/75 sm:flex"
            >
              <ChevronRight className="h-5 w-5" aria-hidden="true" />
            </button>
          </>
        )}
      </div>
    </section>
  );
};
