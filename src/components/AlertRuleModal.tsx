import { useMemo, useState } from 'react';
import { BellRing, Check, Info, X } from 'lucide-react';
import { ProviderMark, Switch } from './Primitives';
import { PROVIDER_MAP } from '../data/providers';
import { useI18n } from '../lib/i18n';
import type { AlertRule, Monitor } from '../types';

export function AlertRuleModal({ monitor, globalNotificationsEnabled, onClose, onSave }: {
  monitor: Monitor;
  globalNotificationsEnabled: boolean;
  onClose: () => void;
  onSave: (rule: AlertRule) => Promise<void>;
}) {
  const { locale } = useI18n();
  const [enabled, setEnabled] = useState(monitor.alertRule.enabled);
  const [warning, setWarning] = useState(String(monitor.alertRule.quotaWarningPercent));
  const [critical, setCritical] = useState(String(monitor.alertRule.quotaCriticalPercent));
  const [balanceThreshold, setBalanceThreshold] = useState(
    monitor.alertRule.apiBalanceThreshold === undefined ? '' : String(monitor.alertRule.apiBalanceThreshold),
  );
  const [failureThreshold, setFailureThreshold] = useState(String(monitor.alertRule.consecutiveFailureThreshold));
  const [notifyAuthFailure, setNotifyAuthFailure] = useState(monitor.alertRule.notifyAuthFailure);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState('');
  const provider = PROVIDER_MAP[monitor.provider];
  const zh = locale === 'zh-CN';

  const validationError = useMemo(() => {
    const warningValue = Number(warning);
    const criticalValue = Number(critical);
    const failureValue = Number(failureThreshold);
    if (!warning.trim() || !Number.isFinite(warningValue) || warningValue < 0 || warningValue > 100) {
      return zh ? '预警阈值必须在 0–100 之间。' : 'Warning threshold must be between 0 and 100.';
    }
    if (!critical.trim() || !Number.isFinite(criticalValue) || criticalValue < 0 || criticalValue > warningValue) {
      return zh ? '严重阈值必须在 0–预警阈值之间。' : 'Critical threshold must be between 0 and the warning threshold.';
    }
    if (!Number.isInteger(failureValue) || failureValue < 1 || failureValue > 20) {
      return zh ? '连续失败次数必须是 1–20 之间的整数。' : 'Consecutive failures must be an integer between 1 and 20.';
    }
    if (monitor.monitorType === 'api' && balanceThreshold.trim()) {
      const balanceValue = Number(balanceThreshold);
      if (!Number.isFinite(balanceValue) || balanceValue < 0) {
        return zh ? 'API 余额阈值必须是非负数。' : 'API balance threshold must be a non-negative number.';
      }
    }
    return '';
  }, [balanceThreshold, critical, failureThreshold, monitor.monitorType, warning, zh]);

  const save = async () => {
    if (validationError) return;
    setSaving(true);
    setError('');
    try {
      await onSave({
        enabled,
        quotaWarningPercent: Number(warning),
        quotaCriticalPercent: Number(critical),
        apiBalanceThreshold: monitor.monitorType === 'api' && balanceThreshold.trim()
          ? Number(balanceThreshold)
          : undefined,
        consecutiveFailureThreshold: Number(failureThreshold),
        notifyAuthFailure,
      });
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setSaving(false);
    }
  };

  const balanceUnit = monitor.currency
    ?? monitor.usageWindows.find((window) => window.unit)?.unit
    ?? (zh ? '厂商原始单位' : 'provider-reported unit');

  return (
    <div className="modal-backdrop" role="presentation" onMouseDown={(event) => { if (event.target === event.currentTarget) onClose(); }}>
      <section className="modal alert-rule-modal" role="dialog" aria-modal="true" aria-labelledby="alert-rule-title">
        <header className="modal__header">
          <div><span className="eyebrow">{zh ? '每个监控项独立配置' : 'Per-monitor configuration'}</span><h2 id="alert-rule-title">{zh ? '通知规则' : 'Notification rules'}</h2></div>
          <button className="icon-button" onClick={onClose} aria-label={zh ? '取消' : 'Cancel'}><X size={19} /></button>
        </header>

        <div className="modal__body alert-rule-body">
          <div className="selected-provider-summary alert-rule-summary">
            <ProviderMark provider={monitor.provider} size="lg" />
            <span><strong>{monitor.accountName}</strong><small>{zh ? provider.nameZh : provider.name} · {monitor.product}</small></span>
            <BellRing size={19} />
          </div>

          <div className="alert-rule-master">
            <div><strong>{zh ? '启用此监控项的通知' : 'Enable notifications for this monitor'}</strong><span>{zh ? '仍受设置页中的全局通知开关控制。' : 'The global notification switch in Settings still applies.'}</span></div>
            <Switch checked={enabled} onChange={setEnabled} label={zh ? '启用此监控项的通知' : 'Enable notifications for this monitor'} />
          </div>

          {!globalNotificationsEnabled && (
            <div className="alert-rule-global-note"><Info size={16} /><span>{zh ? '全局通知当前已关闭。规则会保存，但只有开启全局通知后才会发送提醒。' : 'Global notifications are currently off. Rules are saved, but alerts are sent only after global notifications are enabled.'}</span></div>
          )}

          <div className="alert-rule-section">
            <div className="alert-rule-section__heading"><strong>{zh ? '额度提醒' : 'Quota alerts'}</strong><span>{zh ? '按厂商报告的剩余百分比判断，不补造缺失值。' : 'Uses provider-reported remaining percentages; missing values are never fabricated.'}</span></div>
            <div className="alert-rule-fields alert-rule-fields--two">
              <label><span>{zh ? '预警阈值' : 'Warning threshold'}</span><div className="number-field"><input type="number" min="0" max="100" step="1" value={warning} onChange={(event) => setWarning(event.target.value)} disabled={!enabled} /><small>%</small></div></label>
              <label><span>{zh ? '严重阈值' : 'Critical threshold'}</span><div className="number-field"><input type="number" min="0" max="100" step="1" value={critical} onChange={(event) => setCritical(event.target.value)} disabled={!enabled} /><small>%</small></div></label>
            </div>
          </div>

          {monitor.monitorType === 'api' && (
            <div className="alert-rule-section">
              <div className="alert-rule-section__heading"><strong>{zh ? 'API 余额提醒' : 'API balance alert'}</strong><span>{zh ? `留空即关闭；仅在厂商返回真实余额时触发，保留原币种/单位（${balanceUnit}），不会用预算减消费补算余额。` : `Leave blank to disable. Triggers only when the provider reports a real balance, using the original currency/unit (${balanceUnit}); spend and budget are never converted into a fabricated balance.`}</span></div>
              <div className="alert-rule-fields">
                <label><span>{zh ? '余额低于或等于' : 'Balance at or below'}</span><div className="number-field"><input type="number" min="0" step="any" value={balanceThreshold} onChange={(event) => setBalanceThreshold(event.target.value)} placeholder={zh ? '不提醒' : 'Disabled'} disabled={!enabled} /><small>{balanceUnit}</small></div></label>
              </div>
            </div>
          )}

          <div className="alert-rule-section">
            <div className="alert-rule-section__heading"><strong>{zh ? '刷新失败提醒' : 'Refresh failure alerts'}</strong><span>{zh ? '普通错误达到连续失败次数后提醒；授权失败可立即提醒。' : 'Ordinary errors alert after the configured count; authorization failures can alert immediately.'}</span></div>
            <div className="alert-rule-fields alert-rule-fields--two">
              <label><span>{zh ? '连续失败次数' : 'Consecutive failures'}</span><div className="number-field"><input type="number" min="1" max="20" step="1" value={failureThreshold} onChange={(event) => setFailureThreshold(event.target.value)} disabled={!enabled} /><small>{zh ? '次' : 'times'}</small></div></label>
              <div className="alert-rule-inline-toggle"><span><strong>{zh ? '授权失败立即提醒' : 'Immediate auth alert'}</strong><small>{zh ? '凭证失效时无需等待累计次数。' : 'Do not wait for the failure count.'}</small></span><Switch checked={notifyAuthFailure} onChange={setNotifyAuthFailure} label={zh ? '授权失败立即提醒' : 'Immediate authorization failure alert'} compact disabled={!enabled} /></div>
            </div>
          </div>

          {(validationError || error) && <div className="form-error">{error || validationError}</div>}
        </div>

        <footer className="modal__footer">
          <button className="button button--ghost" onClick={onClose}>{zh ? '取消' : 'Cancel'}</button>
          <button className="button button--primary" disabled={Boolean(validationError) || saving} onClick={() => void save()}>{saving ? <span className="spinner spinner--tiny" /> : <Check size={16} />}{zh ? '保存规则' : 'Save rules'}</button>
        </footer>
      </section>
    </div>
  );
}
