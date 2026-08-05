import { useMemo, useState } from 'react';
import { Archive, Bell, BellOff, KeyRound, Link2, Plus, RefreshCw, RotateCcw, Trash2, Unplug, Users } from 'lucide-react';
import { ProviderMark, SourceBadge, StatusBadge, Switch } from '../components/Primitives';
import { PROVIDERS, PROVIDER_MAP } from '../data/providers';
import { useI18n } from '../lib/i18n';
import type { AuthorizationConnection, ConnectionMethod, Monitor } from '../types';

const methodLabel = (method: ConnectionMethod, zh: boolean) => {
  const labels: Record<ConnectionMethod, [string, string]> = {
    manual: ['安全存储', 'Secure storage'],
    detected_cli: ['本地 CLI 引用', 'Local CLI reference'],
    oauth_app: ['应用管理的 OAuth', 'App-managed OAuth'],
    oauth_cli: ['官方 CLI OAuth', 'Official CLI OAuth'],
    reauthorize: ['需要重新授权', 'Reauthorization required'],
  };
  return labels[method][zh ? 0 : 1];
};

export function AccountsPage({ monitors, connections, onAdd, onToggleAutoRefresh, onArchive, onDelete, onDeleteConnection, onReauthorize, onConfigureAlerts }: {
  monitors: Monitor[];
  connections: AuthorizationConnection[];
  onAdd: () => void;
  onToggleAutoRefresh: (id: string, enabled: boolean) => void;
  onArchive: (id: string, archived: boolean) => void;
  onDelete: (id: string) => void;
  onDeleteConnection: (connection: AuthorizationConnection) => void;
  onReauthorize: (monitor: Monitor) => void;
  onConfigureAlerts: (monitor: Monitor) => void;
}) {
  const { t, locale } = useI18n();
  const zh = locale === 'zh-CN';
  const [view, setView] = useState<'monitors' | 'connections'>('monitors');
  const [archiveTab, setArchiveTab] = useState<'active' | 'archived'>('active');
  const list = monitors.filter((monitor) => monitor.archived === (archiveTab === 'archived'));
  const groupedConnections = useMemo(() => PROVIDERS.map((provider) => ({
    provider,
    items: connections.filter((connection) => connection.provider === provider.id),
  })).filter((group) => group.items.length > 0), [connections]);

  return (
    <div className="page">
      <section className="page-heading">
        <div><p className="eyebrow">{t('accounts')}</p><h1>{t('accountManagement')}</h1><p>{zh ? '分别管理监控项与可复用授权连接。删除监控项不会自动删除共享连接。' : 'Manage monitors and reusable authorization connections separately. Deleting a monitor never removes its shared connection.'}</p></div>
        <button className="button button--primary" onClick={onAdd}><Plus size={17} />{t('addAccount')}</button>
      </section>

      <section className="accounts-panel panel">
        <div className="accounts-view-tabs">
          <button className={view === 'monitors' ? 'is-active' : ''} onClick={() => setView('monitors')}><Users size={15} />{zh ? '监控项' : 'Monitors'}<span>{monitors.length}</span></button>
          <button className={view === 'connections' ? 'is-active' : ''} onClick={() => setView('connections')}><Link2 size={15} />{zh ? '授权连接' : 'Connections'}<span>{connections.length}</span></button>
        </div>

        {view === 'monitors' ? <>
          <div className="segmented-tabs segmented-tabs--subtle">
            <button className={archiveTab === 'active' ? 'is-active' : ''} onClick={() => setArchiveTab('active')}>{t('active')} <span>{monitors.filter((monitor) => !monitor.archived).length}</span></button>
            <button className={archiveTab === 'archived' ? 'is-active' : ''} onClick={() => setArchiveTab('archived')}>{t('archived')} <span>{monitors.filter((monitor) => monitor.archived).length}</span></button>
          </div>

          <div className="accounts-table" role="table">
            <div className="accounts-table__head" role="row">
              <span>{zh ? '账号' : 'Account'}</span><span>Provider</span><span>{t('monitorType')}</span><span>{zh ? '授权连接' : 'Connection'}</span><span>{t('autoRefresh')}</span><span />
            </div>
            {list.map((monitor) => (
              <div className="accounts-table__row" role="row" key={monitor.id}>
                <div className="account-cell"><ProviderMark provider={monitor.provider} /><span><strong>{monitor.accountName}</strong><small>{monitor.providerIdentity ?? monitor.product}</small></span></div>
                <div><strong>{zh ? PROVIDER_MAP[monitor.provider].nameZh : PROVIDER_MAP[monitor.provider].name}</strong><small>{monitor.product}</small></div>
                <div><span className="type-pill">{monitor.monitorType === 'coding' ? t('coding') : t('api')}</span><StatusBadge status={monitor.status} /></div>
                <div className="credential-cell"><SourceBadge kind={monitor.sourceKind} label={monitor.sourceLabel} /><span title={monitor.credentialSource}>{monitor.credentialSource ?? monitor.sourceLabel}</span></div>
                <div><Switch checked={monitor.autoRefresh} onChange={(enabled) => onToggleAutoRefresh(monitor.id, enabled)} label={t('participate')} compact disabled={monitor.archived} /></div>
                <div className="row-actions">
                  {monitor.archived ? (
                    <>
                      <button className="icon-button" onClick={() => onArchive(monitor.id, false)} title={t('restore')}><RotateCcw size={16} /></button>
                      <button className="icon-button icon-button--danger" onClick={() => onDelete(monitor.id)} title={t('permanentDelete')}><Trash2 size={16} /></button>
                    </>
                  ) : <>
                    <button className="icon-button" onClick={() => onConfigureAlerts(monitor)} title={zh ? '配置通知规则' : 'Configure notification rules'}>{monitor.alertRule.enabled ? <Bell size={16} /> : <BellOff size={16} />}</button>
                    <button className="icon-button" onClick={() => onReauthorize(monitor)} title={zh ? '重新授权或切换连接' : 'Reauthorize or switch connection'}><KeyRound size={16} /></button>
                    <button className="icon-button" onClick={() => onArchive(monitor.id, true)} title={t('archive')}><Archive size={16} /></button>
                  </>}
                </div>
              </div>
            ))}
            {!list.length && <div className="table-empty"><KeyRound size={24} /><span>{archiveTab === 'active' ? t('empty') : zh ? '没有已归档监控项' : 'No archived monitors'}</span></div>}
          </div>
        </> : (
          <div className="connections-view">
            <div className="connections-explainer"><Link2 size={17} /><span>{zh ? '授权连接拥有独立生命周期，可被一个或多个兼容监控项复用。仅在没有监控项引用时才能从本机移除。' : 'Connections have an independent lifecycle and may serve one or more compatible monitors. A connection can be removed locally only when nothing references it.'}</span></div>
            {groupedConnections.map(({ provider, items }) => (
              <section className="connection-provider-group" key={provider.id}>
                <header><ProviderMark provider={provider.id} size="sm" /><strong>{zh ? provider.nameZh : provider.name}</strong><span>{items.length}</span></header>
                <div className="connection-card-grid">
                  {items.map((connection) => {
                    const linked = monitors.filter((monitor) => monitor.connectionId === connection.id);
                    const reconnectTarget = linked.find((monitor) => !monitor.archived) ?? linked[0];
                    return (
                      <article className="connection-card" key={connection.id}>
                        <div className="connection-card__top"><div><span className={`connection-status-dot connection-status-dot--${connection.status}`} /><strong>{connection.providerIdentity ?? connection.label}</strong></div><span className={`connection-status-pill connection-status-pill--${connection.status}`}>{connection.status === 'active' ? (zh ? '可用' : 'Active') : (zh ? '需要授权' : 'Auth required')}</span></div>
                        <p>{connection.label}</p>
                        <div className="connection-card__meta"><span>{methodLabel(connection.method, zh)}</span><span><Users size={13} />{zh ? `${connection.linkedMonitorCount} 个监控项` : `${connection.linkedMonitorCount} monitors`}</span></div>
                        <div className="connection-card__actions">
                          {reconnectTarget && <button className="button button--ghost button--small" onClick={() => onReauthorize(reconnectTarget)}><RefreshCw size={14} />{zh ? '重新连接' : 'Reconnect'}</button>}
                          <button className="button button--ghost button--small button--danger-text" disabled={connection.linkedMonitorCount > 0} title={connection.linkedMonitorCount > 0 ? (zh ? '请先删除引用监控项或将它们切换到其他连接' : 'Delete linked monitors or switch them to another connection first') : undefined} onClick={() => onDeleteConnection(connection)}><Unplug size={14} />{zh ? '移除本机连接' : 'Remove locally'}</button>
                        </div>
                      </article>
                    );
                  })}
                </div>
              </section>
            ))}
            {!connections.length && <div className="table-empty"><Link2 size={24} /><span>{zh ? '没有授权连接' : 'No authorization connections'}</span></div>}
          </div>
        )}
      </section>
    </div>
  );
}
