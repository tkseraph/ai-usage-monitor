import { useState } from 'react';
import { Clock3, Database, Download, HardDrive, Languages, LockKeyhole, Palette, Play, Radar, ShieldCheck, Upload } from 'lucide-react';
import { Switch } from '../components/Primitives';
import { useI18n } from '../lib/i18n';
import type { AppSettings } from '../types';

export function SettingsPage({ settings, onChange, onExportBackup, onImportBackup, onExportDiagnostics }: {
  settings: AppSettings;
  onChange: (settings: AppSettings) => void;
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
            <div><strong>{locale === 'zh-CN' ? '本地通知' : 'Local notifications'}</strong><span>{locale === 'zh-CN' ? '全局开关；默认 20% / 10% 与 3 次失败，可在账号页逐项配置' : 'Global switch; defaults to 20% / 10% and 3 failures, with per-monitor rules on the Accounts page'}</span></div>
            <Switch checked={settings.notificationsEnabled} onChange={(value) => update('notificationsEnabled', value)} label={locale === 'zh-CN' ? '本地通知' : 'Local notifications'} />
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
          <header><span className="settings-icon"><ShieldCheck size={18} /></span><div><h2>{locale === 'zh-CN' ? '系统与隐私' : 'System & privacy'}</h2><p>{t('privacyNote')}</p></div></header>
          <div className="setting-row">
            <div><strong>{t('launchAtLogin')}</strong><span><Play size={13} /> {locale === 'zh-CN' ? '启动后可直接驻留托盘' : 'May start directly in the tray'}</span></div>
            <Switch checked={settings.launchAtLogin} onChange={(value) => update('launchAtLogin', value)} label={t('launchAtLogin')} />
          </div>
          <div className="setting-row">
            <div><strong>{t('appLock')}</strong><span><LockKeyhole size={13} /> {locale === 'zh-CN' ? '当前版本尚未启用 Touch ID / Windows Hello' : 'Touch ID / Windows Hello is not enabled in this build'}</span></div>
            <Switch checked={false} onChange={() => undefined} label={t('appLock')} disabled />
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
