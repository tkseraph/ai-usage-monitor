import { useState } from 'react';
import { Clock3, Database, Download, DownloadCloud, Gauge, HardDrive, Languages, Palette, Play, Radar, RefreshCw, ShieldCheck, Upload } from 'lucide-react';
import { Switch } from '../components/Primitives';
import { useI18n } from '../lib/i18n';
import type { LocalNotificationPermission } from '../lib/notifications';
import type { AppUpdateState } from '../lib/updater';
import type { AppSettings } from '../types';

export function SettingsPage({ settings, notificationPermissionState, updateState, appVersion, onChange, onToggleNotifications, onTestNotification, onCheckForUpdates, onInstallUpdate, onExportBackup, onImportBackup, onExportDiagnostics }: {
  settings: AppSettings;
  notificationPermissionState: LocalNotificationPermission;
  updateState: AppUpdateState;
  appVersion: string;
  onChange: (settings: AppSettings) => void;
  onToggleNotifications: (enabled: boolean) => Promise<void>;
  onTestNotification: () => Promise<void>;
  onCheckForUpdates: () => Promise<void>;
  onInstallUpdate: () => Promise<void>;
  onExportBackup: () => Promise<void>;
  onImportBackup: () => Promise<void>;
  onExportDiagnostics: () => Promise<void>;
}) {
  const { t, locale, setLocale } = useI18n();
  const [backupAction, setBackupAction] = useState<'export' | 'import' | 'diagnostics' | null>(null);
  const update = <K extends keyof AppSettings>(key: K, value: AppSettings[K]) => onChange({ ...settings, [key]: value });
  const runBackupAction = async (action: 'export' | 'import' | 'diagnostics') => {
    setBackupAction(action);
    try {
      if (action === 'export') await onExportBackup();
      else if (action === 'import') await onImportBackup();
      else await onExportDiagnostics();
    } finally {
      setBackupAction(null);
    }
  };

  const updateBusy = updateState.status === 'checking' || updateState.status === 'downloading';
  const updateProgress = updateState.totalBytes && updateState.downloadedBytes !== undefined
    ? Math.min(100, Math.round((updateState.downloadedBytes / updateState.totalBytes) * 100))
    : undefined;
  const updateStatusText = (() => {
    if (updateState.status === 'checking') return locale === 'zh-CN' ? '正在检查…' : 'Checking…';
    if (updateState.status === 'available') return locale === 'zh-CN' ? `发现版本 ${updateState.version}` : `Version ${updateState.version} is available`;
    if (updateState.status === 'up_to_date') return locale === 'zh-CN' ? '当前已是最新版本' : 'You are up to date';
    if (updateState.status === 'downloading') return updateProgress === undefined
      ? (locale === 'zh-CN' ? '正在下载并验证签名…' : 'Downloading and verifying signature…')
      : (locale === 'zh-CN' ? `正在下载并验证签名 · ${updateProgress}%` : `Downloading and verifying signature · ${updateProgress}%`);
    if (updateState.status === 'installed') return locale === 'zh-CN' ? '更新已安装，请重新启动应用' : 'Update installed; restart the app to finish';
    if (updateState.status === 'unavailable') return locale === 'zh-CN' ? '浏览器演示模式不检查更新' : 'Update checks are unavailable in browser demo mode';
    if (updateState.status === 'error') return updateState.message ?? (locale === 'zh-CN' ? '更新检查失败' : 'Update check failed');
    return locale === 'zh-CN' ? `当前版本 ${appVersion}` : `Current version ${appVersion}`;
  })();

  return (
    <div className="page settings-page">
      <section className="page-heading">
        <div><p className="eyebrow">{t('settings')}</p><h1>{locale === 'zh-CN' ? '偏好设置' : 'Preferences'}</h1><p>{locale === 'zh-CN' ? '控制刷新、安全、历史与界面行为' : 'Control refresh, security, history, and appearance'}</p></div>
      </section>

      <div className="settings-grid">
        <section className="settings-section panel">
          <header><span className="settings-icon"><Radar size={18} /></span><div><h2>{t('autoRefresh')}</h2><p>{locale === 'zh-CN' ? '全局调度与 Provider 风控保护' : 'Global scheduling and provider safeguards'}</p></div></header>
          <div className="setting-row">
            <div><strong>{t('globalAuto')}</strong><span>{locale === 'zh-CN' ? '单个监控项仍可独立退出定时刷新' : 'Individual monitors can opt out separately'}</span></div>
            <Switch checked={settings.autoRefreshEnabled} onChange={(value) => update('autoRefreshEnabled', value)} label={t('globalAuto')} />
          </div>
          <label className="setting-row setting-row--select">
            <div><strong>{t('interval')}</strong><span>{locale === 'zh-CN' ? '最低 30 分钟，实际执行会错峰' : '30-minute minimum with staggered execution'}</span></div>
            <select value={settings.refreshIntervalMinutes} onChange={(event) => update('refreshIntervalMinutes', Number(event.target.value))}>
              {[30, 60, 120, 360, 720, 1440].map((minutes) => <option key={minutes} value={minutes}>{minutes < 60 ? `${minutes} ${t('minutes')}` : `${minutes / 60} h`}</option>)}
            </select>
          </label>
        </section>

        <section className="settings-section panel">
          <header><span className="settings-icon"><Palette size={18} /></span><div><h2>{locale === 'zh-CN' ? '外观与语言' : 'Appearance & language'}</h2><p>{locale === 'zh-CN' ? '跟随系统或手动覆盖' : 'Follow the system or override it'}</p></div></header>
          <label className="setting-row setting-row--select">
            <div><strong>{t('theme')}</strong><span><Palette size={13} /> {t(settings.theme)}</span></div>
            <select value={settings.theme} onChange={(event) => update('theme', event.target.value as AppSettings['theme'])}>
              <option value="system">{t('system')}</option><option value="light">{t('light')}</option><option value="dark">{t('dark')}</option>
            </select>
          </label>
          <label className="setting-row setting-row--select">
            <div><strong>{t('language')}</strong><span><Languages size={13} /> {locale === 'zh-CN' ? '简体中文' : 'English'}</span></div>
            <select value={locale} onChange={(event) => { const value = event.target.value as 'zh-CN' | 'en'; setLocale(value); update('language', value); }}>
              <option value="zh-CN">{t('chinese')}</option><option value="en">{t('english')}</option>
            </select>
          </label>
          <div className="setting-row">
            <div><strong>{locale === 'zh-CN' ? '显示估算用量节奏' : 'Show estimated usage pace'}</strong><span><Gauge size={13} /> {locale === 'zh-CN' ? '仅在 Provider 提供精确重置、明确窗口长度与当前用量时显示；不影响通知或历史' : 'Shown only with an exact Provider reset, explicit duration, and current usage; does not affect notifications or history'}</span></div>
            <Switch checked={settings.showUsagePace} onChange={(value) => update('showUsagePace', value)} label={locale === 'zh-CN' ? '显示估算用量节奏' : 'Show estimated usage pace'} />
          </div>
        </section>

        <section className="settings-section panel">
          <header><span className="settings-icon"><Database size={18} /></span><div><h2>{locale === 'zh-CN' ? '历史数据' : 'History data'}</h2><p>{locale === 'zh-CN' ? '快照只保存在当前设备' : 'Snapshots stay on this device'}</p></div></header>
          <label className="setting-row setting-row--select">
            <div><strong>{t('retention')}</strong><span>{locale === 'zh-CN' ? '过期快照自动清理' : 'Expired snapshots are cleaned automatically'}</span></div>
            <select value={settings.retentionDays} onChange={(event) => update('retentionDays', Number(event.target.value))}>
              {[30, 90, 180, 365, -1].map((days) => <option key={days} value={days}>{days === -1 ? t('forever') : days === 365 ? t('year') : `${days} ${t('days')}`}</option>)}
            </select>
          </label>
          <div className="setting-row">
            <div><strong>{locale === 'zh-CN' ? '本地通知' : 'Local notifications'}</strong><span>{notificationPermissionState === 'granted'
              ? (locale === 'zh-CN' ? '系统权限已允许；可在账号页逐项配置规则' : 'System permission granted; configure per-monitor rules on the Accounts page')
              : notificationPermissionState === 'denied'
                ? (locale === 'zh-CN' ? '系统权限已拒绝，请在系统设置中允许' : 'System permission denied; enable it in system settings')
                : notificationPermissionState === 'unavailable'
                  ? (locale === 'zh-CN' ? '当前环境不支持系统通知' : 'System notifications are unavailable in this environment')
                  : (locale === 'zh-CN' ? '开启时会请求操作系统通知权限' : 'The operating system will request permission when enabled')}</span></div>
            <div className="setting-actions">
              {notificationPermissionState === 'granted' && <button className="button button--secondary button--small" onClick={() => void onTestNotification()}>{locale === 'zh-CN' ? '测试' : 'Test'}</button>}
              <Switch checked={settings.notificationsEnabled && notificationPermissionState === 'granted'} onChange={(value) => void onToggleNotifications(value)} label={locale === 'zh-CN' ? '本地通知' : 'Local notifications'} />
            </div>
          </div>
        </section>

        <section className="settings-section panel">
          <header><span className="settings-icon"><HardDrive size={18} /></span><div><h2>{locale === 'zh-CN' ? '本地备份' : 'Local backup'}</h2><p>{locale === 'zh-CN' ? '备份账号结构、设置与历史快照' : 'Back up account structure, settings, and history'}</p></div></header>
          <div className="setting-row setting-row--actions">
            <div><strong>{locale === 'zh-CN' ? '无凭证备份' : 'Credential-free backup'}</strong><span>{locale === 'zh-CN' ? '永不包含 API Key、Token、Cookie 或本地凭证路径' : 'Never includes API keys, tokens, cookies, or local credential paths'}</span></div>
            <div className="setting-actions">
              <button className="button button--secondary button--small" disabled={backupAction !== null} onClick={() => void runBackupAction('export')}>
                {backupAction === 'export' ? <span className="spinner spinner--tiny" /> : <Download size={14} />}{locale === 'zh-CN' ? '导出' : 'Export'}
              </button>
              <button className="button button--secondary button--small" disabled={backupAction !== null} onClick={() => void runBackupAction('import')}>
                {backupAction === 'import' ? <span className="spinner spinner--tiny" /> : <Upload size={14} />}{locale === 'zh-CN' ? '导入' : 'Import'}
              </button>
            </div>
          </div>
          <div className="backup-note"><ShieldCheck size={14} /><span>{locale === 'zh-CN' ? '导入不会覆盖同 ID 的现有监控项；新导入账号必须重新授权后才能刷新。' : 'Import does not overwrite existing monitor IDs; imported accounts must be reauthorized before refresh.'}</span></div>
        </section>

        <section className="settings-section panel">
          <header><span className="settings-icon"><DownloadCloud size={18} /></span><div><h2>{locale === 'zh-CN' ? '应用更新' : 'Application updates'}</h2><p>{locale === 'zh-CN' ? '只安装通过内置公钥验证的签名更新' : 'Only updates verified by the embedded public key can be installed'}</p></div></header>
          <div className="setting-row">
            <div><strong>{locale === 'zh-CN' ? '自动检查更新' : 'Automatically check for updates'}</strong><span>{locale === 'zh-CN' ? '启动后延迟检查；下载和安装始终需要你确认' : 'Checks after launch; download and installation always require your approval'}</span></div>
            <Switch checked={settings.updateChecksEnabled} onChange={(value) => update('updateChecksEnabled', value)} label={locale === 'zh-CN' ? '自动检查更新' : 'Automatically check for updates'} />
          </div>
          <div className="setting-row setting-row--actions">
            <div><strong>{updateStatusText}</strong><span>{locale === 'zh-CN' ? `当前版本 ${appVersion}` : `Current version ${appVersion}`}</span></div>
            <div className="setting-actions">
              <button className="button button--secondary button--small" disabled={updateBusy} onClick={() => void onCheckForUpdates()}>
                {updateState.status === 'checking' ? <span className="spinner spinner--tiny" /> : <RefreshCw size={14} />}{locale === 'zh-CN' ? '检查更新' : 'Check for updates'}
              </button>
              {updateState.status === 'available' && (
                <button className="button button--primary button--small" onClick={() => void onInstallUpdate()}>
                  <DownloadCloud size={14} />{locale === 'zh-CN' ? '下载并安装' : 'Download & install'}
                </button>
              )}
            </div>
          </div>
          {updateState.notes && updateState.status === 'available' && (
            <div className="update-release-notes"><strong>{locale === 'zh-CN' ? '版本说明' : 'Release notes'}</strong><p>{updateState.notes}</p></div>
          )}
        </section>

        <section className="settings-section panel">
          <header><span className="settings-icon"><ShieldCheck size={18} /></span><div><h2>{locale === 'zh-CN' ? '系统与隐私' : 'System & privacy'}</h2><p>{t('privacyNote')}</p></div></header>
          <div className="setting-row">
            <div><strong>{t('launchAtLogin')}</strong><span><Play size={13} /> {locale === 'zh-CN' ? '启动后可直接驻留托盘' : 'May start directly in the tray'}</span></div>
            <Switch checked={settings.launchAtLogin} onChange={(value) => update('launchAtLogin', value)} label={t('launchAtLogin')} />
          </div>
          <div className="setting-row">
            <div><strong>{t('diagnostics')}</strong><span>{locale === 'zh-CN' ? '不发送遥测；可手动导出预览友好的脱敏 JSON' : 'No telemetry is sent; manually export a previewable redacted JSON bundle'}</span></div>
            <button className="button button--secondary button--small" disabled={backupAction !== null} onClick={() => void runBackupAction('diagnostics')}>
              {backupAction === 'diagnostics' ? <span className="spinner spinner--tiny" /> : <Download size={14} />}{locale === 'zh-CN' ? '导出诊断' : 'Export diagnostics'}
            </button>
          </div>
        </section>
      </div>

      <div className="settings-footnote"><Clock3 size={14} />{locale === 'zh-CN' ? '设置会立即保存到本机。' : 'Settings are saved locally immediately.'}</div>
    </div>
  );
}
