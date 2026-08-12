import { useEffect, useMemo, useState } from 'react';
import {
  ArrowLeft,
  Check,
  ChevronRight,
  CloudCog,
  Code2,
  KeyRound,
  Link2,
  LogIn,
  RefreshCw,
  Search,
  WalletCards,
  X,
} from 'lucide-react';
import { DelegatedOAuthPanel } from './DelegatedOAuthPanel';
import { ProviderMark } from './Primitives';
import { PROVIDERS, PROVIDER_MAP } from '../data/providers';
import { backend, isTauriRuntime } from '../lib/backend';
import { useI18n } from '../lib/i18n';
import type {
  AuthorizationConnection,
  Capability,
  CreateMonitorInput,
  CredentialCandidate,
  MonitorType,
  OAuthCapability,
  ProviderId,
} from '../types';

type CredentialMode = 'detected' | 'manual' | 'oauth_cli';

export function capabilityAvailable(
  capabilities: Capability[],
  provider: ProviderId,
  monitorType: MonitorType,
  nativeRuntime: boolean,
): boolean {
  return !nativeRuntime || capabilities.some((item) => item.provider === provider
    && item.monitorType === monitorType
    && item.status !== 'disabled');
}

export function connectionCompatible(
  connection: AuthorizationConnection,
  provider: ProviderId,
  capability: Capability | undefined,
  oauthAvailable: boolean,
  nativeRuntime: boolean,
): boolean {
  if (connection.provider !== provider || connection.status !== 'active') return false;
  if (connection.method === 'oauth_cli' && !oauthAvailable) return false;
  if (nativeRuntime && capability) {
    return connection.scopeId !== undefined && capability.acceptedScopes.includes(connection.scopeId);
  }
  return true;
}

export function AddMonitorModal({ initialType, connections, onClose, onCreated }: {
  initialType?: MonitorType;
  connections: AuthorizationConnection[];
  onClose: () => void;
  onCreated: () => void;
}) {
  const { t, locale } = useI18n();
  const [step, setStep] = useState(0);
  const [provider, setProvider] = useState<ProviderId>('openai');
  const [monitorType, setMonitorType] = useState<MonitorType>(initialType ?? 'coding');
  const [credentialMode, setCredentialMode] = useState<CredentialMode>('detected');
  const [connectionId, setConnectionId] = useState('');
  const [oauthCapabilities, setOauthCapabilities] = useState<OAuthCapability[]>([]);
  const [candidates, setCandidates] = useState<CredentialCandidate[]>([]);
  const [selectedCandidate, setSelectedCandidate] = useState('');
  const [detecting, setDetecting] = useState(false);
  const [manualValue, setManualValue] = useState('');
  const [accessKeyId, setAccessKeyId] = useState('');
  const [accessKeySecret, setAccessKeySecret] = useState('');
  const [alibabaRegion, setAlibabaRegion] = useState('cn-hangzhou');
  const [alibabaConsoleRegion, setAlibabaConsoleRegion] = useState('intl');
  const [credentialKind, setCredentialKind] = useState('api_key');
  const [accountName, setAccountName] = useState('');
  const [product, setProduct] = useState('');
  const [creating, setCreating] = useState(false);
  const [error, setError] = useState('');
  const [allCapabilities, setAllCapabilities] = useState<Capability[]>([]);

  const definition = PROVIDER_MAP[provider];
  const capability = allCapabilities.find(
    (item) => item.provider === provider && item.monitorType === monitorType,
  );
  // In the browser demo there is no native manifest, so everything is allowed;
  // in the desktop build only capabilities the manifest marks verified are enabled.
  const nativeRuntime = isTauriRuntime();
  const typeAvailable = capabilityAvailable(allCapabilities, provider, monitorType, nativeRuntime);
  const codingAvailable = capabilityAvailable(allCapabilities, provider, 'coding', nativeRuntime);
  const apiAvailable = capabilityAvailable(allCapabilities, provider, 'api', nativeRuntime);
  const products = capability?.products ?? (monitorType === 'coding' ? definition.codingProducts : definition.apiProducts);
  const openAiAdminRequired = provider === 'openai' && monitorType === 'api';
  const alibabaBssRequired = provider === 'alibaba' && monitorType === 'api';
  const alibabaCodingPlanRequired = provider === 'alibaba' && monitorType === 'coding';
  const manualOnly = alibabaBssRequired || alibabaCodingPlanRequired;
  const adapterPendingLabel = locale === 'zh-CN' ? '本版本 Adapter 待验证' : 'Adapter pending verification in this build';
  const codingUnavailableLabel = provider === 'alibaba'
    ? locale === 'zh-CN'
      ? 'Qwen Code OAuth、百炼工作空间 Key 与 Coding Plan 额度授权并不等同；只读额度接口待验证'
      : 'Qwen Code OAuth, Bailian workspace keys, and Coding Plan quota authorization are not equivalent; read-only quota access is pending verification'
    : adapterPendingLabel;
  const apiUnavailableLabel = provider === 'alibaba'
    ? locale === 'zh-CN'
      ? '账户余额需要只读 BSS AccessKey；DashScope API Key 不能读取账单余额'
      : 'Account balance requires a read-only BSS AccessKey; a DashScope API key cannot read billing balance'
    : provider === 'zhipu'
      ? locale === 'zh-CN'
        ? '账户接口的余额响应契约尚未得到脱敏实测确认，因此本版本不伪造支持'
        : 'The account-balance response contract still needs sanitized live validation, so this build does not claim support'
      : provider === 'google'
        ? locale === 'zh-CN'
          ? 'Gemini API Key 不能查询当前余额/用量；Cloud Quotas 需要独立 Google Cloud OAuth 与项目授权'
          : 'A Gemini API key cannot query current balance/usage; Cloud Quotas requires separate Google Cloud OAuth and project authorization'
        : adapterPendingLabel;
  const stepLabels = [t('stepProvider'), t('stepType'), t('stepCredential'), t('stepDetails')];

  const compatibleConnections = useMemo(() => connections.filter((connection) => connectionCompatible(
    connection,
    provider,
    capability,
    oauthCapabilities.length > 0,
    nativeRuntime,
  )), [connections, oauthCapabilities.length, provider, capability, nativeRuntime]);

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
    setProduct(products[0] ?? '');
  }, [provider, monitorType]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => {
    setCredentialKind(openAiAdminRequired
      ? 'admin_api_key'
      : alibabaBssRequired
        ? 'access_key_pair'
        : alibabaCodingPlanRequired
          ? 'alibaba_console_session'
          : 'api_key');
  }, [alibabaBssRequired, alibabaCodingPlanRequired, openAiAdminRequired]);

  useEffect(() => {
    let active = true;
    void backend.listCapabilities()
      .then((items) => { if (active) setAllCapabilities(items); })
      .catch(() => { if (active) setAllCapabilities([]); });
    return () => { active = false; };
  }, []);

  useEffect(() => {
    let active = true;
    setConnectionId('');
    setCredentialMode(manualOnly ? 'manual' : 'detected');
    setOauthCapabilities([]);
    setSelectedCandidate('');
    setCandidates([]);
    setManualValue('');
    setAccessKeyId('');
    setAccessKeySecret('');
    setError('');
    void backend.oauthCapabilities(provider, monitorType)
      .then((capabilities) => {
        if (active) setOauthCapabilities(capabilities);
      })
      .catch((cause) => {
        if (active) setError(cause instanceof Error ? cause.message : String(cause));
      });
    return () => { active = false; };
  }, [monitorType, provider]);

  const scanCredentials = async () => {
    setDetecting(true);
    setError('');
    try {
      const items = await backend.detectCredentials(provider);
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
    if (step !== 2 || connectionId || (credentialMode !== 'detected' && credentialMode !== 'oauth_cli')) return;
    void scanCredentials();
  }, [connectionId, credentialMode, provider, step]); // eslint-disable-line react-hooks/exhaustive-deps

  const canContinue = useMemo(() => {
    if (step === 0) return true;
    if (step === 1) return typeAvailable && products.length > 0;
    if (step === 2) {
      if (connectionId) return true;
      if (credentialMode === 'manual') return manualCredentialValid;
      if (credentialMode === 'oauth_cli' && oauthCapabilities.length === 0) return false;
      return Boolean(selectedCandidate);
    }
    return accountName.trim().length > 0 && product.length > 0;
  }, [accountName, connectionId, credentialMode, manualCredentialValid, oauthCapabilities.length, product, products.length, selectedCandidate, step, typeAvailable]);

  const create = async () => {
    if (!canContinue) return;
    setCreating(true);
    setError('');
    const selected = visibleCandidates.find((candidate) => candidate.id === selectedCandidate);
    const input: CreateMonitorInput = {
      provider,
      monitorType,
      product,
      accountName: accountName.trim(),
      connectionId: connectionId || undefined,
      credentialMode,
      credentialKind: connectionId
        ? ''
        : credentialMode === 'manual'
          ? credentialKind
          : selected?.kind ?? 'cli',
      credentialValue: !connectionId && credentialMode === 'manual'
        ? alibabaBssRequired
          ? JSON.stringify({ accessKeyId: accessKeyId.trim(), accessKeySecret, region: alibabaRegion })
          : alibabaCodingPlanRequired
            ? JSON.stringify({ cookieHeader: manualValue.trim(), region: alibabaConsoleRegion })
            : manualValue
        : undefined,
      credentialPath: !connectionId && credentialMode !== 'manual' ? selected?.path : undefined,
    };
    try {
      await backend.createMonitor(input);
      setManualValue('');
      setAccessKeyId('');
      setAccessKeySecret('');
      onCreated();
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setCreating(false);
    }
  };

  const chooseMode = (mode: CredentialMode) => {
    setConnectionId('');
    setCredentialMode(mode);
    setSelectedCandidate('');
    setError('');
  };

  return (
    <div className="modal-backdrop" role="presentation" onMouseDown={(event) => { if (event.target === event.currentTarget) onClose(); }}>
      <section className="modal add-monitor-modal" role="dialog" aria-modal="true" aria-labelledby="add-monitor-title">
        <header className="modal__header">
          <div><span className="eyebrow">{step + 1} / 4</span><h2 id="add-monitor-title">{t('addTitle')}</h2></div>
          <button className="icon-button" onClick={onClose} aria-label={t('cancel')}><X size={19} /></button>
        </header>

        <div className="wizard-progress">
          {stepLabels.map((label, index) => (
            <div key={label} className={index <= step ? 'is-active' : ''}>
              <span>{index < step ? <Check size={12} /> : index + 1}</span><small>{label}</small>
            </div>
          ))}
        </div>

        <div className="modal__body wizard-body">
          {step === 0 && (
            <div className="provider-picker">
              {PROVIDERS.map((item) => (
                <button key={item.id} className={provider === item.id ? 'is-selected' : ''} onClick={() => setProvider(item.id)}>
                  <ProviderMark provider={item.id} size="lg" />
                  <span><strong>{locale === 'zh-CN' ? item.nameZh : item.name}</strong><small>{[...item.codingProducts, ...item.apiProducts].join(' · ')}</small></span>
                  {provider === item.id && <Check size={17} />}
                </button>
              ))}
            </div>
          )}

          {step === 1 && (
            <div className="type-picker">
              <button className={monitorType === 'coding' ? 'is-selected' : ''} disabled={!definition.codingProducts.length || !codingAvailable} onClick={() => setMonitorType('coding')}>
                <span className="type-picker__icon"><Code2 size={23} /></span>
                <span><strong>{t('coding')}{capability?.status === 'experimental' && <em className="experimental-pill">{locale === 'zh-CN' ? '实验' : 'Experimental'}</em>}</strong><small>{definition.codingProducts.length ? `${products.join(' · ')}${!codingAvailable ? ` · ${codingUnavailableLabel}` : ''}` : locale === 'zh-CN' ? '当前没有可查询的编码订阅' : 'No queryable coding plan currently'}</small></span>
                {monitorType === 'coding' && definition.codingProducts.length > 0 && codingAvailable && <Check size={17} />}
              </button>
              <button className={monitorType === 'api' ? 'is-selected' : ''} disabled={!definition.apiProducts.length || !apiAvailable} onClick={() => setMonitorType('api')}>
                <span className="type-picker__icon"><WalletCards size={23} /></span>
                <span><strong>{t('api')}</strong><small>{`${definition.apiProducts.join(' · ')}${!apiAvailable ? ` · ${apiUnavailableLabel}` : ''}`}</small></span>
                {monitorType === 'api' && definition.apiProducts.length > 0 && apiAvailable && <Check size={17} />}
              </button>
            </div>
          )}

          {step === 2 && (
            <div className="credential-step">
              {compatibleConnections.length > 0 && (
                <div className="existing-connection-picker">
                  <div><Link2 size={17} /><span><strong>{locale === 'zh-CN' ? '复用已有授权连接' : 'Reuse an authorization connection'}</strong><small>{locale === 'zh-CN' ? '一个连接可供多个兼容监控项使用。' : 'One connection can serve multiple compatible monitors.'}</small></span></div>
                  <select value={connectionId} onChange={(event) => setConnectionId(event.target.value)}>
                    <option value="">{locale === 'zh-CN' ? '新建授权连接' : 'Create a new connection'}</option>
                    {compatibleConnections.map((connection) => <option key={connection.id} value={connection.id}>{connection.providerIdentity ?? connection.label} · {connection.linkedMonitorCount}</option>)}
                  </select>
                </div>
              )}

              {!connectionId && <>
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
                        ? 'OpenAI 组织成本接口只接受组织所有者创建的 Admin API Key（sk-admin-…）。普通项目 Key（sk-proj-…）只能调用模型，无法查询组织成本。'
                        : 'The OpenAI organization costs API requires an Admin API key (sk-admin-…) created by an organization owner. Project keys (sk-proj-…) can call models but cannot read organization costs.'
                      : alibabaBssRequired
                        ? locale === 'zh-CN'
                          ? '账户余额通过阿里云官方 BSS QueryAccountBalance OpenAPI 查询。请创建只授予只读账单权限的 RAM AccessKey；DashScope API Key 无法读取账户余额。'
                          : 'Account balance uses the official Alibaba Cloud BSS QueryAccountBalance API. Use a RAM AccessKey restricted to read-only billing access; a DashScope API key cannot read account balance.'
                        : alibabaCodingPlanRequired
                          ? locale === 'zh-CN'
                            ? '实验功能：粘贴阿里云 Coding Plan 控制台请求中的完整 Cookie Header。它只会存入系统钥匙串，并发送到所选区域的固定阿里云控制台域名。不会扫描浏览器，也不会复用 Qwen OAuth。'
                            : 'Experimental: paste the full Cookie header from an Alibaba Coding Plan console request. It is stored only in the OS credential vault and sent only to the fixed console host for the selected region. Browser scanning and Qwen OAuth reuse are disabled.'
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
                    provider={provider}
                    monitorType={monitorType}
                    capabilities={oauthCapabilities}
                    candidates={visibleCandidates}
                    selectedCandidate={selectedCandidate}
                    detecting={detecting}
                    locale={locale}
                    onSelectCandidate={setSelectedCandidate}
                    onRescan={scanCredentials}
                  />
                )}
              </>}

              {connectionId && <div className="connection-selected-note"><Check size={18} /><div><strong>{locale === 'zh-CN' ? '将复用此授权连接' : 'This authorization connection will be reused'}</strong><span>{locale === 'zh-CN' ? '删除新监控项不会删除或修改该共享连接。' : 'Deleting the new monitor will not remove or modify the shared connection.'}</span></div></div>}
            </div>
          )}

          {step === 3 && (
            <div className="details-form">
              <div className="selected-provider-summary"><ProviderMark provider={provider} size="lg" /><span><strong>{locale === 'zh-CN' ? definition.nameZh : definition.name}</strong><small>{monitorType === 'coding' ? t('coding') : t('api')}</small></span></div>
              <label><span>{t('product')}</span><select value={product} onChange={(event) => setProduct(event.target.value)}>{products.map((item) => <option key={item} value={item}>{item}</option>)}</select></label>
              <label><span>{t('displayName')}</span><input autoFocus value={accountName} onChange={(event) => setAccountName(event.target.value)} placeholder={locale === 'zh-CN' ? '例如：工作账号' : 'e.g. Work account'} /></label>
              <div className="validation-note"><Check size={16} /><span>{locale === 'zh-CN' ? '创建后将立即验证授权连接并获取第一份快照。' : 'The authorization connection will be validated and the first snapshot fetched after creation.'}</span></div>
            </div>
          )}

          {error && <div className="form-error">{error}</div>}
        </div>

        <footer className="modal__footer">
          <button className="button button--ghost" onClick={step === 0 ? onClose : () => setStep((value) => value - 1)}>{step === 0 ? t('cancel') : <><ArrowLeft size={16} />{t('back')}</>}</button>
          {step < 3 ? (
            <button className="button button--primary" disabled={!canContinue} onClick={() => setStep((value) => value + 1)}>{t('continue')}<ChevronRight size={16} /></button>
          ) : (
            <button className="button button--primary" disabled={!canContinue || creating} onClick={create}>{creating ? <span className="spinner spinner--tiny" /> : <Check size={16} />}{t('create')}</button>
          )}
        </footer>
      </section>
    </div>
  );
}
