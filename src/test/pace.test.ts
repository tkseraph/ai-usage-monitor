import { describe, expect, it } from 'vitest';
import { computeUsagePace } from '../lib/pace';
import type { UsageWindow } from '../types';

const now = Date.parse('2026-08-12T04:00:00Z');

function window(overrides: Partial<UsageWindow> = {}): UsageWindow {
  return {
    id: 'weekly',
    label: 'Weekly limit',
    usedPercent: 60,
    resetAt: '2026-08-15T16:00:00Z',
    estimatedReset: false,
    windowDurationSeconds: 7 * 24 * 60 * 60,
    ...overrides,
  };
}

describe('computeUsagePace', () => {
  it('compares actual usage with elapsed Provider window time', () => {
    const pace = computeUsagePace(window(), now);
    expect(pace).toBeDefined();
    expect(pace?.expectedUsedPercent).toBeCloseTo(50, 5);
    expect(pace?.deltaPercent).toBeCloseTo(10, 5);
    expect(pace?.state).toBe('over');
  });

  it('estimates exhaustion only when linear pace reaches 100 before reset', () => {
    const pace = computeUsagePace(window({ usedPercent: 80 }), now);
    expect(pace?.willLastToReset).toBe(false);
    expect(pace?.exhaustsAtMs).toBeGreaterThan(now);
    expect(pace?.exhaustsAtMs).toBeLessThan(Date.parse('2026-08-15T16:00:00Z'));
  });

  it('never invents duration from a label or estimated reset', () => {
    expect(computeUsagePace(window({ windowDurationSeconds: undefined }), now)).toBeUndefined();
    expect(computeUsagePace(window({ estimatedReset: true }), now)).toBeUndefined();
  });

  it('hides noisy estimates at the beginning of a window', () => {
    expect(computeUsagePace(window({
      usedPercent: 2,
      resetAt: '2026-08-19T03:59:30Z',
    }), now)).toBeUndefined();
  });

  it('rejects expired, invalid, and implausibly long windows', () => {
    expect(computeUsagePace(window({ resetAt: '2026-08-12T03:59:59Z' }), now)).toBeUndefined();
    expect(computeUsagePace(window({ resetAt: 'not-a-date' }), now)).toBeUndefined();
    expect(computeUsagePace(window({ windowDurationSeconds: 400 * 24 * 60 * 60 }), now)).toBeUndefined();
  });
});
