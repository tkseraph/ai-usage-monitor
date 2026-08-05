import { useEffect, useMemo, useState } from 'react';
import { Check, CloudCog, KeyRound, Link2, LogIn, RefreshCw, Search, ShieldCheck, Users, X } from 'lucide-react';
import { ProviderMark } from './Primitives';
import { PROVIDER_MAP } from '../data/providers';
import { backend, isTauriRuntime } from '../lib/backend';
import { useI18n } from '../lib/i18n';
import type {
  AuthorizationConnection,
  CredentialCandidate,
  Monitor,
  OAuthCapability,
  ReauthorizeMonitorInput,
} from '../types';

type CredentialMode = 'detected' | 'manual' | 'oauth_cli';

export function ReauthorizeModal({ monitor, connections, onClose, onReauthorized }: {
  monitor: Monitor;
  connections: AuthorizationConnection[];
  onClose: () => void;
  onReauthorized: () => void;
}) {
  const { t, locale } = useI18n();
  const [credentialMode, setCredentialMode] = useState<CredentialMode>('detected');
  const [candidates, setCandidates] = useState<CredentialCandidate[]>([]);
  const [selectedCandidate, setSelectedCandidate] = useState('');
  const [detecting, setDetecting] = useState(true);
  const [credentialKind, setCredentialKind] = useState('api_key');
  const [manualValue, setManualValue] = useState('');
  const [oauthCapabilities, setOauthCapabilities] = useState<OAuthCapability[]>([]);
  const [switchConnectionId, setSwitchConnectionId] = useState('');
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState('');
  const definition = PROVIDER_MAP[monitor.provider];
  const currentConnection = connections.find((connection) => connection.id === monitor.connectionId);
  const alternativeConnections = connections.filter((connection) => (
    connection.provider === monitor.provider
    && connection.status === 'active'
    && connection.id !== monitor.connectionId
    && (connection.method !== 'oauth_cli' || oauthCapabilities.length > 0)
  ));

  const visibleCandidates = useMemo(() => credentialMode === 'oauth_cli'
    ? candidates.filter((candidate) => !candidate.path.startsWith('env://'))
    : candidates, [candidates, credentialMode]);

  useEffect(() => {
    void backend.oauthCapabilities(monitor.provider, monitor.monitorType)
      .then(setOauthCapabilities)
      .catch((cause) => setError(cause instanceof Error ? cause.message : String(cause)));
  }, [monitor.monitorType, monitor.provider]);

  const scanCredentials = async () => {
    setDetecting(true);
    setError('');
    try {
      const items = await backend.detectCredentials(monitor.provider);
      setCandidates(items);
      const eligible = credentialMode === 'oauth_cli'
        ? items.filter((candidate) => !candidate.path.startsWith('env://'))
        : items;
      setSelectedCandidate(eligible[0]?.id ?? '');
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setDetecting(false);
    }
  };

  useEffect(() => {
    if (credentialMode === 'manual') {
      setDetecting(false);
      return;
    }
    void scanCredentials();
  }, [credentialMode, monitor.provider]); // eslint-disable-line react-hooks/exhaustive-deps

  const canSubmit = useMemo(() => credentialMode === 'manual'
    ? manualValue.trim().length >= 6
    : credentialMode === 'oauth_cli'
      ? oauthCapabilities.length > 0 && Boolean(selectedCandidate)
      : Boolean(selectedCandidate), [credentialMode, manualValue, oauthCapabilities.length, selectedCandidate]);

  const submit = async () => {
    if (!canSubmit) return;
    setSubmitting(true);
    setError('');
    const selected = visibleCandidates.find((candidate) => candidate.id === selectedCandidate);
    const input: ReauthorizeMonitorInput = {
      id: monitor.id,
      credentialMode,
      credentialKind: credentialMode === 'manual' ? credentialKind : selected?.kind ?? 'cli',
      credentialValue: credentialMode === 'manual' ? manualValue : undefined,
      credentialPath: credentialMode !== 'manual' ? selected?.path : undefined,
    };
    try {
      await backend.reauthorizeMonitor(input);
      setManualValue('');
      onReauthorized();
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setSubmitting(false);
    }
  };

  const switchConnection = async () => {
    if (!switchConnectionId) return;
    setSubmitting(true);
    setError('');
    try {
      await backend.switchMonitorConnection({ monitorId: monitor.id, connectionId: switchConnectionId });
      onReauthorized();
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div className="modal-backdrop" role="presentation" onMouseDown={(event) => { if (event.target === event.currentTarget) onClose(); }}>
      <section className="modal reauthorize-modal" role="dialog" aria-modal="true" aria-labelledby="reauthorize-title">
        <header className="modal__header">
          <div><span className="eyebrow">{locale === 'zh-CN' ? '凭证不会写入备份' : 'Credentials stay out of backups'}</span><h2 id="reauthorize-title">{locale === 'zh-CN' ? '重新授权连接' : 'Reauthorize connection'}</h2></div>
          <button className="icon-button" onClick={onClose} aria-label={t('cancel')}><X size={19} /></button>
        </header>

        <div className="modal__body credential-step">
          <div className="selected-provider-summary reauthorize-summary">
            <ProviderMark provider={monitor.provider} size="lg" />
            <span><strong>{monitor.accountName}</strong><small>{locale === 'zh-CN' ? definition.nameZh : definition.name} · {monitor.product}</small></span>
          </div>

          {currentConnection && currentConnection.linkedMonitorCount > 1 && (
            <div className="shared-connection-warning"><Users size={18} /><div><strong>{locale === 'zh-CN' ? '这是共享授权连接' : 'This is a shared authorization connection'}</strong><span>{locale === 'zh-CN' ? `重新授权会影响引用它的 ${currentConnection.linkedMonitorCount} 个监控项，并刷新所有未归档项。` : `Reauthorization affects ${currentConnection.linkedMonitorCount} linked monitors and refreshes every active one.`}</span></div></div>
          )}

          {alternativeConnections.length > 0 && (
            <div className="switch-connection-box">
              <div><Link2 size={17} /><span><strong>{locale === 'zh-CN' ? '仅切换此监控项' : 'Switch only this monitor'}</strong><small>{locale === 'zh-CN' ? '旧连接及其其他监控项不会被修改。' : 'The old connection and its other monitors stay unchanged.'}</small></span></div>
              <div><select value={switchConnectionId} onChange={(event) => setSwitchConnectionId(event.target.value)}><option value="">{locale === 'zh-CN' ? '选择其他连接' : 'Choose another connection'}</option>{alternativeConnections.map((connection) => <option key={connection.id} value={connection.id}>{connection.providerIdentity ?? connection.label}</option>)}</select><button className="button button--secondary button--small" disabled={!switchConnectionId || submitting} onClick={() => void switchConnection()}>{locale === 'zh-CN' ? '切换并刷新' : 'Switch & refresh'}</button></div>
            </div>
          )}

          <div className="credential-mode-tabs credential-mode-tabs--three">
            <button className={credentialMode === 'detected' ? 'is-active' : ''} onClick={() => setCredentialMode('detected')}><Search size={16} />{t('detectLocal')}</button>
            <button className={credentialMode === 'manual' ? 'is-active' : ''} onClick={() => setCredentialMode('manual')}><KeyRound size={16} />{t('manualInput')}</button>
            <button className={credentialMode === 'oauth_cli' ? 'is-active' : ''} disabled={oauthCapabilities.length === 0} onClick={() => setCredentialMode('oauth_cli')}><LogIn size={16} />OAuth</button>
          </div>

          {credentialMode === 'detected' && (
            <div>
              <p className="wizard-hint">{t('detectHint')}</p>
              <div className="credential-section-title"><h3>{t('detectedCredentials')}</h3><button className="button button--ghost button--small" disabled={detecting} onClick={() => void scanCredentials()}><RefreshCw size={14} className={detecting ? 'spin' : ''} />{locale === 'zh-CN' ? '重新扫描' : 'Rescan'}</button></div>
              {detecting ? <div className="detecting"><span className="spinner" />{locale === 'zh-CN' ? '正在扫描标准位置…' : 'Scanning standard locations…'}</div> : visibleCandidates.length ? (
                <div className="candidate-list">
                  {visibleCandidates.map((candidate) => (
                    <button key={candidate.id} className={selectedCandidate === candidate.id ? 'is-selected' : ''} onClick={() => setSelectedCandidate(candidate.id)}>
                      <CloudCog size={19} /><span><strong>{candidate.label}</strong><small>{candidate.path}</small></span>{selectedCandidate === candidate.id && <Check size={16} />}
                    </button>
                  ))}
                </div>
              ) : <div className="no-candidates"><KeyRound size={22} /><strong>{t('noCredentials')}</strong><span>{locale === 'zh-CN' ? '可以切换到手动输入。' : 'Switch to manual entry to continue.'}</span></div>}
            </div>
          )}

          {credentialMode === 'manual' && (
            <div className="manual-credential-form">
              <p className="wizard-hint">{t('manualHint')}</p>
              <label><span>{locale === 'zh-CN' ? '凭证类型' : 'Credential type'}</span><select value={credentialKind} onChange={(event) => setCredentialKind(event.target.value)}><option value="api_key">API Key</option><option value="access_token">Access Token</option><option value="session">Session Token</option></select></label>
              <label><span>{t('credentialValue')}</span><input type="password" autoComplete="off" value={manualValue} onChange={(event) => setManualValue(event.target.value)} placeholder="••••••••••••••••" /></label>
            </div>
          )}

          {credentialMode === 'oauth_cli' && (
            <div className="oauth-delegated-flow">
              {!isTauriRuntime() && <div className="oauth-demo-note">{locale === 'zh-CN' ? '浏览器演示：不会发起真实 OAuth，也不会读取本机文件。' : 'Browser demo: no real OAuth or local file read occurs.'}</div>}
              <div className="oauth-capability-card"><span className="oauth-capability-card__icon"><LogIn size={20} /></span><div><strong>{oauthCapabilities[0]?.label}</strong><p>{locale === 'zh-CN' ? `先在官方 ${oauthCapabilities[0]?.cliName ?? 'CLI'} 中完成登录，再重新扫描并明确选择凭证。` : `Sign in with the official ${oauthCapabilities[0]?.cliName ?? 'CLI'}, then rescan and explicitly select its credential.`}</p></div></div>
              <div className="oauth-security-note"><ShieldCheck size={17} /><span>{locale === 'zh-CN' ? '不会要求厂商账号密码；CLI 凭证仅以只读方式引用，且永不被本应用修改。' : 'No Provider password is requested. The CLI credential is referenced read-only and never modified by this app.'}</span></div>
              <div className="credential-section-title"><h3>{locale === 'zh-CN' ? '选择官方 CLI 凭证' : 'Select official CLI credential'}</h3><button className="button button--secondary button--small" disabled={detecting} onClick={() => void scanCredentials()}><RefreshCw size={14} className={detecting ? 'spin' : ''} />{locale === 'zh-CN' ? '重新扫描' : 'Rescan'}</button></div>
              {detecting ? <div className="detecting"><span className="spinner" />{locale === 'zh-CN' ? '仅检查文件元数据…' : 'Checking file metadata only…'}</div> : visibleCandidates.length ? <div className="candidate-list">{visibleCandidates.map((candidate) => <button key={candidate.id} className={selectedCandidate === candidate.id ? 'is-selected' : ''} onClick={() => setSelectedCandidate(candidate.id)}><CloudCog size={19} /><span><strong>{candidate.label}</strong><small>{candidate.path} · {locale === 'zh-CN' ? '只读引用' : 'read-only'}</small></span>{selectedCandidate === candidate.id && <Check size={16} />}</button>)}</div> : <div className="no-candidates"><LogIn size={22} /><strong>{locale === 'zh-CN' ? '尚未检测到登录' : 'No login detected yet'}</strong><span>{locale === 'zh-CN' ? '完成官方 CLI 登录后重新扫描。' : 'Complete official CLI sign-in and rescan.'}</span></div>}
            </div>
          )}

          <div className="validation-note reauthorize-note"><ShieldCheck size={16} /><span>{locale === 'zh-CN' ? '凭证仅由本机 Rust 后端读取；OAuth 代码、PKCE verifier 和 Token 永远不会发送到 WebView。' : 'Only the local Rust backend reads credentials; OAuth codes, PKCE verifiers, and tokens are never sent to the webview.'}</span></div>
          {error && <div className="form-error">{error}</div>}
        </div>

        <footer className="modal__footer">
          <button className="button button--ghost" onClick={onClose}>{t('cancel')}</button>
          <button className="button button--primary" disabled={!canSubmit || submitting} onClick={() => void submit()}>{submitting ? <span className="spinner spinner--tiny" /> : <Check size={16} />}{locale === 'zh-CN' ? '授权连接并刷新' : 'Authorize connection & refresh'}</button>
        </footer>
      </section>
    </div>
  );
}
