import type { UsageWindow } from '../types';

export type UsagePaceState = 'under' | 'on_track' | 'over';

export interface UsagePaceEstimate {
  state: UsagePaceState;
  actualUsedPercent: number;
  expectedUsedPercent: number;
  deltaPercent: number;
  /** Present only when the current linear pace would exhaust quota before reset. */
  exhaustsAtMs?: number;
  willLastToReset: boolean;
}

const PACE_TOLERANCE_PERCENT = 5;
const MAX_WINDOW_SECONDS = 366 * 24 * 60 * 60;

/**
 * Computes a deliberately simple estimate from Provider facts only.
 *
 * No label parsing or historical prediction is used. If duration, exact reset,
 * usage, or enough elapsed time is unavailable, no estimate is returned.
 */
export function computeUsagePace(
  window: UsageWindow,
  nowMs: number,
): UsagePaceEstimate | undefined {
  const durationSeconds = window.windowDurationSeconds;
  const actual = window.usedPercent;
  if (window.estimatedReset === true
    || durationSeconds === undefined
    || !Number.isFinite(durationSeconds)
    || durationSeconds < 60
    || durationSeconds > MAX_WINDOW_SECONDS
    || actual === undefined
    || !Number.isFinite(actual)) {
    return undefined;
  }

  const resetAtMs = window.resetAt ? Date.parse(window.resetAt) : Number.NaN;
  if (!Number.isFinite(resetAtMs)) return undefined;
  const durationMs = durationSeconds * 1_000;
  const timeUntilResetMs = resetAtMs - nowMs;
  if (timeUntilResetMs <= 0 || timeUntilResetMs > durationMs + 60_000) return undefined;

  const elapsedMs = Math.max(0, durationMs - timeUntilResetMs);
  // Early-window rates are too noisy. Require 1% of the window, bounded to
  // 1–15 minutes, before presenting an estimate.
  const minimumElapsedMs = Math.min(15 * 60_000, Math.max(60_000, durationMs * 0.01));
  if (elapsedMs < minimumElapsedMs) return undefined;

  const actualUsedPercent = Math.min(100, Math.max(0, actual));
  const expectedUsedPercent = Math.min(100, Math.max(0, (elapsedMs / durationMs) * 100));
  const deltaPercent = actualUsedPercent - expectedUsedPercent;
  const state: UsagePaceState = deltaPercent > PACE_TOLERANCE_PERCENT
    ? 'over'
    : deltaPercent < -PACE_TOLERANCE_PERCENT
      ? 'under'
      : 'on_track';

  if (actualUsedPercent <= 0) {
    return {
      state,
      actualUsedPercent,
      expectedUsedPercent,
      deltaPercent,
      willLastToReset: true,
    };
  }

  const percentPerMs = actualUsedPercent / elapsedMs;
  const remainingPercent = 100 - actualUsedPercent;
  const timeToExhaustMs = remainingPercent / percentPerMs;
  const willLastToReset = !Number.isFinite(timeToExhaustMs)
    || timeToExhaustMs >= timeUntilResetMs;

  return {
    state,
    actualUsedPercent,
    expectedUsedPercent,
    deltaPercent,
    exhaustsAtMs: willLastToReset ? undefined : nowMs + Math.max(0, timeToExhaustMs),
    willLastToReset,
  };
}
