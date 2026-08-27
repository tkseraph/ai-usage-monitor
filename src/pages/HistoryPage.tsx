import { useMemo, useState } from 'react';
import { Download, History as HistoryIcon, Trash2 } from 'lucide-react';
import { CartesianGrid, Line, LineChart, ResponsiveContainer, Tooltip, XAxis, YAxis } from 'recharts';
import { ProviderMark, StatusBadge } from '../components/Primitives';
import { PROVIDER_MAP } from '../data/providers';
import { formatDateTime, formatMoney, parseDateSafe } from '../lib/format';
import { useI18n } from '../lib/i18n';
import type { HistoryPoint, Monitor, UsageWindow } from '../types';

export type Metric = 'used' | 'balance' | 'spend';

export interface HistoryWindowSelection {
  key: string;
  id: string;
  label: string;
  normalizedLabel: string;
  windowDurationSeconds?: number;
  allowLegacyScalar: boolean;
}

export function activeHistoryMonitors(monitors: Monitor[]): Monitor[] {
  return monitors.filter((monitor) => !monitor.archived);
}

function normalizedWindowLabel(label: string): string {
  return label.trim().toLocaleLowerCase().replace(/[\s_-]+/g, ' ');
}

function windowSelection(window: UsageWindow, index: number): HistoryWindowSelection {
  return {
    key: window.id,
    id: window.id,
    label: window.label,
    normalizedLabel: normalizedWindowLabel(window.label),
    windowDurationSeconds: window.windowDurationSeconds,
    // Before schema 8 only the first window's remaining percent was persisted.
    allowLegacyScalar: index === 0,
  };
}

export function historyWindowOptions(
  monitor: Monitor | undefined,
  points: HistoryPoint[],
): HistoryWindowSelection[] {
  if (monitor?.usageWindows.length) {
    return monitor.usageWindows.map(windowSelection);
  }

  const options: HistoryWindowSelection[] = [];
  for (const point of [...points].reverse()) {
    for (const window of point.usageWindows ?? []) {
      const normalizedLabel = normalizedWindowLabel(window.label);
      if (options.some((option) => option.id === window.id || option.normalizedLabel === normalizedLabel)) continue;
      options.push(windowSelection(window, options.length));
    }
  }
  return options;
}

export function preferredHistoryWindow(
  windows: HistoryWindowSelection[],
): HistoryWindowSelection | undefined {
  const genericWeekly = windows.find((window) => {
    const label = window.normalizedLabel;
    return /^(weekly|weekly limit|week|week limit)$/.test(label)
      || /^(每周|周)(额度|限额|配额|用量|限制|窗口)?$/.test(label);
  });
  if (genericWeekly) return genericWeekly;

  const sevenDay = windows.find(
    (window) => window.windowDurationSeconds === 7 * 24 * 60 * 60,
  );
  if (sevenDay) return sevenDay;

  const labeledWeekly = windows.find((window) => (
    /\bweekly\b|\bweek\b/.test(window.normalizedLabel)
    || window.normalizedLabel.includes('周')
  ));
  return labeledWeekly ?? windows[0];
}

function matchingWindow(
  windows: UsageWindow[],
  selection: HistoryWindowSelection | string | undefined,
): UsageWindow | undefined {
  if (!selection) return windows[0];
  const id = typeof selection === 'string' ? selection : selection.id;
  const exact = windows.find((window) => window.id === id);
  if (exact || typeof selection === 'string') return exact;

  const byLabel = windows.filter(
    (window) => normalizedWindowLabel(window.label) === selection.normalizedLabel,
  );
  if (byLabel.length === 1) return byLabel[0];

  if (selection.windowDurationSeconds !== undefined) {
    const byDuration = windows.filter(
      (window) => window.windowDurationSeconds === selection.windowDurationSeconds,
    );
    if (byDuration.length === 1) return byDuration[0];
  }
  return undefined;
}

function usedPercent(window: UsageWindow | undefined): number | undefined {
  if (!window) return undefined;
  if (window.usedPercent !== undefined) return window.usedPercent;
  if (window.remainingPercent !== undefined) return 100 - window.remainingPercent;
  if (window.used !== undefined && window.total !== undefined && window.total > 0) {
    return (window.used / window.total) * 100;
  }
  return undefined;
}

/** Escape one CSV cell per RFC 4180 (quote doubling + quoting on separators). */
export function csvCell(value: string | number): string {
  const text = String(value);
  return /[",\n\r]/.test(text) ? `"${text.replace(/"/g, '""')}"` : text;
}

/** Cross-platform safe filename fragment. */
export function safeFilename(value: string): string {
  return value.replace(/[\\/:*?"<>|\s]+/g, '-').replace(/^-+|-+$/g, '') || 'monitor';
}

/** Whether a history point carries a usable value for the chosen metric. */
export function metricValue(
  point: HistoryPoint,
  metric: Metric,
  selection: HistoryWindowSelection | string | undefined,
): number | undefined {
  if (metric === 'balance') return point.balance;
  if (metric === 'spend') return point.cycleSpend;

  const windows = point.usageWindows ?? [];
  const value = usedPercent(matchingWindow(windows, selection));
  if (value !== undefined) return value;

  // Schema versions before 8 stored only the first window's remaining percent.
  // It is safe for the primary selection, but must never be presented as a
  // secondary/weekly window whose historical value was not captured.
  const allowLegacyScalar = selection === undefined
    || (typeof selection !== 'string' && selection.allowLegacyScalar);
  return windows.length === 0 && allowLegacyScalar && point.remainingPercent !== undefined
    ? 100 - point.remainingPercent
    : undefined;
}

export function HistoryPage({ monitors, history, onClearHistory }: { monitors: Monitor[]; history: HistoryPoint[]; onClearHistory: (monitorId: string) => Promise<void> }) {
  const { t, locale } = useI18n();
  const available = useMemo(() => activeHistoryMonitors(monitors), [monitors]);
  const [selectedId, setSelectedId] = useState(available[0]?.id ?? '');
  const [metric, setMetric] = useState<Metric | ''>('');
  const [windowId, setWindowId] = useState<string>('');
  const [clearing, setClearing] = useState(false);
  const selected = available.find((monitor) => monitor.id === selectedId) ?? available[0];

  const monitorPoints = useMemo(() => history
    .filter((point) => point.monitorId === selected?.id)
    .sort((a, b) => (parseDateSafe(a.capturedAt)?.getTime() ?? 0) - (parseDateSafe(b.capturedAt)?.getTime() ?? 0)),
    [history, selected?.id]);

  // Prefer the monitor's current window identities, then fall back to the most
  // recent historical set if the current snapshot has none.
  const windows = useMemo(
    () => historyWindowOptions(selected, monitorPoints),
    [selected, monitorPoints],
  );

  const resolvedMetric: Metric = metric || (selected?.monitorType === 'coding'
    ? 'used'
    : selected?.billingMode === 'prepaid'
      ? 'balance'
      : 'spend');
  const requestedWindow = windowId
    ? windows.find((window) => window.key === windowId)
    : undefined;
  const resolvedWindow = requestedWindow ?? preferredHistoryWindow(windows);
  const resolvedWindowKey = resolvedWindow?.key ?? '';

  const points = useMemo(() => monitorPoints.map((point) => ({
    ...point,
    label: (() => {
      const date = parseDateSafe(point.capturedAt);
      return date ? new Intl.DateTimeFormat(locale, { month: '2-digit', day: '2-digit' }).format(date) : '—';
    })(),
    value: metricValue(point, resolvedMetric, resolvedMetric === 'used' ? resolvedWindow : undefined),
  })), [monitorPoints, locale, resolvedMetric, resolvedWindow]);

  // Unknown values stay out of the chart instead of occupying the X axis and
  // squeezing the real part of a series into the far-right edge.
  const chartable = points.filter((point) => point.value !== undefined);
  const missingPointCount = points.length - chartable.length;
  const firstChartableAt = chartable[0]?.capturedAt;

  const metricLabel = resolvedMetric === 'used' ? t('used') : resolvedMetric === 'balance' ? t('balance') : t('cycleSpend');
  const metricHeader = resolvedMetric === 'used' ? 'used_percent' : resolvedMetric === 'balance' ? 'balance' : 'cycle_spend';

  const exportCsv = () => {
    if (!selected) return;
    const header = ['captured_at', 'status', metricHeader];
    const body = chartable.map((point) => [point.capturedAt, point.status, point.value ?? '']);
    const rows = [header, ...body].map((row) => row.map(csvCell).join(',')).join('\r\n');
    const blob = new Blob([`﻿${rows}`], { type: 'text/csv;charset=utf-8' });
    const url = URL.createObjectURL(blob);
    const anchor = document.createElement('a');
    anchor.href = url;
    anchor.download = `${safeFilename(selected.provider)}-${safeFilename(selected.accountName)}-${metricHeader}-history.csv`;
    anchor.click();
    URL.revokeObjectURL(url);
  };

  const clearSelectedHistory = async () => {
    if (!selected || !points.length) return;
    const confirmed = window.confirm(locale === 'zh-CN'
      ? `清除“${selected.accountName}”的全部本地历史快照？当前卡片数据和凭证不会被删除。`
      : `Clear all local history snapshots for “${selected.accountName}”? Current card data and credentials will not be deleted.`);
    if (!confirmed) return;
    setClearing(true);
    try {
      await onClearHistory(selected.id);
    } finally {
      setClearing(false);
    }
  };

  const formatValue = (value: number | undefined, currency?: string) => value === undefined
    ? '—'
    : resolvedMetric === 'used'
      ? `${Math.round(value)}%`
      : formatMoney(value, currency ?? selected?.currency, locale);

  const coverageNote = resolvedMetric === 'used' && resolvedWindow && missingPointCount > 0
    ? locale === 'zh-CN'
      ? `${resolvedWindow.label} 有 ${missingPointCount} 条旧快照未保存该窗口${firstChartableAt ? `；可绘制记录始于 ${formatDateTime(firstChartableAt, locale)}` : ''}。缺失值保持为空，不会补成 0。`
      : `${missingPointCount} older snapshot${missingPointCount === 1 ? '' : 's'} did not store ${resolvedWindow.label}${firstChartableAt ? `; chartable records begin ${formatDateTime(firstChartableAt, locale)}` : ''}. Missing values remain unknown and are never filled with zero.`
    : undefined;

  return (
    <div className="page">
      <section className="page-heading">
        <div><p className="eyebrow">{t('history')}</p><h1>{t('historyTitle')}</h1><p>{t('historySubtitle')}</p></div>
        <div className="page-heading__actions">
          <button className="button button--secondary" onClick={exportCsv} disabled={!chartable.length}><Download size={17} />{t('exportCsv')}</button>
          <button className="button button--secondary" onClick={() => void clearSelectedHistory()} disabled={!points.length || clearing}>{clearing ? <span className="spinner spinner--tiny" /> : <Trash2 size={16} />}{locale === 'zh-CN' ? '清除历史' : 'Clear history'}</button>
        </div>
      </section>

      <section className="history-layout">
        <aside className="history-sidebar panel">
          <label className="field-label" htmlFor="history-monitor">{t('selectMonitor')}</label>
          <select id="history-monitor" value={selected?.id ?? ''} onChange={(event) => { setSelectedId(event.target.value); setMetric(''); setWindowId(''); }} className="full-select">
            {available.map((monitor) => <option value={monitor.id} key={monitor.id}>{PROVIDER_MAP[monitor.provider].name} · {monitor.accountName}</option>)}
          </select>
          <div className="history-account-list">
            {available.map((monitor) => (
              <button key={monitor.id} className={monitor.id === selected?.id ? 'is-active' : ''} onClick={() => { setSelectedId(monitor.id); setMetric(''); setWindowId(''); }}>
                <ProviderMark provider={monitor.provider} size="sm" />
                <span><strong>{monitor.accountName}</strong><small>{monitor.product}</small></span>
                <StatusBadge status={monitor.status} />
              </button>
            ))}
          </div>
        </aside>

        <div className="history-main">
          {selected && (
            <section className="panel chart-panel">
              <header className="chart-panel__header">
                <div><span className="eyebrow">{PROVIDER_MAP[selected.provider].name}</span><h2>{selected.accountName}</h2></div>
                <div className="chart-controls">
                  {selected.monitorType === 'coding' && windows.length > 1 && (
                    <select aria-label={t('usageWindow')} value={resolvedWindowKey} onChange={(event) => setWindowId(event.target.value)} className="full-select">
                      {windows.map((window) => <option value={window.key} key={window.key}>{window.label}</option>)}
                    </select>
                  )}
                  {selected.monitorType === 'api' && selected.billingMode === 'postpaid' && selected.budget !== undefined && (
                    <select aria-label={t('metric')} value={resolvedMetric} onChange={(event) => setMetric(event.target.value as Metric)} className="full-select">
                      <option value="spend">{t('cycleSpend')}</option>
                      <option value="balance">{t('budget')}</option>
                    </select>
                  )}
                  <div className="chart-current">
                    <span>{metricLabel}</span>
                    <strong>{formatValue(chartable[chartable.length - 1]?.value)}</strong>
                  </div>
                </div>
              </header>
              {chartable.length ? (
                <div className="chart-wrap">
                  <ResponsiveContainer width="100%" height="100%">
                    <LineChart data={chartable} margin={{ top: 12, right: 18, left: 0, bottom: 0 }}>
                      <CartesianGrid stroke="var(--border-subtle)" vertical={false} />
                      <XAxis dataKey="label" stroke="var(--text-muted)" tickLine={false} axisLine={false} fontSize={11} />
                      <YAxis stroke="var(--text-muted)" tickLine={false} axisLine={false} fontSize={11} width={42} domain={resolvedMetric === 'used' ? [0, 100] : ['auto', 'auto']} />
                      <Tooltip
                        contentStyle={{ background: 'var(--surface-raised)', border: '1px solid var(--border)', borderRadius: 12, boxShadow: 'var(--shadow-lg)' }}
                        labelStyle={{ color: 'var(--text-muted)', marginBottom: 6 }}
                        formatter={(value: number) => [formatValue(value), metricLabel]}
                      />
                      <Line type="monotone" dataKey="value" stroke={PROVIDER_MAP[selected.provider].accent} strokeWidth={2.5} dot={false} activeDot={{ r: 5, strokeWidth: 0 }} connectNulls />
                    </LineChart>
                  </ResponsiveContainer>
                </div>
              ) : <div className="empty-chart"><HistoryIcon size={24} /><span>{t('noHistoryForMetric')}</span></div>}
              {coverageNote && <p className="chart-coverage-note">{coverageNote}</p>}
            </section>
          )}

          <section className="panel history-events">
            <header><h2>{locale === 'zh-CN' ? '最近快照' : 'Recent snapshots'} </h2><span>{points.length}</span></header>
            <div className="history-event-list">
              {[...points].reverse().slice(0, 8).map((point) => (
                <div key={point.id} className="history-event-row">
                  <span className={`event-dot event-dot--${point.status}`} />
                  <span>{formatDateTime(point.capturedAt, locale)}</span>
                  <StatusBadge status={point.status} />
                  <strong>{formatValue(point.value)}</strong>
                </div>
              ))}
            </div>
          </section>
        </div>
      </section>
    </div>
  );
}
