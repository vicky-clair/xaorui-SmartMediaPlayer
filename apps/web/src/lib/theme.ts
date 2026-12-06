/**
 * 6 套全局背景配色主题定义与本地持久化（含暗色与浅色高对比度方案）。
 */
export type ThemeId =
  | 'midnight'
  | 'oled'
  | 'forest'
  | 'violet'
  | 'frost'
  | 'warm';

export interface ThemeDef {
  id: ThemeId;
  name: { zh: string; en: string; ja: string };
  isLight: boolean;
  bgSwatch: string;
  accentSwatch: string;
}

export const THEMES: ThemeDef[] = [
  {
    id: 'midnight',
    name: { zh: '午夜影院', en: 'Midnight Cyan', ja: 'ミッドナイト' },
    isLight: false,
    bgSwatch: '#090B10',
    accentSwatch: '#38BDF8',
  },
  {
    id: 'oled',
    name: { zh: '纯粹黑夜', en: 'OLED Blue', ja: 'ピュアブラック' },
    isLight: false,
    bgSwatch: '#000000',
    accentSwatch: '#60A5FA',
  },
  {
    id: 'forest',
    name: { zh: '深林翡翠', en: 'Forest Emerald', ja: 'フォレスト' },
    isLight: false,
    bgSwatch: '#071410',
    accentSwatch: '#34D399',
  },
  {
    id: 'violet',
    name: { zh: '暮色紫绒', en: 'Velvet Violet', ja: 'バイオレット' },
    isLight: false,
    bgSwatch: '#0E0B1A',
    accentSwatch: '#A78BFA',
  },
  {
    id: 'frost',
    name: { zh: '晴空霜白', en: 'Frost Daylight', ja: 'フロストライト' },
    isLight: true,
    bgSwatch: '#F1F5F9',
    accentSwatch: '#0284C7',
  },
  {
    id: 'warm',
    name: { zh: '暖纸焦糖', en: 'Warm Paper', ja: 'ウォームペーパー' },
    isLight: true,
    bgSwatch: '#F5EFE4',
    accentSwatch: '#B45309',
  },
];

const THEME_STORAGE_KEY = 'smp_theme_v1';

export function loadSavedTheme(): ThemeId {
  try {
    const saved = localStorage.getItem(THEME_STORAGE_KEY) as ThemeId | null;
    if (saved && THEMES.some((t) => t.id === saved)) return saved;
  } catch {
    // ignore
  }
  return 'midnight';
}

export function applyTheme(id: ThemeId): void {
  const def = THEMES.find((t) => t.id === id) ?? THEMES[0];
  document.documentElement.setAttribute('data-theme', def.id);
  document.documentElement.classList.toggle('dark', !def.isLight);
  try {
    localStorage.setItem(THEME_STORAGE_KEY, def.id);
  } catch {
    // ignore
  }
}
