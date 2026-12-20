/**
 * 轻量级 WebVTT 字幕解析与时间偏移匹配工具：
 * 支持自动还原 ASS 残留的 \N/\n/\h 换行与空格、实时 ±0.25s 时间偏移同步，以及全量显示/精简行数双模式。
 */
export interface VttCue {
  start: number;
  end: number;
  text: string;
}

function parseTimestamp(raw: string): number {
  // W3C WebVTT 允许时间戳后使用空格或 Tab 分隔 cue settings（CQR-019）
  const cleaned = raw.trim().replace(',', '.').split(/\s+/)[0];
  const parts = cleaned.split(':').map(Number);
  if (parts.some((n) => Number.isNaN(n))) return 0;
  if (parts.length === 3) {
    return parts[0] * 3600 + parts[1] * 60 + parts[2];
  }
  if (parts.length === 2) {
    return parts[0] * 60 + parts[1];
  }
  return parts[0] || 0;
}

/**
 * Parses WebVTT (and gracefully handles SRT-style timestamps if encountered)
 * into clean text cues for precision rendering with real-time timing offset support.
 */
export function parseWebVtt(raw: string): VttCue[] {
  const normalized = raw.replace(/^\uFEFF/, '').replace(/\r\n/g, '\n').replace(/\r/g, '\n');
  const blocks = normalized.split(/\n{2,}/);
  const cues: VttCue[] = [];

  for (const block of blocks) {
    const lines = block
      .split('\n')
      .map((l) => l.trimEnd())
      .filter((l) => l.length > 0);
    if (lines.length === 0) continue;
    const headerUpper = lines[0].toUpperCase();
    if (
      headerUpper.startsWith('WEBVTT') ||
      headerUpper.startsWith('NOTE') ||
      headerUpper.startsWith('STYLE') ||
      headerUpper.startsWith('REGION')
    ) {
      continue;
    }

    const timeLineIdx = lines.findIndex((l) => l.includes('-->'));
    if (timeLineIdx === -1) continue;

    const [startRaw, endRaw] = lines[timeLineIdx].split('-->');
    if (!startRaw || !endRaw) continue;

    const start = parseTimestamp(startRaw);
    const end = parseTimestamp(endRaw);
    const textLines = lines.slice(timeLineIdx + 1);
    const cleanText = textLines
      .join('\n')
      // 还原 ASS 字幕转换残留的 \N / \n 硬换行与 \h 空格
      .replace(/\\N/g, '\n')
      .replace(/\\n/g, '\n')
      .replace(/\\h/g, ' ')
      .replace(/<[^>]+>/g, '')
      .replace(/\{\\[^}]+\}/g, '')
      .trim();

    if (cleanText) {
      cues.push({ start, end, text: cleanText });
    }
  }

  return cues;
}

export function activeCuesAt(
  cues: VttCue[],
  currentTime: number,
  offsetSecs: number,
  maxLines?: number,
): string[] {
  const t = currentTime - offsetSecs;
  const out: string[] = [];
  const seen = new Set<string>();
  for (const cue of cues) {
    if (t >= cue.start && t <= cue.end) {
      if (!seen.has(cue.text)) {
        seen.add(cue.text);
        out.push(cue.text);
      }
    }
  }
  if (maxLines && maxLines > 0 && out.length > maxLines) {
    return out.slice(-maxLines);
  }
  return out;
}

export function formatTime(secs: number): string {
  if (!Number.isFinite(secs) || secs < 0) return '0:00';
  const total = Math.floor(secs);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  if (h > 0) {
    return `${h}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
  }
  return `${m}:${String(s).padStart(2, '0')}`;
}
