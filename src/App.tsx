import { lazy, Suspense, useCallback, useEffect, useMemo, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import clsx from 'clsx';
import { BarChart3, Code2, KeyRound, Moon, PanelLeftClose, PanelLeftOpen, Plus, Settings as SettingsIcon, Sun, WalletCards } from 'lucide-react';
import { AddMonitorModal } from './components/AddMonitorModal';
import { AlertRuleModal } from './components/AlertRuleModal';
import { ConfirmationModal } from './components/ConfirmationModal';
import { ReauthorizeModal } from './components/ReauthorizeModal';
import { Switch } from './components/Primitives';
import { DEFAULT_SETTINGS } from './data/demo';
import { backend, isTauriRuntime } from './lib/backend';
import { ensureNotificationPermission, notificationPermission, sendTestNotification, type LocalNotificationPermission } from './lib/notifications';
import { checkForAppUpdate, currentAppVersion, installAvailableUpdate, type AppUpdateState } from './lib/updater';
import { useI18n } from './lib/i18n';
import { AccountsPage } from './pages/AccountsPage';
import { MonitorPage } from './pages/MonitorPage';
import { SettingsPage } from './pages/SettingsPage';
import type { AlertRule, AppSettings, AuthorizationConnection, HistoryPoint, Monitor, MonitorType, PageId } from './types';

const HistoryPage = lazy(() => import('./pages/HistoryPage').then((module) => ({ default: module.HistoryPage })));

const navItems: { id: PageId; icon: typeof Code2; label: string; mobileLabel?: string }[] = [
  { id: 'coding', icon: Code2, label: 'coding' },
  { id: 'api', icon: WalletCards, label: 'api' },
  { id: 'history', icon: BarChart3, label: 'history' },
  { id: 'accounts', icon: KeyRound, label: 'accounts', mobileLabel: 'accountsShort' },
  { id: 'settings', icon: SettingsIcon, label: 'settings' },
];

function resolveTheme(theme: AppSettings['theme']) {
  if (theme !== 'system') return theme;
  return window.matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light';
}

export default function App() {
  const { t, locale, setLocale } = useI18n();
  const [page, setPage] = useState<PageId>('coding');
  const [monitors, setMonitors] = useState<Monitor[]>([]);
  const [connections, setConnections] = useState<AuthorizationConnection[]>([]);
  const [history, setHistory] = useState<HistoryPoint[]>([]);
  const [settings, setSettings] = useState<AppSettings>(DEFAULT_SETTINGS);
  const [loading, setLoading] = useState(true);
  const [refreshingIds, setRefreshingIds] = useState<Set<string>>(new Set());
  const [refreshAllType, setRefreshAllType] = useState<MonitorType | null>(null);
  const [addType, setAddType] = useState<MonitorType | undefined>();
  const [addOpen, setAddOpen] = useState(false);
  const [reauthorizingMonitor, setReauthorizingMonitor] = useState<Monitor | null>(null);
  const [alertRuleMonitor, setAlertRuleMonitor] = useState<Monitor | null>(null);
  const [deleteMonitorTarget, setDeleteMonitorTarget] = useState<Monitor | null>(null);
  const [deletingMonitor, setDeletingMonitor] = useState(false);
  const [sidebarCollapsed, setSidebarCollapsed] = useState(false);
  const [toast, setToast] = useState('');
  const [appVersion, setAppVersion] = useState('0.1.0');
  const [updateState, setUpdateState] = useState<AppUpdateState>({ status: 'idle' });
  const [notificationPermissionState, setNotificationPermissionState] = useState<LocalNotificationPermission>('unknown');

  const checkUpdates = useCallback(async (manual = true) => {
    setUpdateState((current) => ({ ...current, status: 'checking', message: undefined }));
    const result = await checkForAppUpdate();
    setUpdateState(result);
    if (result.status === 'available') {
      setToast(locale === 'zh-CN' ? `发现新版本 ${result.version}，请在设置中确认安装` : `Version ${result.version} is available; review it in Settings`);
    } else if (manual && result.status === 'up_to_date') {
      setToast(locale === 'zh-CN' ? '当前已是最新版本' : 'You are up to date');
    } else if (manual && (result.status === 'error' || result.status === 'unavailable')) {
      setToast(result.message ?? (locale === 'zh-CN' ? '无法检查更新' : 'Could not check for updates'));
    }
  }, [locale]);

  const installUpdate = useCallback(async () => {
    if (updateState.status !== 'available') return;
    const confirmed = window.confirm(locale === 'zh-CN'
      ? `下载并安装 AI 用量监控 ${updateState.version}？更新包会先验证数字签名，安装后需要重新启动应用。`
      : `Download and install AI Usage Monitor ${updateState.version}? The package is signature-verified first, and the app must be restarted afterward.`);
    if (!confirmed) return;
    const result = await installAvailableUpdate(setUpdateState);
    setUpdateState(result);
    if (result.status === 'installed') {
      setToast(locale === 'zh-CN' ? '签名更新已安装，请重新启动应用' : 'Signed update installed; restart the app to finish');
    } else if (result.status === 'error') {
      setToast(result.message ?? (locale === 'zh-CN' ? '更新安装失败' : 'Update installation failed'));
    }
  }, [locale, updateState]);

  const reload = useCallback(async () => {
    const [monitorData, connectionData, historyData] = await Promise.all([
      backend.listMonitors(true),
      backend.listConnections(),
      backend.listHistory(),
    ]);
    setMonitors(monitorData);
    setConnections(connectionData);
    setHistory(historyData);
  }, []);

  useEffect(() => {
    Promise.all([backend.listMonitors(true), backend.listConnections(), backend.listHistory(), backend.getSettings(), currentAppVersion(), notificationPermission()])
      .then(([monitorData, connectionData, historyData, appSettings, version, permission]) => {
        setMonitors(monitorData);
        setConnections(connectionData);
        setHistory(historyData);
        setSettings(appSettings);
        setAppVersion(version);
        setNotificationPermissionState(permission);
        if (appSettings.language === 'zh-CN' || appSettings.language === 'en') setLocale(appSettings.language);
      })
      .catch((error) => setToast(String(error)))
      .finally(() => setLoading(false));
  }, [setLocale]);

  useEffect(() => {
    if (loading || !settings.updateChecksEnabled || !isTauriRuntime()) return;
    const timer = window.setTimeout(() => { void checkUpdates(false); }, 45_000);
    return () => window.clearTimeout(timer);
  }, [checkUpdates, loading, settings.updateChecksEnabled]);

  useEffect(() => {
    if (!isTauriRuntime()) return;
    let disposed = false;
    let unlisten: (() => void) | undefined;
    void listen('monitors-updated', () => { void reload(); }).then((stop) => {
      if (disposed) stop(); else unlisten = stop;
    });
    return () => { disposed = true; unlisten?.(); };
  }, [reload]);

  useEffect(() => {
    const apply = () => {
      const resolved = resolveTheme(settings.theme);
      document.documentElement.dataset.theme = resolved;
      document.querySelector('meta[name="theme-color"]')?.setAttribute('content', resolved === 'dark' ? '#111113' : '#f5f5f7');
    };
    apply();
    const media = window.matchMedia('(prefers-color-scheme: dark)');
    media.addEventListener('change', apply);
    return () => media.removeEventListener('change', apply);
  }, [settings.theme]);

  useEffect(() => {
    if (isTauriRuntime() || !settings.autoRefreshEnabled) return;
    const timer = window.setInterval(() => {
      const now = Date.now();
      const eligible = monitors.filter((monitor) => !monitor.archived
        && monitor.autoRefresh
        && (!monitor.nextRetryAt || new Date(monitor.nextRetryAt).getTime() <= now)
        && (!monitor.lastAttemptAt || now - new Date(monitor.lastAttemptAt).getTime() >= settings.refreshIntervalMinutes * 60_000));
      eligible.forEach((monitor) => void refreshOne(monitor.id));
    }, 60_000);
    return () => window.clearInterval(timer);
  }, [monitors, settings.autoRefreshEnabled, settings.refreshIntervalMinutes]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    if (!toast) return;
    const timer = window.setTimeout(() => setToast(''), 3200);
    return () => window.clearTimeout(timer);
  }, [toast]);

  const refreshOne = async (id: string) => {
    setRefreshingIds((current) => new Set(current).add(id));
    try {
      const refreshed = await backend.refreshMonitor(id);
      setMonitors((current) => current.map((monitor) => monitor.id === id ? refreshed : monitor));
      const [nextHistory, nextConnections] = await Promise.all([backend.listHistory(), backend.listConnections()]);
      setHistory(nextHistory);
      setConnections(nextConnections);
    } catch (error) {
      setToast(error instanceof Error ? error.message : String(error));
      await reload();
    } finally {
      setRefreshingIds((current) => { const next = new Set(current); next.delete(id); return next; });
    }
  };

  const refreshAll = async (type: MonitorType) => {
    setRefreshAllType(type);
    const targets = monitors.filter((monitor) => monitor.monitorType === type && !monitor.archived).map((monitor) => monitor.id);
    setRefreshingIds((current) => new Set([...current, ...targets]));
    try {
      const result = await backend.refreshAll(type);
      await reload();
      const { updated, skipped, failed } = result;
      if (skipped.length > 0 || failed.length > 0) {
        const parts = [
          `${updated.length} ${locale === 'zh-CN' ? '已刷新' : 'refreshed'}`,
          skipped.length > 0 ? `${skipped.length} ${locale === 'zh-CN' ? '已跳过' : 'skipped'}` : '',
          failed.length > 0 ? `${failed.length} ${locale === 'zh-CN' ? '失败' : 'failed'}` : '',
        ].filter(Boolean);
        setToast(parts.join(' · '));
      }
    } catch (error) {
      setToast(error instanceof Error ? error.message : String(error));
      await reload();
    } finally {
      setRefreshAllType(null);
      setRefreshingIds((current) => { const next = new Set(current); targets.forEach((id) => next.delete(id)); return next; });
    }
  };

  const clearHistory = async (monitorId: string) => {
    try {
      const deleted = await backend.clearHistory(monitorId);
      await reload();
      setToast(locale === 'zh-CN' ? `已清除 ${deleted} 条本地历史快照` : `Cleared ${deleted} local history snapshots`);
    } catch (error) {
      setToast(error instanceof Error ? error.message : String(error));
    }
  };

  const toggleAuto = async (id: string, enabled: boolean) => {
    setMonitors((current) => current.map((monitor) => monitor.id === id ? { ...monitor, autoRefresh: enabled } : monitor));
    try { await backend.setMonitorAutoRefresh(id, enabled); } catch (error) { setToast(String(error)); await reload(); }
  };

  const saveAlertRule = async (id: string, rule: AlertRule) => {
    const saved = await backend.setMonitorAlertRule({ id, rule });
    setMonitors((current) => current.map((monitor) => monitor.id === id ? saved : monitor));
    setAlertRuleMonitor(null);
    setToast(locale === 'zh-CN' ? '通知规则已保存' : 'Notification rules saved');
  };

  const archive = async (id: string, archived = true) => {
    await backend.archiveMonitor(id, archived);
    await reload();
    setToast(archived ? (locale === 'zh-CN' ? '监控项已归档' : 'Monitor archived') : (locale === 'zh-CN' ? '监控项已恢复' : 'Monitor restored'));
  };

  const requestDeleteMonitor = (id: string) => {
    const target = monitors.find((monitor) => monitor.id === id);
    if (!target) {
      setToast(locale === 'zh-CN' ? '找不到此监控项' : 'Monitor not found');
      return;
    }
    if (!target.archived) {
      setToast(locale === 'zh-CN' ? '请先归档监控项，再执行永久删除' : 'Archive the monitor before deleting it permanently');
      return;
    }
    setDeleteMonitorTarget(target);
  };

  const deleteMonitor = async () => {
    if (!deleteMonitorTarget || deletingMonitor) return;
    setDeletingMonitor(true);
    try {
      await backend.deleteMonitor(deleteMonitorTarget.id);
      setDeleteMonitorTarget(null);
      await reload();
      setToast(locale === 'zh-CN' ? '监控项及其本地历史已永久删除；授权连接已保留' : 'Monitor and local history deleted; authorization connection preserved');
    } catch (error) {
      setToast(error instanceof Error ? error.message : String(error));
    } finally {
      setDeletingMonitor(false);
    }
  };

  const deleteConnection = async (connection: AuthorizationConnection) => {
    const confirmed = window.confirm(locale === 'zh-CN'
      ? '从本机移除此授权连接？这不会声称撤销厂商端 OAuth，也不会修改任何 CLI 原始凭证。'
      : 'Remove this authorization connection locally? This does not claim remote OAuth revocation and never modifies a source CLI credential.');
    if (!confirmed) return;
    try {
      await backend.deleteConnection(connection.id);
      await reload();
      setToast(locale === 'zh-CN' ? '授权连接已从本机移除' : 'Authorization connection removed locally');
    } catch (error) {
      setToast(error instanceof Error ? error.message : String(error));
    }
  };

  const toggleNotifications = async (enabled: boolean) => {
    if (!enabled) {
      await saveSettings({ ...settings, notificationsEnabled: false });
      return;
    }
    const permission = await ensureNotificationPermission();
    setNotificationPermissionState(permission);
    if (permission !== 'granted') {
      await saveSettings({ ...settings, notificationsEnabled: false });
      setToast(permission === 'denied'
        ? (locale === 'zh-CN' ? '系统通知权限被拒绝，请在系统设置中允许后重试' : 'Notification permission was denied; enable it in system settings and try again')
        : (locale === 'zh-CN' ? '当前环境无法使用系统通知' : 'System notifications are unavailable in this environment'));
      return;
    }
    await saveSettings({ ...settings, notificationsEnabled: true });
    setToast(locale === 'zh-CN' ? '本地通知已启用' : 'Local notifications enabled');
  };

  const testNotification = async () => {
    try {
      await sendTestNotification(locale);
      setNotificationPermissionState('granted');
      setToast(locale === 'zh-CN' ? '已发送测试通知' : 'Test notification sent');
    } catch (error) {
      setToast(error instanceof Error ? error.message : String(error));
    }
  };

  const saveSettings = async (next: AppSettings) => {
    setSettings(next);
    try {
      const saved = await backend.saveSettings(next);
      setSettings(saved);
    } catch (error) {
      setToast(String(error));
      setSettings(await backend.getSettings().catch(() => settings));
    }
  };

  const exportBackup = async () => {
    try {
      const result = await backend.exportBackup();
      if (result.canceled) return;
      setToast(locale === 'zh-CN'
        ? `已导出 ${result.monitorCount} 个监控项和 ${result.historyCount} 条历史记录（不含凭证）`
        : `Exported ${result.monitorCount} monitors and ${result.historyCount} history points without credentials`);
    } catch (error) {
      setToast(error instanceof Error ? error.message : String(error));
    }
  };

  const exportDiagnostics = async () => {
    try {
      const result = await backend.exportDiagnostics();
      if (result.canceled) return;
      setToast(locale === 'zh-CN'
        ? `已导出脱敏诊断：${result.monitorCount} 个监控项、${result.snapshotCount} 条快照（不含账号名、用量值或凭证）`
        : `Exported redacted diagnostics for ${result.monitorCount} monitors and ${result.snapshotCount} snapshots without account names, usage values, or credentials`);
    } catch (error) {
      setToast(error instanceof Error ? error.message : String(error));
    }
  };

  const importBackup = async () => {
    const confirmed = window.confirm(locale === 'zh-CN'
      ? '导入的监控项不会包含凭证，导入后必须重新授权。现有同 ID 监控项不会被覆盖。继续吗？'
      : 'Imported monitors contain no credentials and must be reauthorized. Existing monitor IDs will not be overwritten. Continue?');
    if (!confirmed) return;
    try {
      const result = await backend.importBackup();
      if (result.canceled) return;
      const importedSettings = await backend.getSettings();
      setSettings(importedSettings);
      if (importedSettings.language === 'zh-CN' || importedSettings.language === 'en') setLocale(importedSettings.language);
      await reload();
      setToast(locale === 'zh-CN'
        ? `已导入 ${result.importedMonitorCount} 个监控项和 ${result.importedHistoryCount} 条历史记录；跳过 ${result.skippedMonitorCount} 个现有项`
        : `Imported ${result.importedMonitorCount} monitors and ${result.importedHistoryCount} history points; skipped ${result.skippedMonitorCount} existing monitors`);
    } catch (error) {
      setToast(error instanceof Error ? error.message : String(error));
    }
  };

  const openAdd = (type?: MonitorType) => { setAddType(type); setAddOpen(true); };
  const activeCount = useMemo(() => monitors.filter((monitor) => !monitor.archived).length, [monitors]);

  if (loading) {
    return <div className="app-loading"><div className="app-logo app-logo--large"><span>U</span></div><span className="spinner" /><p>{locale === 'zh-CN' ? '正在打开本地监控数据库…' : 'Opening local monitor database…'}</p></div>;
  }

  return (
    <div className={clsx('app-shell', sidebarCollapsed && 'app-shell--collapsed')}>
      <aside className="sidebar">
        <div className="sidebar__brand">
          <div className="app-logo"><span>U</span></div>
          {!sidebarCollapsed && <div><strong>{t('appName')}</strong><small>LOCAL DESKTOP</small></div>}
        </div>
        <button className="sidebar-collapse" onClick={() => setSidebarCollapsed((value) => !value)} title={sidebarCollapsed ? 'Expand' : 'Collapse'}>
          {sidebarCollapsed ? <PanelLeftOpen size={16} /> : <PanelLeftClose size={16} />}
        </button>

        <nav className="sidebar__nav">
          {navItems.map((item) => {
            const Icon = item.icon;
            const badge = item.id === 'coding' ? monitors.filter((monitor) => monitor.monitorType === 'coding' && !monitor.archived).length
              : item.id === 'api' ? monitors.filter((monitor) => monitor.monitorType === 'api' && !monitor.archived).length : null;
            return (
              <button key={item.id} className={page === item.id ? 'is-active' : ''} onClick={() => setPage(item.id)} title={t(item.label)}>
                <Icon size={18} /><span className="nav-label nav-label--desktop">{t(item.label)}</span><span className="nav-label nav-label--mobile">{t(item.mobileLabel ?? item.label)}</span>{badge !== null && <small>{badge}</small>}
              </button>
            );
          })}
        </nav>

        <div className="sidebar__footer">
          <div className="scheduler-mini">
            <div><span className={clsx('live-dot', settings.autoRefreshEnabled && 'is-live')} /><strong>{t('globalAuto')}</strong></div>
            {!sidebarCollapsed && <><small>{settings.refreshIntervalMinutes < 60 ? `${settings.refreshIntervalMinutes} ${t('minutes')}` : `${settings.refreshIntervalMinutes / 60} h`} · {activeCount} {locale === 'zh-CN' ? '个账号' : 'accounts'}</small><Switch checked={settings.autoRefreshEnabled} onChange={(value) => saveSettings({ ...settings, autoRefreshEnabled: value })} label={t('globalAuto')} compact /></>}
          </div>
        </div>
      </aside>

      <main className="main-area">
        <header className="topbar">
          <div className="topbar__status">
            <span className={clsx('connection-dot', isTauriRuntime() ? 'is-live' : 'is-demo')} />
            {isTauriRuntime() ? (locale === 'zh-CN' ? '本机 Adapter 已连接' : 'Local adapters connected') : (locale === 'zh-CN' ? '浏览器演示' : 'Browser demo')}
          </div>
          <div className="topbar__actions">
            <label className="topbar-auto"><span>{t('autoRefresh')}</span><Switch checked={settings.autoRefreshEnabled} onChange={(value) => saveSettings({ ...settings, autoRefreshEnabled: value })} label={t('globalAuto')} compact /></label>
            <button className="icon-button" onClick={() => saveSettings({ ...settings, theme: resolveTheme(settings.theme) === 'dark' ? 'light' : 'dark' })} title={t('theme')}>
              {resolveTheme(settings.theme) === 'dark' ? <Sun size={17} /> : <Moon size={17} />}
            </button>
            <button className="button button--primary button--small" onClick={() => openAdd(page === 'api' ? 'api' : page === 'coding' ? 'coding' : undefined)}><Plus size={16} /><span>{t('addAccount')}</span></button>
          </div>
        </header>

        {!isTauriRuntime() && <div className="demo-banner">{t('demoBanner')}</div>}

        <div className="page-container">
          {page === 'coding' && <MonitorPage type="coding" monitors={monitors} refreshingIds={refreshingIds} refreshAllPending={refreshAllType === 'coding'} showUsagePace={settings.showUsagePace} onRefresh={refreshOne} onRefreshAll={() => refreshAll('coding')} onToggleAutoRefresh={toggleAuto} onArchive={(id) => archive(id, true)} onAddAccount={() => openAdd('coding')} />}
          {page === 'api' && <MonitorPage type="api" monitors={monitors} refreshingIds={refreshingIds} refreshAllPending={refreshAllType === 'api'} showUsagePace={settings.showUsagePace} onRefresh={refreshOne} onRefreshAll={() => refreshAll('api')} onToggleAutoRefresh={toggleAuto} onArchive={(id) => archive(id, true)} onAddAccount={() => openAdd('api')} />}
          {page === 'history' && <Suspense fallback={<div className="page-loading"><span className="spinner" /></div>}><HistoryPage monitors={monitors} history={history} onClearHistory={clearHistory} /></Suspense>}
          {page === 'accounts' && <AccountsPage monitors={monitors} connections={connections} onAdd={() => openAdd()} onToggleAutoRefresh={toggleAuto} onArchive={archive} onDelete={requestDeleteMonitor} onDeleteConnection={deleteConnection} onReauthorize={setReauthorizingMonitor} onConfigureAlerts={setAlertRuleMonitor} />}
          {page === 'settings' && <SettingsPage settings={settings} notificationPermissionState={notificationPermissionState} updateState={updateState} appVersion={appVersion} onChange={saveSettings} onToggleNotifications={toggleNotifications} onTestNotification={testNotification} onCheckForUpdates={() => checkUpdates(true)} onInstallUpdate={installUpdate} onExportBackup={exportBackup} onImportBackup={importBackup} onExportDiagnostics={exportDiagnostics} />}
        </div>
      </main>

      {addOpen && <AddMonitorModal initialType={addType} connections={connections} onClose={() => setAddOpen(false)} onCreated={async () => { setAddOpen(false); await reload(); setToast(locale === 'zh-CN' ? '监控项已创建' : 'Monitor created'); }} />}
      {reauthorizingMonitor && <ReauthorizeModal monitor={reauthorizingMonitor} connections={connections} onClose={() => setReauthorizingMonitor(null)} onReauthorized={async () => { setReauthorizingMonitor(null); await reload(); setToast(locale === 'zh-CN' ? '授权连接已更新并完成刷新' : 'Authorization connection updated and monitors refreshed'); }} />}
      {alertRuleMonitor && <AlertRuleModal monitor={alertRuleMonitor} globalNotificationsEnabled={settings.notificationsEnabled} onClose={() => setAlertRuleMonitor(null)} onSave={(rule) => saveAlertRule(alertRuleMonitor.id, rule)} />}
      {deleteMonitorTarget && <ConfirmationModal
        eyebrow={locale === 'zh-CN' ? '永久删除' : 'Permanent deletion'}
        title={locale === 'zh-CN' ? '确定删除此监控项？' : 'Delete this monitor permanently?'}
        description={locale === 'zh-CN'
          ? '此操作会删除监控项及其全部本地历史，且无法撤销。共享授权连接会保留，CLI 原始凭证不会被修改。'
          : 'This removes the monitor and all of its local history and cannot be undone. The shared authorization connection remains, and source CLI credentials are never modified.'}
        subject={`${deleteMonitorTarget.accountName} · ${deleteMonitorTarget.product}`}
        confirmLabel={locale === 'zh-CN' ? '永久删除' : 'Delete permanently'}
        cancelLabel={t('cancel')}
        pending={deletingMonitor}
        onClose={() => { if (!deletingMonitor) setDeleteMonitorTarget(null); }}
        onConfirm={() => void deleteMonitor()}
      />}
      {toast && <div className="toast">{toast}</div>}
    </div>
  );
}
