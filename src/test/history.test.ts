import { describe, expect, it } from 'vitest';
import {
  activeHistoryMonitors,
  defaultHistoryMetric,
  csvCell,
  historyWindowOptions,
  metricValue,
  preferredHistoryWindow,
  safeFilename,
} from '../pages/HistoryPage';
import type { HistoryPoint, Monitor } from '../types';

function point(overrides: Partial<HistoryPoint>): HistoryPoint {
  return {
    id: 'p1',
    monitorId: 'm1',
    capturedAt: '2026-08-08T00:00:00Z',
    status: 'healthy',
    ...overrides,
  };
}

function monitor(id: string, archived = false): Monitor {
  return {
    id,
    provider: 'openai',
    product: 'Codex',
    accountName: id,
    monitorType: 'coding',
    usageWindows: [
      { id: 'five-hour-current', label: '5-hour limit', windowDurationSeconds: 5 * 60 * 60 },
      { id: 'weekly-current', label: 'Weekly limit', windowDurationSeconds: 7 * 24 * 60 * 60 },
    ],
    alertRule: {
      enabled: false,
      quotaWarningPercent: 20,
      quotaCriticalPercent: 10,
      consecutiveFailureThreshold: 3,
      notifyAuthFailure: true,
    },
    status: 'healthy',
    sourceKind: 'official',
    sourceLabel: 'Test source',
    consecutiveFailures: 0,
    autoRefresh: true,
    archived,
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

  it('uses an explicit used percent when remaining percent is unavailable', () => {
    const p = point({
      usageWindows: [{ id: 'weekly', label: 'Weekly limit', usedPercent: 37 }],
    });
    expect(metricValue(p, 'used', 'weekly')).toBe(37);
  });

  it('matches the same historical window after its adapter id changes', () => {
    const selection = {
      provider: 'openai' as const,
      key: 'weekly-new',
      id: 'weekly-new',
      label: 'Weekly limit',
      normalizedLabel: 'weekly limit',
      windowDurationSeconds: 7 * 24 * 60 * 60,
      allowLegacyScalar: false,
    };
    const p = point({
      usageWindows: [{
        id: 'secondary-window-old',
        label: 'Secondary limit',
        remainingPercent: 25,
        windowDurationSeconds: 7 * 24 * 60 * 60,
      }],
    });
    expect(metricValue(p, 'used', selection)).toBe(75);
  });

  it('does not mislabel the legacy primary scalar as weekly history', () => {
    const weekly = {
      key: 'weekly',
      id: 'weekly',
      label: 'Weekly limit',
      normalizedLabel: 'weekly limit',
      windowDurationSeconds: 7 * 24 * 60 * 60,
      allowLegacyScalar: false,
    };
    expect(metricValue(point({ remainingPercent: 30, usageWindows: [] }), 'used', weekly)).toBeUndefined();
  });

  it('derives used percent only from explicit used and total values', () => {
    const p = point({
      usageWindows: [{ id: 'requests', label: 'Requests', used: 25, total: 100 }],
    });
    expect(metricValue(p, 'used', 'requests')).toBe(25);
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

describe('history monitor and window selection', () => {
  it('excludes archived monitors from the History page choices', () => {
    expect(activeHistoryMonitors([
      monitor('active'),
      monitor('archived', true),
    ]).map((item) => item.id)).toEqual(['active']);
  });

  it('uses current window identities while retaining the safe legacy-primary rule', () => {
    const options = historyWindowOptions(monitor('active'), [point({
      usageWindows: [{
        id: 'weekly-old',
        label: 'Secondary limit',
        windowDurationSeconds: 7 * 24 * 60 * 60,
      }],
    })]);
    expect(options.map((option) => option.id)).toEqual(['five-hour-current', 'weekly-current']);
    expect(options[0].allowLegacyScalar).toBe(false);
    expect(options[1].allowLegacyScalar).toBe(false);
  });

  it('defaults to the generic Weekly limit instead of the first short window', () => {
    const options = historyWindowOptions(monitor('active'), []);
    expect(preferredHistoryWindow(options)?.id).toBe('weekly-current');
  });

  it('recognizes a seven-day window even when the Provider uses a different label', () => {
    const options = historyWindowOptions(undefined, [point({
      usageWindows: [
        { id: 'short', label: 'Primary limit', windowDurationSeconds: 5 * 60 * 60 },
        { id: 'long', label: 'Secondary limit', windowDurationSeconds: 7 * 24 * 60 * 60 },
      ],
    })]);
    expect(preferredHistoryWindow(options)?.id).toBe('long');
  });

  it('recognizes a Chinese weekly label when duration is unavailable', () => {
    const options = historyWindowOptions(undefined, [point({
      usageWindows: [
        { id: 'session', label: '会话额度' },
        { id: 'weekly-zh', label: '周额度' },
      ],
    })]);
    expect(preferredHistoryWindow(options)?.id).toBe('weekly-zh');
  });

  it('falls back to the first window when no weekly window exists', () => {
    const options = historyWindowOptions(undefined, [point({
      usageWindows: [
        { id: 'daily', label: 'Daily limit', windowDurationSeconds: 24 * 60 * 60 },
        { id: 'monthly', label: 'Monthly limit' },
      ],
    })]);
    expect(preferredHistoryWindow(options)?.id).toBe('daily');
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

describe('strict history identity and metric regressions', () => {
  it('does not reuse a positional ID for the wrong window', () => {
    const options = historyWindowOptions({...monitor('m1'), usageWindows: [{id:'claude-window-0', label:'Weekly limit', windowDurationSeconds:604800}]}, []);
    const p = point({usageWindows:[
      {id:'claude-window-0',label:'5-hour limit',usedPercent:80,windowDurationSeconds:18000},
      {id:'claude-window-1',label:'Weekly limit',usedPercent:12,windowDurationSeconds:604800},
    ]});
    expect(metricValue(p, 'used', options[0])).toBe(12);
    expect(metricValue(point({remainingPercent:20}), 'used', options[0])).toBeUndefined();
  });
  it('never substitutes a Sonnet week for the all-model week', () => {
    const weekly = historyWindowOptions(monitor('m1'), [])[1];
    expect(metricValue(point({usageWindows:[{id:'sonnet',label:'Weekly Sonnet limit',usedPercent:77,windowDurationSeconds:604800}]}),'used',weekly)).toBeUndefined();
  });
  it('keeps historical-only windows and labels legacy data separately', () => {
    const options = historyWindowOptions({...monitor('m1'),usageWindows:[{id:'short',label:'5-hour limit'}]}, [
      point({remainingPercent:20}), point({usageWindows:[{id:'week',label:'Weekly limit'}]}),
    ]);
    expect(options.map(o=>o.label)).toEqual(['5-hour limit','Weekly limit','Legacy primary window']);
    expect(metricValue(point({remainingPercent:20}), 'used', options[2])).toBe(80);
    expect(metricValue(point({remainingPercent:20}), 'used', options[1])).toBeUndefined();
  });
  it('does not merge different units or conflicting durations', () => {
    const selection = historyWindowOptions(monitor('m1'), [])[1];
    expect(metricValue(point({usageWindows:[{id:selection.id,label:selection.label,usedPercent:9,windowDurationSeconds:18000}]}),'used',selection)).toBeUndefined();
    expect(metricValue(point({usageWindows:[{id:selection.id,label:selection.label,usedPercent:9,unit:'requests'}]}),'used',selection)).toBeUndefined();
  });
  it('uses free-tier usage, actual budget, and rejects nonfinite values', () => {
    expect(defaultHistoryMetric({...monitor('m1'), monitorType:'api',billingMode:'free_tier'})).toBe('used');
    expect(metricValue(point({balance:12,budget:100}), 'budget',undefined)).toBe(100);
    expect(metricValue(point({balance:NaN}), 'balance',undefined)).toBeUndefined();
    expect(metricValue(point({usageWindows:[{id:'w',label:'Weekly',usedPercent:Infinity}]}), 'used','w')).toBeUndefined();
  });
});

it('CSV neutralizes string formula cells but preserves numeric values', () => {
  expect(csvCell('=1+1')).toBe("'=1+1");
  expect(csvCell(' +SUM(A1:A2)')).toBe("' +SUM(A1:A2)");
  expect(csvCell(-12)).toBe('-12');
});
