import { useMemo, useState } from 'react';
import { Filter, Plus, RefreshCw, Search } from 'lucide-react';
import { MonitorCard } from '../components/MonitorCard';
import { PROVIDERS, PROVIDER_MAP } from '../data/providers';
import { useI18n } from '../lib/i18n';
import type { Monitor, MonitorStatus, MonitorType, ProviderId } from '../types';

const statuses: MonitorStatus[] = ['healthy', 'stale', 'error', 'auth_required', 'rate_limited'];

export function MonitorPage({ type, monitors, refreshingIds, refreshAllPending, showUsagePace, onRefresh, onRefreshAll, onToggleAutoRefresh, onArchive, onAddAccount }: {
  type: MonitorType;
  monitors: Monitor[];
  refreshingIds: Set<string>;
  refreshAllPending: boolean;
  showUsagePace: boolean;
  onRefresh: (id: string) => void;
  onRefreshAll: () => void;
  onToggleAutoRefresh: (id: string, enabled: boolean) => void;
  onArchive: (id: string) => void;
  onAddAccount: () => void;
}) {
  const { t, locale } = useI18n();
  const [search, setSearch] = useState('');
  const [providerFilter, setProviderFilter] = useState<'all' | ProviderId>('all');
  const [statusFilter, setStatusFilter] = useState<'all' | MonitorStatus>('all');

  const pageMonitors = useMemo(() => monitors.filter((monitor) => monitor.monitorType === type && !monitor.archived), [monitors, type]);
  const filtered = useMemo(() => pageMonitors.filter((monitor) => {
    const provider = PROVIDER_MAP[monitor.provider];
    const haystack = `${monitor.accountName} ${monitor.providerIdentity ?? ''} ${monitor.product} ${provider.name} ${provider.nameZh}`.toLowerCase();
    return (providerFilter === 'all' || monitor.provider === providerFilter)
      && (statusFilter === 'all' || monitor.status === statusFilter)
      && haystack.includes(search.trim().toLowerCase());
  }), [pageMonitors, providerFilter, search, statusFilter]);

  const grouped = useMemo(() => PROVIDERS
    .map((provider) => ({ provider, monitors: filtered.filter((monitor) => monitor.provider === provider.id) }))
    .filter((group) => group.monitors.length > 0), [filtered]);

  const healthy = pageMonitors.filter((monitor) => monitor.status === 'healthy').length;
  const attention = pageMonitors.length - healthy;
  const participating = pageMonitors.filter((monitor) => monitor.autoRefresh).length;

  return (
    <div className="page monitor-page">
      <section className="page-heading">
        <div>
          <p className="eyebrow">{t('overview')}</p>
          <h1>{type === 'coding' ? t('coding') : t('api')}</h1>
          <p>{type === 'coding' ? t('codingSubtitle') : t('apiSubtitle')}</p>
        </div>
        <div className="page-heading__actions">
          <button className="button button--secondary" onClick={onRefreshAll} disabled={refreshAllPending || pageMonitors.length === 0}>
            <RefreshCw size={17} className={refreshAllPending ? 'spin' : ''} />
            {refreshAllPending ? t('refreshing') : t('refreshAll')}
          </button>
          <button className="button button--primary" onClick={onAddAccount}><Plus size={17} />{t('addAccount')}</button>
        </div>
      </section>

      <section className="stat-strip">
        <div className="stat-item"><span>{locale === 'zh-CN' ? '监控项' : 'Monitors'}</span><strong>{pageMonitors.length}</strong></div>
        <div className="stat-item stat-item--good"><span>{t('healthy')}</span><strong>{healthy}</strong></div>
        <div className="stat-item stat-item--warn"><span>{locale === 'zh-CN' ? '需要关注' : 'Needs attention'}</span><strong>{attention}</strong></div>
        <div className="stat-item"><span>{t('autoRefresh')}</span><strong>{participating}</strong></div>
      </section>

      <section className="filters-panel">
        <div className="provider-filter" aria-label={t('allProviders')}>
          <button className={providerFilter === 'all' ? 'is-active' : ''} onClick={() => setProviderFilter('all')}>{t('allProviders')} <span>{pageMonitors.length}</span></button>
          {PROVIDERS.map((provider) => {
            const count = pageMonitors.filter((monitor) => monitor.provider === provider.id).length;
            if (!count) return null;
            return <button key={provider.id} className={providerFilter === provider.id ? 'is-active' : ''} onClick={() => setProviderFilter(provider.id)}>{locale === 'zh-CN' ? provider.nameZh : provider.name}<span>{count}</span></button>;
          })}
        </div>
        <div className="filter-row">
          <label className="search-field">
            <Search size={16} />
            <input value={search} onChange={(event) => setSearch(event.target.value)} placeholder={t('searchPlaceholder')} />
          </label>
          <label className="select-field">
            <Filter size={15} />
            <select value={statusFilter} onChange={(event) => setStatusFilter(event.target.value as 'all' | MonitorStatus)}>
              <option value="all">{t('allStatuses')}</option>
              {statuses.map((status) => <option key={status} value={status}>{t(status)}</option>)}
            </select>
          </label>
        </div>
      </section>

      {grouped.length ? grouped.map(({ provider, monitors: providerMonitors }) => (
        <section className="provider-section" key={provider.id}>
          <header className="provider-section__header">
            <div><span className="provider-dot" style={{ background: provider.accent }} /><h2>{locale === 'zh-CN' ? provider.nameZh : provider.name}</h2><span>{providerMonitors.length}</span></div>
            <span className="provider-section__line" />
          </header>
          <div className="monitor-grid">
            {providerMonitors.map((monitor) => (
              <MonitorCard
                key={monitor.id}
                monitor={monitor}
                refreshing={refreshingIds.has(monitor.id)}
                showUsagePace={showUsagePace}
                onRefresh={() => onRefresh(monitor.id)}
                onToggleAutoRefresh={(enabled) => onToggleAutoRefresh(monitor.id, enabled)}
                onArchive={() => onArchive(monitor.id)}
              />
            ))}
          </div>
        </section>
      )) : (
        <div className="empty-state">
          <div className="empty-state__icon"><Search size={24} /></div>
          <h2>{t('empty')}</h2>
          <p>{t('emptyHint')}</p>
          <button className="button button--primary" onClick={onAddAccount}><Plus size={17} />{t('addAccount')}</button>
        </div>
      )}
    </div>
  );
}
