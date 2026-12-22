import { describe, it, expect, beforeEach } from 'vitest';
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
  splitHighlightSegments,
  toggleExtFilterInQuery,
} from './search';

describe('search utilities', () => {
  beforeEach(() => {
    localStorage.clear();
  });

  it('extracts positive highlight terms while ignoring exclusions and ext filters', () => {
    expect(extractHighlightTerms('1982 荣耀 -预告 ext:mkv 荣耀')).toEqual(['1982', '荣耀']);
  });

  it('splits text into highlighted segments safely (case-insensitive, regex-escaped)', () => {
    const segs = splitHighlightSegments('Movie [2025] 荣耀版.mkv', ['[2025]', '荣耀']);
    expect(segs).toEqual([
      { text: 'Movie ', hit: false },
      { text: '[2025]', hit: true },
      { text: ' ', hit: false },
      { text: '荣耀', hit: true },
      { text: '版.mkv', hit: false },
    ]);
  });

  it('toggles and reads ext: filters cleanly', () => {
    expect(toggleExtFilterInQuery('荣耀', 'mkv')).toBe('荣耀 ext:mkv');
    expect(activeExtFilterInQuery('荣耀 ext:MKV')).toBe('mkv');
    expect(toggleExtFilterInQuery('荣耀 ext:mkv', 'mp4')).toBe('荣耀 ext:mp4');
    expect(toggleExtFilterInQuery('荣耀 ext:mp4', 'mp4')).toBe('荣耀');
  });

  it('extracts parent folder name and base64url parent path for SMB/WebDAV', () => {
    expect(extractParentFolderName('/media/1982荣耀/ep01.mp4')).toBe('1982荣耀');
    expect(extractParentFolderName('D:\\Videos\\SciFi\\clip.mkv')).toBe('SciFi');
    expect(extractParentFolderName('clip.mp4')).toBeNull();
    expect(extractParentRelPath('/Movies/2025/clip.mp4')).toBe('Movies/2025');
    expect(extractParentRelPath('/clip.mp4')).toBe('');
    expect(encodeBase64UrlUtf8('')).toBe('root');
    expect(encodeBase64UrlUtf8('Movies/2025')).toBe('TW92aWVzLzIwMjU');
  });

  it('persists, deduplicates, caps, removes, and clears search history', () => {
    for (let i = 1; i <= 12; i += 1) {
      saveSearchHistoryTerm(`term-${i}`);
    }
    const list = loadSearchHistory();
    expect(list).toHaveLength(10);
    expect(list[0]).toBe('term-12');

    // Re-saving moves to top without duplicating
    const dedup = saveSearchHistoryTerm('term-5');
    expect(dedup[0]).toBe('term-5');
    expect(dedup.filter((x) => x === 'term-5')).toHaveLength(1);

    const removed = removeSearchHistoryTerm('term-5');
    expect(removed).not.toContain('term-5');

    expect(clearSearchHistory()).toEqual([]);
    expect(loadSearchHistory()).toEqual([]);
  });
});
