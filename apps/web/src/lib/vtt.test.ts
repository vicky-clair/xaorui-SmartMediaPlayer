import { describe, it, expect } from 'vitest';
import { activeCuesAt, formatTime, parseWebVtt } from './vtt';

describe('vtt utilities', () => {
  it('parses BOM-prefixed WebVTT and normalizes ASS linebreaks & tags', () => {
    const raw =
      '\uFEFFWEBVTT\r\n\r\n' +
      '00:00:01.000 --> 00:00:04.500\r\n' +
      '{\\an8}第一行\\N第二行\\h结束\r\n\r\n' +
      '00:00:05.000 --> 00:00:08.000\r\n' +
      '<i>Italic Cue</i>\r\n';
    const cues = parseWebVtt(raw);
    expect(cues).toHaveLength(2);
    expect(cues[0]).toEqual({
      start: 1,
      end: 4.5,
      text: '第一行\n第二行 结束',
    });
    expect(cues[1].text).toBe('Italic Cue');
  });

  it('applies timing offset, deduplicates cues, and supports compact maxLines mode', () => {
    const cues = [
      { start: 0, end: 10, text: 'Line 1' },
      { start: 0, end: 10, text: 'Line 1' },
      { start: 0, end: 10, text: 'Line 2' },
      { start: 0, end: 10, text: 'Line 3' },
      { start: 0, end: 10, text: 'Line 4' },
      { start: 0, end: 10, text: 'Line 5' },
    ];
    // Full mode returns all 5 unique cues
    expect(activeCuesAt(cues, 5, 0)).toEqual(['Line 1', 'Line 2', 'Line 3', 'Line 4', 'Line 5']);
    // Compact mode trims to latest 4
    expect(activeCuesAt(cues, 5, 0, 4)).toEqual(['Line 2', 'Line 3', 'Line 4', 'Line 5']);
    // Positive offset shifts subtitle later (effective t = 0.5 - 1 = -0.5 -> no cue)
    expect(activeCuesAt(cues, 0.5, 1)).toEqual([]);
  });

  it('formats timestamps cleanly for short and hour-long videos', () => {
    expect(formatTime(-5)).toBe('0:00');
    expect(formatTime(65)).toBe('1:05');
    expect(formatTime(3661)).toBe('1:01:01');
  });

  it('parses tab-separated WebVTT cue settings without corrupting end timestamp (CQR-019)', () => {
    const raw = 'WEBVTT\n\n00:00:01.000 --> 00:00:04.500\talign:start position:10%\nTab cue\n';
    const cues = parseWebVtt(raw);
    expect(cues).toEqual([{ start: 1, end: 4.5, text: 'Tab cue' }]);
  });
});
