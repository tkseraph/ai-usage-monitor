import { useEffect, useMemo, useState } from 'react';
import { Check, CloudCog, KeyRound, Link2, LogIn, RefreshCw, Search, ShieldCheck, Users, X } from 'lucide-react';
import { DelegatedOAuthPanel } from './DelegatedOAuthPanel';
import { ProviderMark } from './Primitives';
import { PROVIDER_MAP } from '../data/providers';
import { backend } from '../lib/backend';
import { useI18n } from '../lib/i18n';
import type {
  AuthorizationConnection,
  Capability,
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
  const alibabaBssRequired = monitor.provider === 'alibaba' && monitor.monitorType === 'api';
  const alibabaCodingPlanRequired = monitor.provider === 'alibaba' && monitor.monitorType === 'coding';
  const manualOnly = alibabaBssRequired || alibabaCodingPlanRequired;
  const [credentialMode, setCredentialMode] = useState<CredentialMode>(manualOnly ? 'manual' : 'detected');
  const [candidates, setCandidates] = useState<CredentialCandidate[]>([]);
  const [selectedCandidate, setSelectedCandidate] = useState('');
  const [detecting, setDetecting] = useState(true);
  const [credentialKind, setCredentialKind] = useState(
    monitor.provider === 'openai' && monitor.monitorType === 'api'
      ? 'admin_api_key'
      : alibabaBssRequired
        ? 'access_key_pair'
        : alibabaCodingPlanRequired
          ? 'alibaba_console_session'
          : 'api_key',
  );
  const [manualValue, setManualValue] = useState('');
  const [accessKeyId, setAccessKeyId] = useState('');
  const [accessKeySecret, setAccessKeySecret] = useState('');
  const [alibabaRegion, setAlibabaRegion] = useState('cn-hangzhou');
  const [alibabaConsoleRegion, setAlibabaConsoleRegion] = useState('intl');
  const [oauthCapabilities, setOauthCapabilities] = useState<OAuthCapability[]>([]);
  const [allCapabilities, setAllCapabilities] = useState<Capability[]>([]);
  const [switchConnectionId, setSwitchConnectionId] = useState('');
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState('');
  const definition = PROVIDER_MAP[monitor.provider];
  const openAiAdminRequired = monitor.provider === 'openai' && monitor.monitorType === 'api';
  const currentConnection = connections.find((connection) => connection.id === monitor.connectionId);
  const capability = allCapabilities.find((item) => monitor.capabilityId
    ? item.id === monitor.capabilityId
    : item.provider === monitor.provider && item.monitorType === monitor.monitorType);
  const alternativeConnections = connections.filter((connection) => (
    connection.provider === monitor.provider
    && connection.status === 'active'
    && connection.id !== monitor.connectionId
    && connection.scopeId !== undefined
    && capability?.acceptedScopes.includes(connection.scopeId)
    && (connection.method !== 'oauth_cli' || oauthCapabilities.length > 0)
  ));

  const visibleCandidates = useMemo(() => credentialMode === 'oauth_cli'
    ? candidates.filter((candidate) => candidate.oauthEligible)
    : candidates, [candidates, credentialMode]);
  const manualCredentialValid = alibabaBssRequired
    ? accessKeyId.trim().length >= 6 && accessKeySecret.trim().length >= 12
    : alibabaCodingPlanRequired
      ? manualValue.trim().length >= 20
        && manualValue.includes('sec_token=')
        && manualValue.includes('login_aliyunid_ticket=')
      : manualValue.trim().length >= 6
        && (!openAiAdminRequired || manualValue.trim().startsWith('sk-admin-'));

  useEffect(() => {
    void Promise.all([
      backend.oauthCapabilities(monitor.provider, monitor.monitorType),
      backend.listCapabilities(),
    ])
      .then(([oauthItems, capabilityItems]) => {
        setOauthCapabilities(oauthItems);
        setAllCapabilities(capabilityItems);
      })
      .catch((cause) => setError(cause instanceof Error ? cause.message : String(cause)));
  }, [monitor.monitorType, monitor.provider]);

  const scanCredentials = async () => {
    setDetecting(true);
    setError('');
    try {
      const items = await backend.detectCredentials(monitor.provider);
      setCandidates(items);
      const eligible = credentialMode === 'oauth_cli'
        ? items.filter((candidate) => candidate.oauthEligible)
        : items;
      setSelectedCandidate((current) => (
        eligible.some((candidate) => candidate.id === current) ? current : ''
      ));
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
    ? manualCredentialValid
    : credentialMode === 'oauth_cli'
      ? oauthCapabilities.length > 0 && Boolean(selectedCandidate)
      : Boolean(selectedCandidate), [credentialMode, manualCredentialValid, oauthCapabilities.length, selectedCandidate]);

  const chooseMode = (mode: CredentialMode) => {
    setCredentialMode(mode);
    setSelectedCandidate('');
    setError('');
  };

  const submit = async () => {
    if (!canSubmit) return;
    setSubmitting(true);
    setError('');
    const selected = visibleCandidates.find((candidate) => candidate.id === selectedCandidate);
    const input: ReauthorizeMonitorInput = {
      id: monitor.id,
      credentialMode,
      credentialKind: credentialMode === 'manual' ? credentialKind : selected?.kind ?? 'cli',
      credentialValue: credentialMode === 'manual'
        ? alibabaBssRequired
          ? JSON.stringify({ accessKeyId: accessKeyId.trim(), accessKeySecret, region: alibabaRegion })
          : alibabaCodingPlanRequired
            ? JSON.stringify({ cookieHeader: manualValue.trim(), region: alibabaConsoleRegion })
            : manualValue
        : undefined,
      credentialPath: credentialMode !== 'manual' ? selected?.path : undefined,
    };
    try {
      await backend.reauthorizeMonitor(input);
      setManualValue('');
      setAccessKeyId('');
      setAccessKeySecret('');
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

          <div className={`credential-mode-tabs${oauthCapabilities.length > 0 && !manualOnly ? ' credential-mode-tabs--three' : ''}`}>
            <button className={credentialMode === 'detected' ? 'is-active' : ''} disabled={manualOnly} onClick={() => chooseMode('detected')}><Search size={16} />{t('detectLocal')}</button>
            <button className={credentialMode === 'manual' ? 'is-active' : ''} onClick={() => chooseMode('manual')}><KeyRound size={16} />{t('manualInput')}</button>
            {oauthCapabilities.length > 0 && !manualOnly && <button className={credentialMode === 'oauth_cli' ? 'is-active' : ''} onClick={() => chooseMode('oauth_cli')}><LogIn size={16} />OAuth</button>}
          </div>

          {credentialMode === 'detected' && (
            <div>
              <p className="wizard-hint">{t('detectHint')}</p>
              <div className="credential-section-title"><h3>{t('detectedCredentials')}</h3><button className="button button--ghost button--small" disabled={detecting} onClick={() => void scanCredentials()}><RefreshCw size={14} className={detecting ? 'spin' : ''} />{locale === 'zh-CN' ? '重新扫描' : 'Rescan'}</button></div>
              {detecting ? <div className="detecting"><span className="spinner" />{locale === 'zh-CN' ? '正在扫描标准位置…' : 'Scanning standard locations…'}</div> : visibleCandidates.length ? (
                <div className="candidate-list">
                  {visibleCandidates.map((candidate) => (
                    <button key={candidate.id} className={selectedCandidate === candidate.id ? 'is-selected' : ''} onClick={() => setSelectedCandidate(candidate.id)}>
                      <CloudCog size={19} /><span><strong>{candidate.label}</strong><small>{candidate.path}{candidate.kind === 'cliproxyapi_codex_oauth' ? ` · ${locale === 'zh-CN' ? '只读引用，由 CLIProxyAPI 负责更新' : 'Read-only; updated by CLIProxyAPI'}` : ''}</small></span>{selectedCandidate === candidate.id && <Check size={16} />}
                    </button>
                  ))}
                </div>
              ) : <div className="no-candidates"><KeyRound size={22} /><strong>{t('noCredentials')}</strong><span>{locale === 'zh-CN' ? '可以切换到手动输入。' : 'Switch to manual entry to continue.'}</span></div>}
            </div>
          )}

          {credentialMode === 'manual' && (
            <div className="manual-credential-form">
              <p className="wizard-hint">{openAiAdminRequired
                ? locale === 'zh-CN'
                  ? 'OpenAI 组织成本接口只接受组织所有者创建的 Admin API Key（sk-admin-…）。普通项目 Key（sk-proj-…）无法查询组织成本。'
                  : 'The OpenAI organization costs API requires an Admin API key (sk-admin-…) created by an organization owner. Project keys (sk-proj-…) cannot read organization costs.'
                : alibabaBssRequired
                  ? locale === 'zh-CN'
                    ? '请使用仅授予只读账单权限的 RAM AccessKey。DashScope API Key 不能读取阿里云账户余额。'
                    : 'Use a RAM AccessKey restricted to read-only billing access. A DashScope API key cannot read Alibaba Cloud account balance.'
                  : alibabaCodingPlanRequired
                    ? locale === 'zh-CN'
                      ? '实验功能：粘贴 Coding Plan 控制台请求中的完整 Cookie Header。不会扫描浏览器或复用 Qwen OAuth。'
                      : 'Experimental: paste the full Cookie header from a Coding Plan console request. Browser scanning and Qwen OAuth reuse are disabled.'
                    : t('manualHint')}</p>
              {alibabaBssRequired ? <>
                <label><span>AccessKey ID</span><input type="password" autoComplete="off" value={accessKeyId} onChange={(event) => setAccessKeyId(event.target.value)} placeholder="LTAI…" /></label>
                <label><span>AccessKey Secret</span><input type="password" autoComplete="off" value={accessKeySecret} onChange={(event) => setAccessKeySecret(event.target.value)} placeholder="••••••••••••••••" /></label>
                <label><span>{locale === 'zh-CN' ? '账户区域' : 'Account region'}</span><select value={alibabaRegion} onChange={(event) => setAlibabaRegion(event.target.value)}><option value="cn-hangzhou">{locale === 'zh-CN' ? '中国站' : 'Alibaba Cloud China'}</option><option value="ap-southeast-1">{locale === 'zh-CN' ? '国际站' : 'Alibaba Cloud International'}</option></select></label>
              </> : alibabaCodingPlanRequired ? <>
                <label><span>{locale === 'zh-CN' ? '控制台区域' : 'Console region'}</span><select value={alibabaConsoleRegion} onChange={(event) => setAlibabaConsoleRegion(event.target.value)}><option value="intl">{locale === 'zh-CN' ? '国际站（Model Studio）' : 'International (Model Studio)'}</option><option value="cn">{locale === 'zh-CN' ? '中国站（百炼）' : 'China mainland (Bailian)'}</option></select></label>
                <label><span>Cookie Header</span><textarea autoComplete="off" spellCheck={false} rows={5} value={manualValue} onChange={(event) => setManualValue(event.target.value)} placeholder="Cookie: login_aliyunid_ticket=…; login_aliyunid_pk=…; sec_token=…" /></label>
                {manualValue.length > 0 && !manualCredentialValid && <div className="form-error">{locale === 'zh-CN' ? 'Cookie 必须包含 login_aliyunid_ticket、账号 Cookie 和 sec_token。' : 'The Cookie must contain login_aliyunid_ticket, an account cookie, and sec_token.'}</div>}
              </> : <>
                <label><span>{locale === 'zh-CN' ? '凭证类型' : 'Credential type'}</span><select value={credentialKind} onChange={(event) => setCredentialKind(event.target.value)}>{openAiAdminRequired
                  ? <option value="admin_api_key">OpenAI Admin API Key (sk-admin-…)</option>
                  : <><option value="api_key">API Key</option><option value="access_token">Access Token</option><option value="session">Session Token</option></>}</select></label>
                <label><span>{t('credentialValue')}</span><input type="password" autoComplete="off" value={manualValue} onChange={(event) => setManualValue(event.target.value)} placeholder={openAiAdminRequired ? 'sk-admin-…' : '••••••••••••••••'} /></label>
              </>}
              {openAiAdminRequired && manualValue.trim().length > 0 && !manualCredentialValid && <div className="form-error">{locale === 'zh-CN' ? '这不是 OpenAI Admin API Key。组织成本监控不能使用 sk-proj-… 项目 Key。' : 'This is not an OpenAI Admin API key. Organization cost monitoring cannot use an sk-proj-… project key.'}</div>}
            </div>
          )}

          {credentialMode === 'oauth_cli' && (
            <DelegatedOAuthPanel
              provider={monitor.provider}
              monitorType={monitor.monitorType}
              capabilities={oauthCapabilities}
              candidates={visibleCandidates}
              selectedCandidate={selectedCandidate}
              detecting={detecting}
              locale={locale}
              onSelectCandidate={setSelectedCandidate}
              onRescan={scanCredentials}
            />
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
