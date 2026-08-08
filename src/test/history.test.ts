import { describe, expect, it } from 'vitest';
import { csvCell, metricValue, safeFilename } from '../pages/HistoryPage';
import type { HistoryPoint } from '../types';

function point(overrides: Partial<HistoryPoint>): HistoryPoint {
  return {
    id: 'p1',
    monitorId: 'm1',
    capturedAt: '2026-08-08T00:00:00Z',
    status: 'healthy',
    ...overrides,
  };
}

describe('metricValue', () => {
  it('returns balance for the balance metric', () => {
    expect(metricValue(point({ balance: 48.5 }), 'balance', undefined)).toBe(48.5);
  });

  it('returns cycle spend for the spend metric', () => {
    expect(metricValue(point({ cycleSpend: 12.75 }), 'spend', undefined)).toBe(12.75);
  });

  it('prefers the full usage-window set for the used metric', () => {
    const p = point({
      remainingPercent: 10, // legacy scalar that must be ignored when windows exist
      usageWindows: [
        { id: 'w1', label: '5-hour', remainingPercent: 60 },
        { id: 'w2', label: 'Weekly', remainingPercent: 25 },
      ],
    });
    // No windowId -> first window's used percent.
    expect(metricValue(p, 'used', undefined)).toBe(40);
    // Specific windowId -> that window's used percent.
    expect(metricValue(p, 'used', 'w2')).toBe(75);
  });

  it('falls back to the legacy scalar when no windows are present', () => {
    const p = point({ remainingPercent: 30, usageWindows: [] });
    expect(metricValue(p, 'used', undefined)).toBe(70);
  });

  it('returns undefined (never zero) when a requested window is absent', () => {
    const p = point({ usageWindows: [{ id: 'w1', label: '5-hour', remainingPercent: 60 }] });
    expect(metricValue(p, 'used', 'missing-window')).toBeUndefined();
  });

  it('returns undefined (never zero) when the point carries no usable value', () => {
    expect(metricValue(point({}), 'used', undefined)).toBeUndefined();
    expect(metricValue(point({}), 'balance', undefined)).toBeUndefined();
    expect(metricValue(point({}), 'spend', undefined)).toBeUndefined();
  });
});

describe('csvCell', () => {
  it('passes plain values through unchanged', () => {
    expect(csvCell('healthy')).toBe('healthy');
    expect(csvCell(48.5)).toBe('48.5');
  });

  it('quotes values containing commas', () => {
    expect(csvCell('a,b')).toBe('"a,b"');
  });

  it('doubles embedded quotes per RFC 4180', () => {
    expect(csvCell('say "hi"')).toBe('"say ""hi"""');
  });

  it('quotes values containing newlines', () => {
    expect(csvCell('line1\nline2')).toBe('"line1\nline2"');
  });
});

describe('safeFilename', () => {
  it('strips path separators and Windows-illegal characters', () => {
    expect(safeFilename('a/b\\c:d*e?f"g<h>i|j')).toBe('a-b-c-d-e-f-g-h-i-j');
  });

  it('collapses whitespace to dashes', () => {
    expect(safeFilename('My Account 01')).toBe('My-Account-01');
  });

  it('never returns an empty or dash-only name', () => {
    expect(safeFilename('///')).toBe('monitor');
    expect(safeFilename('   ')).toBe('monitor');
    expect(safeFilename('')).toBe('monitor');
  });
});
