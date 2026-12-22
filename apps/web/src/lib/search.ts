/**
 * 前端零硬件开销搜索辅助工具：
 * 1. 解析搜索正向词（自动跳过 -排除词 与 ext: 过滤器），提供纯 React 安全高亮切分（零 innerHTML）；
 * 2. 管理本地 localStorage 最近搜索历史（最多 10 条）；
 * 3. 提取文件所在父目录名称，支持一键定位所在文件夹；
 * 4. 切换 ext:xxx 格式快捷筛选标签。
 */

const SEARCH_HISTORY_KEY = 'smp_search_history_v1';
const MAX_HISTORY_ITEMS = 10;

export interface HighlightSegment {
  text: string;
  hit: boolean;
}

/** 提取用于前端高亮的正向搜索词（过滤掉 `-排除词` 与 `ext:` 语法）。 */
export function extractHighlightTerms(rawQuery: string): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const part of rawQuery.split(/\s+/)) {
    const t = part.trim();
    if (!t || t.startsWith('-') || t.toLowerCase().startsWith('ext:')) continue;
    const key = t.toLowerCase();
    if (!seen.has(key)) {
      seen.add(key);
      out.push(t);
    }
  }
  return out;
}

/** 将文本安全切分为高亮/普通片段数组（按长词优先匹配，大小写不敏感，零 XSS 风险）。 */
export function splitHighlightSegments(text: string, terms: string[]): HighlightSegment[] {
  if (!text || terms.length === 0) {
    return [{ text, hit: false }];
  }
  const cleanTerms = terms
    .map((t) => t.trim())
    .filter((t) => t.length > 0)
    .sort((a, b) => b.length - a.length);
  if (cleanTerms.length === 0) {
    return [{ text, hit: false }];
  }

  const escaped = cleanTerms.map((t) => t.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'));
  const re = new RegExp(`(${escaped.join('|')})`, 'gi');
  const segments: HighlightSegment[] = [];
  let lastIndex = 0;
  let match: RegExpExecArray | null;
  while ((match = re.exec(text)) !== null) {
    if (match.index > lastIndex) {
      segments.push({ text: text.slice(lastIndex, match.index), hit: false });
    }
    segments.push({ text: match[0], hit: true });
    lastIndex = match.index + match[0].length;
    if (match[0].length === 0) break;
  }
  if (lastIndex < text.length) {
    segments.push({ text: text.slice(lastIndex), hit: false });
  }
  return segments.length > 0 ? segments : [{ text, hit: false }];
}

/** 在搜索字符串中切换 `ext:<format>` 快捷筛选标签（已有则移除，无则替换其他 ext: 并附加）。 */
export function toggleExtFilterInQuery(rawQuery: string, ext: string | null): string {
  const tokens = rawQuery
    .split(/\s+/)
    .map((t) => t.trim())
    .filter(Boolean);
  const target = ext ? `ext:${ext.toLowerCase().replace(/^\./, '')}` : null;
  const hadTarget = target ? tokens.some((t) => t.toLowerCase() === target) : false;
  const withoutExt = tokens.filter((t) => !t.toLowerCase().startsWith('ext:'));
  if (!target || hadTarget) {
    return withoutExt.join(' ');
  }
  return [...withoutExt, target].join(' ');
}

/** 读取当前查询中生效的 `ext:` 扩展名（小写，不含点）。 */
export function activeExtFilterInQuery(rawQuery: string): string | null {
  for (const part of rawQuery.split(/\s+/)) {
    const lower = part.trim().toLowerCase();
    if (lower.startsWith('ext:') && lower.length > 4) {
      return lower.slice(4).replace(/^\./, '');
    }
  }
  return null;
}

/** 提取文件路径的父目录名（最后一级文件夹名）。 */
export function extractParentFolderName(filePath?: string | null): string | null {
  if (!filePath) return null;
  const normalized = filePath.replace(/\\/g, '/').replace(/\/+$/, '');
  const parts = normalized.split('/').filter(Boolean);
  if (parts.length < 2) return null;
  return parts[parts.length - 2];
}

/** 提取相对路径的父目录相对路径（供 WebDAV/Samba 一键跳到所在目录）。 */
export function extractParentRelPath(filePath?: string | null): string {
  if (!filePath) return '';
  const normalized = filePath.replace(/\\/g, '/').replace(/^\/+|\/+$/g, '');
  const idx = normalized.lastIndexOf('/');
  if (idx <= 0) return '';
  return normalized.slice(0, idx);
}

/** 将 UTF-8 字符串编码为无填充 URL-safe Base64（与后端 Samba/WebDAV encode_id 对齐）。 */
export function encodeBase64UrlUtf8(input: string): string {
  const clean = input.replace(/^\/+|\/+$/g, '');
  if (!clean) return 'root';
  const bytes = new TextEncoder().encode(clean);
  let binary = '';
  for (let i = 0; i < bytes.length; i += 1) {
    binary += String.fromCharCode(bytes[i]);
  }
  return btoa(binary).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/g, '');
}

export function loadSearchHistory(): string[] {
  try {
    const raw = localStorage.getItem(SEARCH_HISTORY_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed
      .filter((x): x is string => typeof x === 'string' && x.trim().length > 0)
      .slice(0, MAX_HISTORY_ITEMS);
  } catch {
    return [];
  }
}

export function saveSearchHistoryTerm(term: string): string[] {
  const clean = term.trim();
  if (!clean) return loadSearchHistory();
  const prev = loadSearchHistory().filter((x) => x.toLowerCase() !== clean.toLowerCase());
  const next = [clean, ...prev].slice(0, MAX_HISTORY_ITEMS);
  try {
    localStorage.setItem(SEARCH_HISTORY_KEY, JSON.stringify(next));
  } catch {
    // ignore storage quota error
  }
  return next;
}

export function removeSearchHistoryTerm(term: string): string[] {
  const next = loadSearchHistory().filter((x) => x !== term);
  try {
    localStorage.setItem(SEARCH_HISTORY_KEY, JSON.stringify(next));
  } catch {
    // ignore
  }
  return next;
}

export function clearSearchHistory(): string[] {
  try {
    localStorage.removeItem(SEARCH_HISTORY_KEY);
  } catch {
    // ignore
  }
  return [];
}
