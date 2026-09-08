import { useEffect, useMemo, useState } from 'react';
import { Download, History as HistoryIcon, Trash2 } from 'lucide-react';
import { CartesianGrid, Line, LineChart, ResponsiveContainer, Tooltip, XAxis, YAxis } from 'recharts';
import { ProviderMark, StatusBadge } from '../components/Primitives';
import { PROVIDER_MAP } from '../data/providers';
import { formatDateTime, formatMoney, parseDateSafe } from '../lib/format';
import { useHistoryPage } from '../lib/useHistoryPage';
import { useI18n } from '../lib/i18n';
import type { HistoryPoint, Monitor, UsageWindow } from '../types';

export type Metric = 'used' | 'balance' | 'spend' | 'budget';

export interface HistoryWindowSelection {
  key: string;
  id: string;
  label: string;
  normalizedLabel: string;
  windowDurationSeconds?: number;
  allowLegacyScalar: boolean;
  provider?: Monitor['provider'];
  unit?: string;
}

export function activeHistoryMonitors(monitors: Monitor[]): Monitor[] {
  return monitors.filter((monitor) => !monitor.archived);
}

function normalizedWindowLabel(label: string): string {
  return label.trim().toLocaleLowerCase().replace(/[\s_-]+/g, ' ');
}

// Labels identify the metric only; never use these aliases to invent reset
// times, pace durations, or to substitute one model's quota for another's.
function semanticWindowLabel(window: Pick<UsageWindow, 'label' | 'windowDurationSeconds'>, provider?: Monitor['provider']): string {
  const label = normalizedWindowLabel(window.label);
  if (/^(weekly|weekly limit|weekly all models? limit|weekly all model|周额度|每周额度|周限额|周配额)$/.test(label)) return 'weekly';
  if (/^(5 hours?|5 hours? limit|five hour|five hour limit|5 小时额度)$/.test(label)) return 'five hour';
  // Reviewed Codex primary/secondary contract only; never a generic duration fallback.
  if (provider === 'openai' && /^(primary|secondary) limit$/.test(label)) {
    if (window.windowDurationSeconds === 604800) return 'weekly';
    if (window.windowDurationSeconds === 18000) return 'five hour';
  }
  return label;
}

function windowSelection(window: UsageWindow, provider?: Monitor['provider']): HistoryWindowSelection {
  const semantic = semanticWindowLabel(window, provider);
  return {
    key: JSON.stringify([semantic, window.windowDurationSeconds ?? null, window.unit ?? null]),
    id: window.id, label: window.label, normalizedLabel: normalizedWindowLabel(window.label),
    windowDurationSeconds: window.windowDurationSeconds, provider, unit: window.unit,
    allowLegacyScalar: false,
  };
}

function sameWindow(window: UsageWindow, selection: HistoryWindowSelection): boolean {
  return semanticWindowLabel(window, selection.provider) === semanticWindowLabel(selection, selection.provider)
    && (window.windowDurationSeconds === undefined || selection.windowDurationSeconds === undefined
      || window.windowDurationSeconds === selection.windowDurationSeconds)
    && window.unit === selection.unit;
}

export function historyWindowOptions(monitor: Monitor | undefined, points: HistoryPoint[]): HistoryWindowSelection[] {
  const options: HistoryWindowSelection[] = [];
  const candidates = [...(monitor?.usageWindows ?? []), ...[...points].reverse().flatMap(p => p.usageWindows ?? [])];
  for (const window of candidates) {
    if (!options.some(option => sameWindow(window, option))) options.push(windowSelection(window, monitor?.provider));
  }
  if (points.some(point => !point.usageWindows?.length && point.remainingPercent !== undefined)) {
    options.push({key: 'legacy-primary', id: 'legacy-primary', label: 'Legacy primary window', normalizedLabel: 'legacy primary window', allowLegacyScalar: true});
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
  if (typeof selection === 'string') return windows.find(window => window.id === selection);
  if (selection.allowLegacyScalar) return undefined;
  // Index-derived IDs from old adapters are not authoritative. Require the
  // same metric meaning even when the IDs happen to match.
  const matches = windows.filter(window => sameWindow(window, selection));
  return matches.length === 1 ? matches[0] : undefined;
}

function finiteValue(value: number | undefined): number | undefined {
  return typeof value === 'number' && Number.isFinite(value) ? value : undefined;
}

function usedPercent(window: UsageWindow | undefined): number | undefined {
  if (!window) return undefined;
  if (finiteValue(window.usedPercent) !== undefined) return finiteValue(window.usedPercent);
  if (finiteValue(window.remainingPercent) !== undefined) return 100 - window.remainingPercent!;
  if (window.used !== undefined && window.total !== undefined && window.total > 0) {
    return finiteValue((window.used / window.total) * 100);
  }
  return undefined;
}

/** Escape one CSV cell per RFC 4180 (quote doubling + quoting on separators). */
export function csvCell(value: string | number): string {
  const text = typeof value === 'string' && /^[\s]*[=+@-]/.test(value) ? `'${value}` : String(value);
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
  if (metric === 'balance') return finiteValue(point.balance);
  if (metric === 'spend') return finiteValue(point.cycleSpend);
  if (metric === 'budget') return finiteValue(point.budget);

  const windows = point.usageWindows ?? [];
  const value = usedPercent(matchingWindow(windows, selection));
  if (value !== undefined) return value;

  // Schema versions before 8 stored only the first window's remaining percent.
  // It is safe for the primary selection, but must never be presented as a
  // secondary/weekly window whose historical value was not captured.
  const allowLegacyScalar = selection === undefined
    || (typeof selection !== 'string' && selection.allowLegacyScalar);
  return windows.length === 0 && allowLegacyScalar && finiteValue(point.remainingPercent) !== undefined
    ? 100 - point.remainingPercent!
    : undefined;
}

export function defaultHistoryMetric(monitor: Monitor | undefined): Metric {
  if (monitor?.monitorType === 'coding' || monitor?.billingMode === 'free_tier') return 'used';
  if (monitor?.billingMode === 'prepaid') return 'balance';
  if (monitor?.cycleSpend !== undefined || monitor?.billingMode === 'postpaid') return 'spend';
  if (monitor?.balance !== undefined) return 'balance';
  if (monitor?.budget !== undefined) return 'budget';
  return 'used';
}

export function HistoryPage({ monitors, history, onClearHistory }: { monitors: Monitor[]; history?: HistoryPoint[]; onClearHistory: (monitorId: string) => Promise<void> }) {
  const { t, locale } = useI18n();
  const available = useMemo(() => activeHistoryMonitors(monitors), [monitors]);
  const [selectedId, setSelectedId] = useState(available[0]?.id ?? '');
  const [metric, setMetric] = useState<Metric | ''>('');
  const [windowId, setWindowId] = useState<string>('');
  const [clearing, setClearing] = useState(false);
  const [rangeDays, setRangeDays] = useState(30);
  const [currency, setCurrency] = useState<string | null>(null);
  const selected = available.find((monitor) => monitor.id === selectedId) ?? available[0];

  useEffect(() => { setMetric(''); setWindowId(''); setCurrency(null); }, [selected?.id]);
  const since = useMemo(() => rangeDays ? new Date(Date.now() - rangeDays * 86400000).toISOString() : undefined, [rangeDays]);
  const paged = useHistoryPage(selected?.id, since, monitors, history === undefined);
  const sourceHistory = history ?? paged.points;
  const monitorPoints = useMemo(() => sourceHistory
    .filter(point => point.monitorId === selected?.id && (!since || Date.parse(point.capturedAt) >= Date.parse(since)))
    .sort((a,b) => Date.parse(a.capturedAt) - Date.parse(b.capturedAt) || a.id.localeCompare(b.id)),
    [sourceHistory, selected?.id, since]);

  // Prefer the monitor's current window identities, then fall back to the most
  // recent historical set if the current snapshot has none.
  const windows = useMemo(
    () => historyWindowOptions(selected, monitorPoints),
    [selected, monitorPoints],
  );

  const resolvedMetric: Metric = metric || defaultHistoryMetric(selected);
  const currencies = [...new Set(monitorPoints.map(p => p.currency ?? ''))];
  const resolvedCurrency = currency !== null && currencies.includes(currency)
    ? currency : currencies.includes(selected?.currency ?? '') ? selected?.currency ?? '' : currencies[0] ?? '';
  const requestedWindow = windowId
    ? windows.find((window) => window.key === windowId)
    : undefined;
  const resolvedWindow = requestedWindow ?? preferredHistoryWindow(windows);
  const resolvedWindowKey = resolvedWindow?.key ?? '';

  const points = useMemo(() => monitorPoints.map(point => ({
    ...point,
    timestamp: parseDateSafe(point.capturedAt)?.getTime(),
    value: metricValue(point, resolvedMetric, resolvedMetric === 'used' ? resolvedWindow : undefined),
  })), [monitorPoints, resolvedMetric, resolvedWindow]);
  const currencyPoints = points.filter(p => resolvedMetric === 'used' || (p.currency ?? '') === resolvedCurrency);
  const plotPoints = currencyPoints.filter(p => p.timestamp !== undefined).map(p => ({...p, plotValue: p.status === 'healthy' ? p.value : undefined}));
  const chartable = plotPoints.filter(p => p.plotValue !== undefined);
  const first = chartable[0]?.timestamp;
  const last = chartable.at(-1)?.timestamp;
  // Trim only leading/trailing unknowns; keep interior unknown/failure points
  // as gaps. A real timestamp axis preserves time distances between samples.
  const chartData = plotPoints.filter(p => first !== undefined && last !== undefined && p.timestamp! >= first && p.timestamp! <= last);
  const missingPointCount = points.filter(p => p.value === undefined).length;
  const firstChartableAt = chartable[0]?.capturedAt;
  const metricLabel = resolvedMetric === 'used' ? t('used') : resolvedMetric === 'balance' ? t('balance') : resolvedMetric === 'budget' ? t('budget') : t('cycleSpend');
  const metricHeader = resolvedMetric === 'used' ? 'used_percent' : resolvedMetric === 'spend' ? 'cycle_spend' : resolvedMetric;
  const windowLabel = (window: HistoryWindowSelection) => window.allowLegacyScalar
    ? locale === 'zh-CN' ? '旧版主窗口（归属未知）' : 'Legacy primary window (unattributed)' : window.label;

  const exportCsv = () => {
    if (!selected) return;
    const header = ['captured_at', 'status', 'window', 'currency', metricHeader];
    const body = currencyPoints.map(point => [point.capturedAt, point.status, resolvedMetric === 'used' && resolvedWindow ? windowLabel(resolvedWindow) : '', point.currency ?? '', point.value ?? '']);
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
      : currency ? formatMoney(value, currency, locale) : `${value} (${locale === 'zh-CN' ? '币种未知' : 'unknown currency'})`;

  const coverageNote = resolvedMetric === 'used' && resolvedWindow && missingPointCount > 0
    ? locale === 'zh-CN'
      ? `${resolvedWindow.label} 有 ${missingPointCount} 条快照没有该指标的可用值${firstChartableAt ? `；可绘制记录始于 ${formatDateTime(firstChartableAt, locale)}` : ''}。缺失值保持为空，不会补成 0。`
      : `${missingPointCount} snapshot${missingPointCount === 1 ? '' : 's'} lack a usable value for ${resolvedWindow.label}${firstChartableAt ? `; chartable records begin ${formatDateTime(firstChartableAt, locale)}` : ''}. Missing values remain unknown and are never filled with zero.`
    : undefined;

  return (
    <div className="page">
      <section className="page-heading">
        <div><p className="eyebrow">{t('history')}</p><h1>{t('historyTitle')}</h1><p>{t('historySubtitle')}</p></div>
        <div className="page-heading__actions">
          <button className="button button--secondary" onClick={exportCsv} disabled={!currencyPoints.length || paged.loading}><Download size={17} />{t('exportCsv')} · {locale === 'zh-CN' ? '已加载' : 'Loaded'}</button>
          <button className="button button--secondary" onClick={() => void clearSelectedHistory()} disabled={!points.length || clearing}>{clearing ? <span className="spinner spinner--tiny" /> : <Trash2 size={16} />}{locale === 'zh-CN' ? '清除历史' : 'Clear history'}</button>
        </div>
      </section>

      <div className="history-range-controls">
        <label>{locale === 'zh-CN' ? '时间范围' : 'Time range'}
          <select aria-label={locale === 'zh-CN' ? '时间范围' : 'Time range'} value={rangeDays} onChange={event => setRangeDays(Number(event.target.value))}>
            {[7,30,90,365,0].map(days => <option key={days} value={days}>{days ? `${days} ${locale === 'zh-CN' ? '天' : 'days'}` : locale === 'zh-CN' ? '全部历史' : 'All history'}</option>)}
          </select>
        </label>
        <span>{locale === 'zh-CN' ? `已加载 ${points.length} 条；CSV 仅导出已加载的所选指标/币种。` : `${points.length} loaded; CSV exports the loaded selection only.`}</span>
        {paged.loading && <span role="status">{locale === 'zh-CN' ? '加载中…' : 'Loading…'}</span>}
        {paged.error && <span role="alert">{paged.error} <button onClick={paged.hasMore ? () => void paged.loadMore() : paged.retry}>{locale === 'zh-CN' ? '重试' : 'Retry'}</button></span>}
        {paged.hasMore && <button className="button button--secondary" disabled={paged.loading} onClick={() => void paged.loadMore()}>{locale === 'zh-CN' ? '加载更早记录' : 'Load older records'}</button>}
      </div>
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
          {!selected && <div className="empty-chart">{locale === 'zh-CN' ? '暂无活跃监控项' : 'No active monitors'}</div>}
          {selected && (
            <section className="panel chart-panel">
              <header className="chart-panel__header">
                <div><span className="eyebrow">{PROVIDER_MAP[selected.provider].name}</span><h2>{selected.accountName}</h2></div>
                <div className="chart-controls">
                  {resolvedMetric === 'used' && windows.length > 1 && (
                    <select aria-label={t('usageWindow')} value={resolvedWindowKey} onChange={(event) => setWindowId(event.target.value)} className="full-select">
                      {windows.map((window) => <option value={window.key} key={window.key}>{windowLabel(window)}</option>)}
                    </select>
                  )}
                  {selected.monitorType === 'api' && (
                    <select aria-label={t('metric')} value={resolvedMetric} onChange={(event) => setMetric(event.target.value as Metric)} className="full-select">
                      <option value="spend">{t('cycleSpend')}</option>
                      <option value="balance">{t('balance')}</option>
                      <option value="budget">{t('budget')}</option>
                      <option value="used">{t('used')}</option>
                    </select>
                  )}
                  {resolvedMetric !== 'used' && currencies.length > 1 && <select aria-label={locale === 'zh-CN' ? '币种' : 'Currency'} value={resolvedCurrency} onChange={event => setCurrency(event.target.value)}>
                    {currencies.map(c => <option key={c} value={c}>{c || (locale === 'zh-CN' ? '币种未知' : 'Unknown currency')}</option>)}
                  </select>}
                  <div className="chart-current">
                    <span>{metricLabel}</span>
                    <strong>{formatValue(currencyPoints.at(-1)?.value, resolvedCurrency)}</strong>
                  </div>
                </div>
              </header>
              {chartable.length ? (
                <div className="chart-wrap">
                  <ResponsiveContainer width="100%" height="100%">
                    <LineChart data={chartData} margin={{ top: 12, right: 18, left: 0, bottom: 0 }}>
                      <CartesianGrid stroke="var(--border-subtle)" vertical={false} />
                      <XAxis dataKey="timestamp" type="number" scale="time" domain={first === last && first !== undefined ? [first - 60000, first + 60000] : ['dataMin', 'dataMax']} tickFormatter={value => formatDateTime(new Date(value).toISOString(), locale)} stroke="var(--text-muted)" tickLine={false} axisLine={false} fontSize={11} />
                      <YAxis stroke="var(--text-muted)" tickLine={false} axisLine={false} fontSize={11} width={42} domain={resolvedMetric === 'used' ? [0, 100] : ['auto', 'auto']} />
                      <Tooltip
                        contentStyle={{ background: 'var(--surface-raised)', border: '1px solid var(--border)', borderRadius: 12, boxShadow: 'var(--shadow-lg)' }}
                        labelStyle={{ color: 'var(--text-muted)', marginBottom: 6 }}
                        labelFormatter={value => formatDateTime(new Date(Number(value)).toISOString(), locale)}
                        formatter={(value: number) => [formatValue(value, resolvedCurrency), metricLabel]}
                      />
                      <Line type="linear" dataKey="plotValue" stroke={PROVIDER_MAP[selected.provider].accent} strokeWidth={2.5} dot={chartable.length === 1 ? {r: 4} : false} activeDot={{ r: 5, strokeWidth: 0 }} connectNulls={false} />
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
                  <strong>{formatValue(point.value, point.currency)}</strong>
                </div>
              ))}
            </div>
          </section>
        </div>
      </section>
    </div>
  );
}
