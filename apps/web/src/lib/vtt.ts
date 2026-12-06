/**
 * 轻量级 WebVTT 字幕解析与时间偏移匹配工具（支持实时 ±0.25s 同步微调）。
 */
export interface VttCue {
  start: number;
  end: number;
  text: string;
}

function parseTimestamp(raw: string): number {
  const cleaned = raw.trim().replace(',', '.').split(' ')[0];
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
      .replace(/<[^>]+>/g, '')
      .replace(/\{\\[^}]+\}/g, '')
      .trim();

    if (cleanText) {
      cues.push({ start, end, text: cleanText });
    }
  }

  return cues;
}

export function activeCuesAt(cues: VttCue[], currentTime: number, offsetSecs: number): string[] {
  const t = currentTime - offsetSecs;
  const out: string[] = [];
  const seen = new Set<string>();
  for (const cue of cues) {
    if (t >= cue.start && t <= cue.end) {
      // 对直播弹幕等高并发重叠字幕去重并限制同时显示行数，避免铺满屏幕
      if (!seen.has(cue.text)) {
        seen.add(cue.text);
        out.push(cue.text);
      }
    }
  }
  return out.length > 5 ? out.slice(-5) : out;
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
