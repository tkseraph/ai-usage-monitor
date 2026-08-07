import { useMemo, useState } from 'react';
import { Download, History as HistoryIcon, Trash2 } from 'lucide-react';
import { CartesianGrid, Line, LineChart, ResponsiveContainer, Tooltip, XAxis, YAxis } from 'recharts';
import { ProviderMark, StatusBadge } from '../components/Primitives';
import { PROVIDER_MAP } from '../data/providers';
import { formatDateTime, formatMoney } from '../lib/format';
import { useI18n } from '../lib/i18n';
import type { HistoryPoint, Monitor } from '../types';

export function HistoryPage({ monitors, history, onClearHistory }: { monitors: Monitor[]; history: HistoryPoint[]; onClearHistory: (monitorId: string) => Promise<void> }) {
  const { t, locale } = useI18n();
  const available = monitors;
  const [selectedId, setSelectedId] = useState(available[0]?.id ?? '');
  const [clearing, setClearing] = useState(false);
  const selected = available.find((monitor) => monitor.id === selectedId) ?? available[0];
  const points = useMemo(() => history
    .filter((point) => point.monitorId === selected?.id)
    .sort((a, b) => new Date(a.capturedAt).getTime() - new Date(b.capturedAt).getTime())
    .map((point) => ({
      ...point,
      label: new Intl.DateTimeFormat(locale, { month: '2-digit', day: '2-digit' }).format(new Date(point.capturedAt)),
      value: selected?.monitorType === 'coding'
        ? (point.remainingPercent === undefined ? undefined : 100 - point.remainingPercent)
        : point.balance,
    })), [history, locale, selected]);

  const exportCsv = () => {
    if (!selected) return;
    const rows = [['captured_at', 'status', selected.monitorType === 'coding' ? 'used_percent' : 'balance'], ...points.map((point) => [point.capturedAt, point.status, point.value ?? ''])];
    const blob = new Blob([rows.map((row) => row.join(',')).join('\n')], { type: 'text/csv;charset=utf-8' });
    const url = URL.createObjectURL(blob);
    const anchor = document.createElement('a');
    anchor.href = url;
    anchor.download = `${selected.provider}-${selected.accountName.replace(/\s+/g, '-')}-history.csv`;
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

  return (
    <div className="page">
      <section className="page-heading">
        <div><p className="eyebrow">{t('history')}</p><h1>{t('historyTitle')}</h1><p>{t('historySubtitle')}</p></div>
        <div className="page-heading__actions">
          <button className="button button--secondary" onClick={exportCsv} disabled={!points.length}><Download size={17} />{t('exportCsv')}</button>
          <button className="button button--secondary" onClick={() => void clearSelectedHistory()} disabled={!points.length || clearing}>{clearing ? <span className="spinner spinner--tiny" /> : <Trash2 size={16} />}{locale === 'zh-CN' ? '清除历史' : 'Clear history'}</button>
        </div>
      </section>

      <section className="history-layout">
        <aside className="history-sidebar panel">
          <label className="field-label" htmlFor="history-monitor">{t('selectMonitor')}</label>
          <select id="history-monitor" value={selected?.id ?? ''} onChange={(event) => setSelectedId(event.target.value)} className="full-select">
            {available.map((monitor) => <option value={monitor.id} key={monitor.id}>{PROVIDER_MAP[monitor.provider].name} · {monitor.accountName}{monitor.archived ? ` · ${locale === 'zh-CN' ? '已归档' : 'Archived'}` : ''}</option>)}
          </select>
          <div className="history-account-list">
            {available.map((monitor) => (
              <button key={monitor.id} className={monitor.id === selected?.id ? 'is-active' : ''} onClick={() => setSelectedId(monitor.id)}>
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
                <div className="chart-current">
                  <span>{selected.monitorType === 'coding' ? t('used') : selected.billingMode === 'prepaid' ? t('balance') : t('cycleSpend')}</span>
                  <strong>{selected.monitorType === 'coding'
                    ? (selected.usageWindows[0]?.remainingPercent === undefined ? '—' : `${100 - (selected.usageWindows[0]?.remainingPercent ?? 0)}%`)
                    : formatMoney(selected.balance ?? selected.cycleSpend, selected.currency, locale)}</strong>
                </div>
              </header>
              {points.length ? (
                <div className="chart-wrap">
                  <ResponsiveContainer width="100%" height="100%">
                    <LineChart data={points} margin={{ top: 12, right: 18, left: 0, bottom: 0 }}>
                      <CartesianGrid stroke="var(--border-subtle)" vertical={false} />
                      <XAxis dataKey="label" stroke="var(--text-muted)" tickLine={false} axisLine={false} fontSize={11} />
                      <YAxis stroke="var(--text-muted)" tickLine={false} axisLine={false} fontSize={11} width={42} domain={selected.monitorType === 'coding' ? [0, 100] : ['auto', 'auto']} />
                      <Tooltip
                        contentStyle={{ background: 'var(--surface-raised)', border: '1px solid var(--border)', borderRadius: 12, boxShadow: 'var(--shadow-lg)' }}
                        labelStyle={{ color: 'var(--text-muted)', marginBottom: 6 }}
                        formatter={(value: number) => [selected.monitorType === 'coding' ? `${value.toFixed(0)}%` : formatMoney(value, selected.currency, locale), selected.monitorType === 'coding' ? t('used') : t('balance')]}
                      />
                      <Line type="monotone" dataKey="value" stroke={PROVIDER_MAP[selected.provider].accent} strokeWidth={2.5} dot={false} activeDot={{ r: 5, strokeWidth: 0 }} connectNulls />
                    </LineChart>
                  </ResponsiveContainer>
                </div>
              ) : <div className="empty-chart"><HistoryIcon size={24} /><span>{t('noHistory')}</span></div>}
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
                  <strong>{point.value === undefined ? '—' : selected?.monitorType === 'coding' ? `${Math.round(point.value)}%` : formatMoney(point.value, selected?.currency, locale)}</strong>
                </div>
              ))}
            </div>
          </section>
        </div>
      </section>
    </div>
  );
}
