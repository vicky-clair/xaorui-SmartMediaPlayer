import { describe, it, expect, beforeEach } from 'vitest';
import { applyTheme, loadSavedTheme, THEMES } from './theme';

describe('theme utilities', () => {
  beforeEach(() => {
    localStorage.clear();
    document.documentElement.removeAttribute('data-theme');
    document.documentElement.classList.remove('dark');
  });

  it('defaults to midnight when nothing or invalid value is stored', () => {
    expect(loadSavedTheme()).toBe('midnight');
    localStorage.setItem('smp_theme_v1', 'nonexistent');
    expect(loadSavedTheme()).toBe('midnight');
  });

  it('applies dark and light themes and persists choice to localStorage', () => {
    applyTheme('forest');
    expect(document.documentElement.getAttribute('data-theme')).toBe('forest');
    expect(document.documentElement.classList.contains('dark')).toBe(true);
    expect(loadSavedTheme()).toBe('forest');

    applyTheme('frost');
    expect(document.documentElement.getAttribute('data-theme')).toBe('frost');
    expect(document.documentElement.classList.contains('dark')).toBe(false);
    expect(loadSavedTheme()).toBe('frost');
  });

  it('defines 6 unique themes with trilingual labels', () => {
    expect(THEMES).toHaveLength(6);
    const ids = new Set(THEMES.map((t) => t.id));
    expect(ids.size).toBe(6);
    for (const t of THEMES) {
      expect(t.name.zh.length).toBeGreaterThan(0);
      expect(t.name.en.length).toBeGreaterThan(0);
      expect(t.name.ja.length).toBeGreaterThan(0);
    }
  });
});
