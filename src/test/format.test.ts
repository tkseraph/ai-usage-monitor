import { describe, expect, it } from 'vitest';
import {
  compactNumber,
  formatDateTime,
  formatMoney,
  formatNumber,
  formatRelative,
  isoTitle,
  parseDateSafe,
} from '../lib/format';

describe('parseDateSafe', () => {
  it('parses a valid RFC3339 timestamp', () => {
    const date = parseDateSafe('2026-08-08T15:00:00Z');
    expect(date).toBeInstanceOf(Date);
    expect(date?.toISOString()).toBe('2026-08-08T15:00:00.000Z');
  });

  it('returns undefined for an invalid date string instead of Invalid Date', () => {
    expect(parseDateSafe('not-a-date')).toBeUndefined();
    expect(parseDateSafe('2026-13-99T99:99:99Z')).toBeUndefined();
  });

  it('returns undefined for empty or missing input', () => {
    expect(parseDateSafe('')).toBeUndefined();
    expect(parseDateSafe(undefined)).toBeUndefined();
  });
});

describe('isoTitle', () => {
  it('returns an ISO string for a valid timestamp', () => {
    expect(isoTitle('2026-08-08T15:00:00Z')).toBe('2026-08-08T15:00:00.000Z');
  });

  it('returns undefined for an invalid timestamp so tooltips stay empty', () => {
    expect(isoTitle('not-a-date')).toBeUndefined();
    expect(isoTitle(undefined)).toBeUndefined();
  });
});

describe('formatDateTime', () => {
  it('renders an em dash for invalid input rather than throwing', () => {
    expect(formatDateTime('not-a-date', 'en')).toBe('—');
    expect(formatDateTime(undefined, 'en')).toBe('—');
  });

  it('formats a valid timestamp', () => {
    expect(formatDateTime('2026-08-08T15:00:00Z', 'en')).not.toBe('—');
  });
});

describe('formatRelative', () => {
  it('renders an em dash for invalid input', () => {
    expect(formatRelative('garbage', 'en')).toBe('—');
    expect(formatRelative(undefined, 'zh-CN')).toBe('—');
  });
});

describe('formatNumber', () => {
  it('renders an em dash for undefined so unknown never becomes zero', () => {
    expect(formatNumber(undefined, 'en')).toBe('—');
  });

  it('formats a real number', () => {
    expect(formatNumber(1234.5, 'en')).toContain('1,234.5');
  });
});

describe('formatMoney', () => {
  it('renders an em dash for undefined so unknown balance never becomes zero', () => {
    expect(formatMoney(undefined, 'USD', 'en')).toBe('—');
  });

  it('formats with the original currency, never converting', () => {
    expect(formatMoney(48.5, 'CNY', 'en')).toContain('48.5');
    expect(formatMoney(48.5, 'CNY', 'en')).toMatch(/CN¥|¥|CNY/);
  });

  it('falls back to a plain number when currency is missing', () => {
    expect(formatMoney(10, undefined, 'en')).toBe('10');
  });

  it('falls back gracefully for an unrecognized currency code', () => {
    const rendered = formatMoney(10, 'NOT_A_CCY', 'en');
    expect(rendered).toContain('10');
    expect(rendered).toContain('NOT_A_CCY');
  });
});

describe('compactNumber', () => {
  it('renders an em dash for undefined', () => {
    expect(compactNumber(undefined, 'en')).toBe('—');
  });

  it('compacts large numbers', () => {
    expect(compactNumber(12_000, 'en')).toMatch(/12K/i);
  });
});
