import { useMemo, useState } from 'react';
import { Download, History as HistoryIcon, Trash2 } from 'lucide-react';
import { CartesianGrid, Line, LineChart, ResponsiveContainer, Tooltip, XAxis, YAxis } from 'recharts';
import { ProviderMark, StatusBadge } from '../components/Primitives';
import { PROVIDER_MAP } from '../data/providers';
import { formatDateTime, formatMoney, parseDateSafe } from '../lib/format';
import { useI18n } from '../lib/i18n';
import type { HistoryPoint, Monitor, UsageWindow } from '../types';

export type Metric = 'used' | 'balance' | 'spend';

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
export function metricValue(point: HistoryPoint, metric: Metric, windowId: string | undefined): number | undefined {
  if (metric === 'balance') return point.balance;
  if (metric === 'spend') return point.cycleSpend;
  // used percent: prefer the full window set, fall back to the legacy scalar.
  const windows = point.usageWindows ?? [];
  const window: UsageWindow | undefined = windowId
    ? windows.find((item) => item.id === windowId)
    : windows[0];
  const remaining = window?.remainingPercent ?? (windowId ? undefined : point.remainingPercent);
  return remaining === undefined ? undefined : 100 - remaining;
}

export function HistoryPage({ monitors, history, onClearHistory }: { monitors: Monitor[]; history: HistoryPoint[]; onClearHistory: (monitorId: string) => Promise<void> }) {
  const { t, locale } = useI18n();
  const available = monitors;
  const [selectedId, setSelectedId] = useState(available[0]?.id ?? '');
  const [metric, setMetric] = useState<Metric | ''>('');
  const [windowId, setWindowId] = useState<string>('');
  const [clearing, setClearing] = useState(false);
  const selected = available.find((monitor) => monitor.id === selectedId) ?? available[0];

  const monitorPoints = useMemo(() => history
    .filter((point) => point.monitorId === selected?.id)
    .sort((a, b) => (parseDateSafe(a.capturedAt)?.getTime() ?? 0) - (parseDateSafe(b.capturedAt)?.getTime() ?? 0)),
    [history, selected?.id]);

  // Available usage windows across this monitor's history (for the picker).
  const windows = useMemo(() => {
    const seen = new Map<string, string>();
    for (const point of monitorPoints) {
      for (const window of point.usageWindows ?? []) seen.set(window.id, window.label);
    }
    return [...seen.entries()].map(([id, label]) => ({ id, label }));
  }, [monitorPoints]);

  const resolvedMetric: Metric = metric || (selected?.monitorType === 'coding'
    ? 'used'
    : selected?.billingMode === 'prepaid'
      ? 'balance'
      : 'spend');
  const resolvedWindowId = windowId || windows[0]?.id || '';

  const points = useMemo(() => monitorPoints.map((point) => ({
    ...point,
    label: (() => {
      const date = parseDateSafe(point.capturedAt);
      return date ? new Intl.DateTimeFormat(locale, { month: '2-digit', day: '2-digit' }).format(date) : '—';
    })(),
    value: metricValue(point, resolvedMetric, resolvedMetric === 'used' ? resolvedWindowId : undefined),
  })), [monitorPoints, locale, resolvedMetric, resolvedWindowId]);

  // Only treat the series as chartable when at least one point has a real value;
  // a row of undefined values must not render an empty axis.
  const chartable = points.filter((point) => point.value !== undefined);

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
            {available.map((monitor) => <option value={monitor.id} key={monitor.id}>{PROVIDER_MAP[monitor.provider].name} · {monitor.accountName}{monitor.archived ? ` · ${locale === 'zh-CN' ? '已归档' : 'Archived'}` : ''}</option>)}
          </select>
          <div className="history-account-list">
            {available.map((monitor) => (
              <button key={monitor.id} className={monitor.id === selected?.id ? 'is-active' : ''} onClick={() => { setSelectedId(monitor.id); setMetric(''); setWindowId(''); }}>
                <ProviderMark provider={monitor.provider} size="sm" />
                <span><strong>{monitor.accountName}</strong><small>{monitor.product}{monitor.archived ? ` · ${locale === 'zh-CN' ? '已归档' : 'Archived'}` : ''}</small></span>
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
                    <select aria-label={t('usageWindow')} value={resolvedWindowId} onChange={(event) => setWindowId(event.target.value)} className="full-select">
                      {windows.map((window) => <option value={window.id} key={window.id}>{window.label}</option>)}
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
                    <LineChart data={points} margin={{ top: 12, right: 18, left: 0, bottom: 0 }}>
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
