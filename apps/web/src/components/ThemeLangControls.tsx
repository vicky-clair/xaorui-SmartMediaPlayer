/**
 * 顶栏主题色板与中/英/日语言切换控件（6 色斜拼圆点胶囊 + 语言下拉框）。
 */
import React from 'react';
import { ChevronDown } from 'lucide-react';
import { THEMES, type ThemeId } from '../lib/theme';
import { LOCALE_OPTIONS, type Locale } from '../lib/i18n';

interface ThemeLangControlsProps {
  theme: ThemeId;
  onThemeChange: (id: ThemeId) => void;
  locale: Locale;
  onLocaleChange: (loc: Locale) => void;
}

export const ThemeLangControls: React.FC<ThemeLangControlsProps> = ({
  theme,
  onThemeChange,
  locale,
  onLocaleChange,
}) => {
  return (
    <div className="flex items-center gap-1.5 sm:gap-2 shrink-0">
      {/* 6-Color Diagonal Split Swatch Pill */}
      <div
        className="flex shrink-0 items-center gap-1 sm:gap-1.5 rounded-full border px-2 py-1 sm:px-2.5 sm:py-1.5"
        style={{
          backgroundColor: 'var(--smp-surface)',
          borderColor: 'var(--smp-border-strong)',
        }}
        role="radiogroup"
        aria-label="Theme"
      >
        {THEMES.map((t) => {
          const active = t.id === theme;
          return (
            <button
              key={t.id}
              type="button"
              role="radio"
              aria-checked={active}
              title={t.name[locale]}
              onClick={() => onThemeChange(t.id)}
              className={`relative h-4 w-4 sm:h-5 sm:w-5 shrink-0 rounded-full transition-transform duration-150 focus:outline-none ${
                active ? 'scale-110' : 'hover:scale-105 opacity-90 hover:opacity-100'
              }`}
              style={{
                background: `linear-gradient(135deg, ${t.bgSwatch} 50%, ${t.accentSwatch} 50%)`,
                boxShadow: active
                  ? `0 0 0 2px var(--smp-surface), 0 0 0 4px ${t.accentSwatch}`
                  : 'inset 0 0 0 1px rgba(128,128,128,0.35)',
              }}
            />
          );
        })}
      </div>

      {/* Trilingual Selector Dropdown */}
      <div className="relative shrink-0">
        <select
          value={locale}
          onChange={(e) => onLocaleChange(e.target.value as Locale)}
          aria-label="Language"
          className="appearance-none cursor-pointer whitespace-nowrap rounded-xl border py-1 sm:py-1.5 pl-2.5 sm:pl-3 pr-6 sm:pr-7 text-xs font-medium focus:outline-none transition"
          style={{
            backgroundColor: 'var(--smp-surface)',
            borderColor: 'var(--smp-border-strong)',
            color: 'var(--smp-text-strong)',
          }}
        >
          {LOCALE_OPTIONS.map((opt) => (
            <option
              key={opt.id}
              value={opt.id}
              style={{
                backgroundColor: 'var(--smp-surface)',
                color: 'var(--smp-text-strong)',
              }}
            >
              {opt.label}
            </option>
          ))}
        </select>
        <ChevronDown
          className="pointer-events-none absolute right-2 top-1/2 h-3.5 w-3.5 -translate-y-1/2"
          style={{ color: 'var(--smp-muted)' }}
        />
      </div>
    </div>
  );
};
