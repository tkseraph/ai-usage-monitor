import { invoke } from '@tauri-apps/api/core';
import { DEFAULT_ALERT_RULE, DEFAULT_SETTINGS, DEMO_HISTORY, DEMO_MONITORS } from '../data/demo';
import type {
  AlertRule,
  AppSettings,
  AuthorizationConnection,
  BackupExportResult,
  BackupImportResult,
  CreateMonitorInput,
  CredentialCandidate,
  DelegatedCliOAuthSessionView,
  DiagnosticExportResult,
  HistoryPoint,
  HistoryBatch,
  HistoryCursor,
  Monitor,
  MonitorType,
  OAuthCapability,
  OAuthSessionView,
  ProviderId,
  ReauthorizeMonitorInput,
  RefreshBatchResult,
  SetAlertRuleInput,
  SwitchMonitorConnectionInput,
  Capability,
} from '../types';

const MONITOR_KEY = 'usage-monitor-demo-monitors-v1';
const CONNECTION_KEY = 'usage-monitor-demo-connections-v1';
const HISTORY_KEY = 'usage-monitor-demo-history-v1';
const SETTINGS_KEY = 'usage-monitor-settings-v1';

export const isTauriRuntime = () => '__TAURI_INTERNALS__' in window;

// Browser-demo copy of the native capability manifest. Kept structurally
// identical to `src-tauri/src/capabilities.rs` so the demo renders the same
// Add/Reauthorize choices; the native build is always authoritative.
const DEMO_CAPABILITIES: Capability[] = [
  { id: 'openai.codex.usage', provider: 'openai', monitorType: 'coding', products: ['Codex'], status: 'verified', acceptedScopes: ['openai.codex.oauth'], sourceLabel: 'Codex CLI / CLIProxyAPI OAuth' },
  { id: 'openai.organization.costs', provider: 'openai', monitorType: 'api', products: ['OpenAI API'], status: 'verified', acceptedScopes: ['openai.admin_api_key'], sourceLabel: 'OpenAI organization costs (Admin API key)' },
  { id: 'alibaba.coding_plan.usage', provider: 'alibaba', monitorType: 'coding', products: ['Alibaba Coding Plan'], status: 'experimental', acceptedScopes: ['alibaba.coding_plan.console_session'], sourceLabel: 'Alibaba Coding Plan Console RPC · experimental' },
  { id: 'alibaba.bss.account_balance', provider: 'alibaba', monitorType: 'api', products: ['Alibaba Cloud account balance', 'Model Studio / DashScope'], status: 'verified', acceptedScopes: ['alibaba.bss.access_key'], sourceLabel: 'Alibaba Cloud BSS QueryAccountBalance API' },
  { id: 'zhipu.glm.coding_usage', provider: 'zhipu', monitorType: 'coding', products: ['GLM Coding Plan'], status: 'verified', acceptedScopes: ['zhipu.glm.api_key'], sourceLabel: 'GLM Coding Plan' },
  { id: 'zhipu.api.balance', provider: 'zhipu', monitorType: 'api', products: ['BigModel API'], status: 'disabled', acceptedScopes: ['zhipu.glm.api_key'], sourceLabel: 'Zhipu account balance contract pending verification' },
  { id: 'moonshot.kimi.coding_usage', provider: 'moonshot', monitorType: 'coding', products: ['Kimi Coding'], status: 'verified', acceptedScopes: ['moonshot.kimi.access_token'], sourceLabel: 'Kimi Coding' },
  { id: 'moonshot.api.balance', provider: 'moonshot', monitorType: 'api', products: ['Moonshot API'], status: 'verified', acceptedScopes: ['moonshot.api_key'], sourceLabel: 'Moonshot API balance' },
  { id: 'deepseek.api.balance', provider: 'deepseek', monitorType: 'api', products: ['DeepSeek API'], status: 'verified', acceptedScopes: ['deepseek.api_key'], sourceLabel: 'DeepSeek API balance' },
  { id: 'google.gemini.code_assist', provider: 'google', monitorType: 'coding', products: ['Gemini CLI', 'Gemini Code Assist'], status: 'verified', acceptedScopes: ['google.gemini.oauth'], sourceLabel: 'Gemini Code Assist internal quota' },
  { id: 'google.gemini.api_quota', provider: 'google', monitorType: 'api', products: ['Gemini API'], status: 'disabled', acceptedScopes: ['google.gemini.api_key'], sourceLabel: 'Gemini API quota authorization pending' },
  { id: 'anthropic.claude.usage', provider: 'anthropic', monitorType: 'coding', products: ['Claude Code'], status: 'verified', acceptedScopes: ['anthropic.claude.oauth'], sourceLabel: 'Claude Code usage' },
  { id: 'anthropic.organization.costs', provider: 'anthropic', monitorType: 'api', products: ['Anthropic API'], status: 'verified', acceptedScopes: ['anthropic.admin_api_key'], sourceLabel: 'Anthropic organization costs (Admin API key)' },
];

const pause = (ms: number) => new Promise((resolve) => window.setTimeout(resolve, ms));

const demoDelegatedOAuthSessions = new Map<string, {
  view: DelegatedCliOAuthSessionView;
  startedAt: number;
}>();

function inspectDemoDelegatedOAuth(sessionId: string): DelegatedCliOAuthSessionView {
  const session = demoDelegatedOAuthSessions.get(sessionId);
  if (!session) throw new Error('Browser demo OAuth session not found');
  if (session.view.phase === 'starting' && Date.now() - session.startedAt >= 600) {
    session.view = {
      ...session.view,
      phase: 'awaiting_authorization',
      browserOpened: true,
      userCode: session.view.flow === 'device' ? 'DEMO-CODE' : undefined,
    };
  }
  if (session.view.phase === 'awaiting_authorization' && Date.now() - session.startedAt >= 2_000) {
    session.view = { ...session.view, phase: 'completed', candidateCount: 1 };
  }
  return { ...session.view };
}

function normalizeAlertRule(rule: Partial<AlertRule> | undefined, monitorType: MonitorType): AlertRule {
  const warningCandidate = typeof rule?.quotaWarningPercent === 'number' ? rule.quotaWarningPercent : Number.NaN;
  const criticalCandidate = typeof rule?.quotaCriticalPercent === 'number' ? rule.quotaCriticalPercent : Number.NaN;
  const failureCandidate = typeof rule?.consecutiveFailureThreshold === 'number' ? rule.consecutiveFailureThreshold : Number.NaN;
  const quotaWarningPercent = Number.isFinite(warningCandidate)
    ? Math.min(100, Math.max(0, warningCandidate))
    : DEFAULT_ALERT_RULE.quotaWarningPercent;
  const quotaCriticalPercent = Math.min(
    quotaWarningPercent,
    Number.isFinite(criticalCandidate)
      ? Math.min(100, Math.max(0, criticalCandidate))
      : DEFAULT_ALERT_RULE.quotaCriticalPercent,
  );
  const apiCandidate = typeof rule?.apiBalanceThreshold === 'number' ? rule.apiBalanceThreshold : Number.NaN;
  const apiBalanceThreshold = monitorType === 'api'
    && Number.isFinite(apiCandidate)
    && apiCandidate >= 0
    ? apiCandidate
    : undefined;

  return {
    enabled: typeof rule?.enabled === 'boolean' ? rule.enabled : DEFAULT_ALERT_RULE.enabled,
    quotaWarningPercent,
    quotaCriticalPercent,
    apiBalanceThreshold,
    consecutiveFailureThreshold: Number.isFinite(failureCandidate)
      ? Math.min(20, Math.max(1, Math.round(failureCandidate)))
      : DEFAULT_ALERT_RULE.consecutiveFailureThreshold,
    notifyAuthFailure: typeof rule?.notifyAuthFailure === 'boolean'
      ? rule.notifyAuthFailure
      : DEFAULT_ALERT_RULE.notifyAuthFailure,
  };
}

function normalizeMonitor(monitor: Monitor): Monitor {
  return {
    ...monitor,
    alertRule: normalizeAlertRule(monitor.alertRule, monitor.monitorType),
  };
}

function initialMonitors(): Monitor[] {
  return DEMO_MONITORS.map((monitor) => ({
    ...monitor,
    connectionId: monitor.connectionId ?? `demo-connection-${monitor.id}`,
    alertRule: normalizeAlertRule(monitor.alertRule, monitor.monitorType),
    sourceKind: 'demo',
    sourceLabel: `演示 · ${monitor.sourceLabel}`,
  }));
}

function demoConnectionMethod(monitor: Monitor): AuthorizationConnection['method'] {
  if (monitor.sourceLabel.toLowerCase().includes('oauth')) return 'oauth_cli';
  if (monitor.credentialSource?.startsWith('~/')) return 'detected_cli';
  return 'manual';
}

function initialConnections(monitors = initialMonitors()): AuthorizationConnection[] {
  const now = new Date().toISOString();
  return monitors.map((monitor) => {
    const method = demoConnectionMethod(monitor);
    return {
      id: monitor.connectionId ?? `demo-connection-${monitor.id}`,
      provider: monitor.provider,
      method,
      credentialKind: method === 'manual' ? 'api_key' : 'cli',
      label: method === 'oauth_cli'
        ? '演示 · OAuth through official CLI'
        : method === 'detected_cli'
          ? '演示 · Detected CLI credential'
          : '演示 · Secure credential',
      providerIdentity: monitor.providerIdentity,
      status: monitor.status === 'auth_required' ? 'auth_required' : 'active',
      linkedMonitorCount: 1,
      createdAt: now,
      updatedAt: now,
    };
  });
}

function readDemoMonitors(): Monitor[] {
  const raw = localStorage.getItem(MONITOR_KEY);
  if (!raw) {
    const monitors = initialMonitors();
    localStorage.setItem(MONITOR_KEY, JSON.stringify(monitors));
    return monitors;
  }
  const monitors = (JSON.parse(raw) as Monitor[]).map((monitor) => normalizeMonitor({
    ...monitor,
    connectionId: monitor.connectionId ?? `demo-connection-${monitor.id}`,
  }));
  localStorage.setItem(MONITOR_KEY, JSON.stringify(monitors));
  return monitors;
}

function writeDemoMonitors(monitors: Monitor[]) {
  localStorage.setItem(MONITOR_KEY, JSON.stringify(monitors));
}

function readDemoConnections(): AuthorizationConnection[] {
  const monitors = readDemoMonitors();
  const raw = localStorage.getItem(CONNECTION_KEY);
  const stored = raw ? JSON.parse(raw) as AuthorizationConnection[] : initialConnections(monitors);
  const knownIds = new Set(stored.map((connection) => connection.id));
  for (const connection of initialConnections(monitors)) {
    if (!knownIds.has(connection.id)) {
      stored.push(connection);
      knownIds.add(connection.id);
    }
  }
  const counts = monitors.reduce<Record<string, number>>((result, monitor) => {
    if (monitor.connectionId) result[monitor.connectionId] = (result[monitor.connectionId] ?? 0) + 1;
    return result;
  }, {});
  const connections = stored.map((connection) => ({
    ...connection,
    linkedMonitorCount: counts[connection.id] ?? 0,
  }));
  localStorage.setItem(CONNECTION_KEY, JSON.stringify(connections));
  return connections;
}

function writeDemoConnections(connections: AuthorizationConnection[]) {
  localStorage.setItem(CONNECTION_KEY, JSON.stringify(connections));
}

function readDemoHistory(): HistoryPoint[] {
  const raw = localStorage.getItem(HISTORY_KEY);
  if (!raw) {
    localStorage.setItem(HISTORY_KEY, JSON.stringify(DEMO_HISTORY));
    return DEMO_HISTORY;
  }
  return JSON.parse(raw) as HistoryPoint[];
}

function appendHistory(monitor: Monitor) {
  const history = readDemoHistory();
  history.push({
    id: `${monitor.id}-${Date.now()}`,
    monitorId: monitor.id,
    capturedAt: new Date().toISOString(),
    balance: monitor.balance,
    balanceBreakdown: monitor.balanceBreakdown,
    remainingPercent: monitor.usageWindows[0]?.remainingPercent,
    cycleSpend: monitor.cycleSpend,
    budget: monitor.budget,
    currency: monitor.currency,
    failureCategory: monitor.failureCategory,
    usageWindows: monitor.usageWindows,
    status: monitor.status,
  });
  localStorage.setItem(HISTORY_KEY, JSON.stringify(history));
}

function simulatedRefresh(monitor: Monitor): Monitor {
  const usageWindows = monitor.usageWindows.map((window) => {
    if (window.remainingPercent === undefined) return window;
    const drop = Math.random() > 0.8 ? 1 : 0;
    const remainingPercent = Math.max(0, window.remainingPercent - drop);
    return { ...window, remainingPercent, usedPercent: 100 - remainingPercent };
  });
  const balance = monitor.balance === undefined ? undefined : Math.max(0, Number((monitor.balance - Math.random() * 0.35).toFixed(2)));
  const now = new Date().toISOString();
  return {
    ...monitor,
    usageWindows,
    balance,
    status: 'healthy',
    lastSuccessAt: now,
    lastAttemptAt: now,
    errorMessage: undefined,
    nextRetryAt: undefined,
    consecutiveFailures: 0,
  };
}

type BackupMonitor = Omit<Pick<Monitor,
  'id' | 'connectionId' | 'provider' | 'product' | 'accountName' | 'providerIdentity' | 'monitorType' |
  'planTier' | 'billingMode' | 'currency' | 'balance' | 'balanceBreakdown' | 'cycleSpend' | 'budget' |
  'usageWindows' | 'alertRule' | 'sourceKind' | 'sourceLabel' | 'lastSuccessAt' | 'autoRefresh' | 'archived'
>, 'alertRule'> & { alertRule?: AlertRule };

interface BackupConnection {
  id: string;
  provider: ProviderId;
  method: AuthorizationConnection['method'];
  credentialKind: string;
  label: string;
}

interface BrowserBackupBundle {
  schemaVersion: 1 | 2 | 3 | 4;
  application: 'com.ai-usage-monitor.desktop';
  exportedAt: string;
  settings: AppSettings;
  connections?: BackupConnection[];
  monitors: BackupMonitor[];
  history: HistoryPoint[];
}

const BACKUP_PROVIDER_IDS: ProviderId[] = ['openai', 'alibaba', 'zhipu', 'moonshot', 'deepseek', 'google', 'anthropic'];

function isBackupMonitor(value: unknown): value is BackupMonitor {
  if (!value || typeof value !== 'object') return false;
  const monitor = value as Partial<BackupMonitor>;
  return typeof monitor.id === 'string'
    && typeof monitor.product === 'string'
    && typeof monitor.accountName === 'string'
    && typeof monitor.sourceLabel === 'string'
    && BACKUP_PROVIDER_IDS.includes(monitor.provider as ProviderId)
    && (monitor.monitorType === 'coding' || monitor.monitorType === 'api')
    && Array.isArray(monitor.usageWindows)
    && typeof monitor.autoRefresh === 'boolean'
    && typeof monitor.archived === 'boolean';
}

function toBackupMonitor(monitor: Monitor): BackupMonitor {
  return {
    id: monitor.id,
    connectionId: monitor.connectionId,
    provider: monitor.provider,
    product: monitor.product,
    accountName: monitor.accountName,
    providerIdentity: monitor.providerIdentity,
    monitorType: monitor.monitorType,
    planTier: monitor.planTier,
    billingMode: monitor.billingMode,
    currency: monitor.currency,
    balance: monitor.balance,
    balanceBreakdown: monitor.balanceBreakdown,
    cycleSpend: monitor.cycleSpend,
    budget: monitor.budget,
    usageWindows: monitor.usageWindows,
    alertRule: monitor.alertRule,
    sourceKind: monitor.sourceKind,
    sourceLabel: monitor.sourceKind === 'official'
      ? 'Official Provider API'
      : monitor.sourceKind === 'internal'
        ? 'Provider internal read-only source'
        : monitor.sourceKind === 'demo'
          ? 'Demo data'
          : 'Local credential source',
    lastSuccessAt: monitor.lastSuccessAt,
    autoRefresh: monitor.autoRefresh,
    archived: monitor.archived,
  };
}

function downloadJson(filename: string, contents: string) {
  const url = URL.createObjectURL(new Blob([contents], { type: 'application/json' }));
  const anchor = document.createElement('a');
  anchor.href = url;
  anchor.download = filename;
  anchor.style.display = 'none';
  document.body.appendChild(anchor);
  anchor.click();
  anchor.remove();
  window.setTimeout(() => URL.revokeObjectURL(url), 1_000);
}

function pickJsonFile(): Promise<File | undefined> {
  return new Promise((resolve) => {
    const input = document.createElement('input');
    input.type = 'file';
    input.accept = 'application/json,.json';
    input.style.display = 'none';
    let settled = false;
    const finish = (file?: File) => {
      if (settled) return;
      settled = true;
      input.remove();
      resolve(file);
    };
    input.addEventListener('change', () => finish(input.files?.[0]), { once: true });
    window.addEventListener('focus', () => window.setTimeout(() => finish(input.files?.[0]), 300), { once: true });
    document.body.appendChild(input);
    input.click();
  });
}

export const backend = {
  async listMonitors(includeArchived = false): Promise<Monitor[]> {
    if (isTauriRuntime()) return invoke<Monitor[]>('list_monitors', { includeArchived });
    return readDemoMonitors().filter((monitor) => includeArchived || !monitor.archived);
  },

  async listConnections(): Promise<AuthorizationConnection[]> {
    if (isTauriRuntime()) return invoke<AuthorizationConnection[]>('list_connections');
    return readDemoConnections();
  },

  async listCapabilities(): Promise<Capability[]> {
    if (isTauriRuntime()) return invoke<Capability[]>('list_capabilities');
    return DEMO_CAPABILITIES;
  },

  async oauthCapabilities(provider: ProviderId, monitorType: MonitorType): Promise<OAuthCapability[]> {
    if (isTauriRuntime()) return invoke<OAuthCapability[]>('oauth_capabilities', { provider, monitorType });
    if (monitorType !== 'coding') return [];
    const cliNames: Partial<Record<ProviderId, string>> = {
      openai: 'Codex CLI',
      anthropic: 'Claude Code',
      google: 'Gemini CLI',
      alibaba: 'Qwen Code',
      moonshot: 'Kimi CLI',
    };
    const cliName = cliNames[provider];
    const delegatedFlow: OAuthCapability['delegatedFlow'] = provider === 'openai' || provider === 'moonshot'
      ? 'device'
      : provider === 'anthropic'
        ? 'browser'
        : 'interactive';
    const launchSupported = delegatedFlow !== 'interactive';
    return cliName ? [{
      provider,
      monitorType,
      method: 'oauth_cli',
      label: launchSupported
        ? `演示 · Authorization link through ${cliName}`
        : `演示 · OAuth through ${cliName}`,
      description: launchSupported
        ? `Browser demo only. The desktop app starts the official ${cliName}; the CLI owns the authorization link and credential file.`
        : `Browser demo only. Complete the interactive sign-in in the official ${cliName}, then rescan.`,
      cliName,
      cliInstalled: launchSupported,
      launchSupported,
      delegatedFlow,
    }] : [];
  },

  async beginDelegatedCliOAuth(provider: ProviderId, monitorType: MonitorType): Promise<DelegatedCliOAuthSessionView> {
    if (isTauriRuntime()) {
      return invoke<DelegatedCliOAuthSessionView>('begin_delegated_cli_oauth', { provider, monitorType });
    }
    const capabilities = await this.oauthCapabilities(provider, monitorType);
    const capability = capabilities.find((item) => item.method === 'oauth_cli');
    if (!capability?.launchSupported) throw new Error('Browser demo: this official CLI requires an interactive terminal sign-in.');
    const sessionId = `demo-${provider}-${Date.now()}`;
    const view: DelegatedCliOAuthSessionView = {
      sessionId,
      provider,
      monitorType,
      cliName: capability.cliName ?? 'Official CLI',
      flow: capability.delegatedFlow ?? 'browser',
      phase: 'starting',
      expiresAt: new Date(Date.now() + 15 * 60_000).toISOString(),
      browserOpened: false,
    };
    demoDelegatedOAuthSessions.set(sessionId, { view, startedAt: Date.now() });
    return { ...view };
  },

  async inspectDelegatedCliOAuth(sessionId: string): Promise<DelegatedCliOAuthSessionView> {
    if (isTauriRuntime()) {
      return invoke<DelegatedCliOAuthSessionView>('inspect_delegated_cli_oauth', { sessionId });
    }
    return inspectDemoDelegatedOAuth(sessionId);
  },

  async cancelDelegatedCliOAuth(sessionId: string): Promise<DelegatedCliOAuthSessionView> {
    if (isTauriRuntime()) {
      return invoke<DelegatedCliOAuthSessionView>('cancel_delegated_cli_oauth', { sessionId });
    }
    const session = demoDelegatedOAuthSessions.get(sessionId);
    if (!session) throw new Error('Browser demo OAuth session not found');
    if (!['completed', 'cancelled', 'expired', 'failed'].includes(session.view.phase)) {
      session.view = { ...session.view, phase: 'cancelled', errorCategory: undefined };
    }
    return { ...session.view };
  },

  async beginOAuthAuthorization(provider: ProviderId, monitorType: MonitorType): Promise<OAuthSessionView> {
    if (isTauriRuntime()) {
      return invoke<OAuthSessionView>('begin_oauth_authorization', { provider, monitorType });
    }
    throw new Error('Browser demo: app-managed OAuth is disabled and no real Provider login is opened.');
  },

  async inspectOAuthAuthorization(sessionId: string): Promise<OAuthSessionView> {
    if (isTauriRuntime()) {
      return invoke<OAuthSessionView>('inspect_oauth_authorization', { sessionId });
    }
    throw new Error('Browser demo OAuth session not found');
  },

  async cancelOAuthAuthorization(sessionId: string): Promise<OAuthSessionView> {
    if (isTauriRuntime()) {
      return invoke<OAuthSessionView>('cancel_oauth_authorization', { sessionId });
    }
    throw new Error('Browser demo OAuth session not found');
  },

  async finalizeOAuthAuthorization(sessionId: string): Promise<AuthorizationConnection> {
    if (isTauriRuntime()) {
      return invoke<AuthorizationConnection>('finalize_oauth_authorization', { sessionId });
    }
    throw new Error('Browser demo OAuth session not found');
  },

  async deleteConnection(id: string): Promise<void> {
    if (isTauriRuntime()) return invoke<void>('delete_connection', { id });
    const connection = readDemoConnections().find((item) => item.id === id);
    if (!connection) throw new Error('Authorization connection not found');
    if (connection.linkedMonitorCount > 0) throw new Error('Disconnect all linked monitors before removing this connection');
    writeDemoConnections(readDemoConnections().filter((item) => item.id !== id));
  },

  async switchMonitorConnection(input: SwitchMonitorConnectionInput): Promise<Monitor> {
    if (isTauriRuntime()) return invoke<Monitor>('switch_monitor_connection', { input });
    const connections = readDemoConnections();
    const connection = connections.find((item) => item.id === input.connectionId);
    const monitors = readDemoMonitors();
    const index = monitors.findIndex((monitor) => monitor.id === input.monitorId);
    if (!connection || index < 0) throw new Error('Monitor or authorization connection not found');
    if (connection.provider !== monitors[index].provider) throw new Error('The selected connection belongs to a different Provider');
    if (connection.status !== 'active') throw new Error('The selected connection requires reauthorization');
    const refreshed = simulatedRefresh({
      ...monitors[index],
      connectionId: connection.id,
      providerIdentity: connection.providerIdentity ?? monitors[index].providerIdentity,
      sourceKind: 'demo',
      sourceLabel: '演示 · 已切换授权连接',
      credentialSource: connection.label,
    });
    monitors[index] = refreshed;
    writeDemoMonitors(monitors);
    readDemoConnections();
    return refreshed;
  },

  async listHistory(monitorId?: string): Promise<HistoryPoint[]> {
    if (isTauriRuntime()) return invoke<HistoryPoint[]>('list_history', { monitorId: monitorId ?? null });
    const all = readDemoHistory();
    return monitorId ? all.filter((point) => point.monitorId === monitorId) : all;
  },

  async listHistoryPage(monitorId: string, since?: string, before?: HistoryCursor, limit = 500): Promise<HistoryBatch> {
    limit = Math.max(1, Math.min(1000, limit));
    if (isTauriRuntime()) return invoke<HistoryBatch>('list_history_page', {monitorId, since: since ?? null, before: before ?? null, limit});
    const points = readDemoHistory().filter(p => p.monitorId === monitorId
      && (!since || Date.parse(p.capturedAt) >= Date.parse(since))
      && (!before || Date.parse(p.capturedAt) < Date.parse(before.capturedAt)
        || (Date.parse(p.capturedAt) === Date.parse(before.capturedAt) && p.id < before.id)))
      .sort((a,b) => Date.parse(b.capturedAt) - Date.parse(a.capturedAt) || (a.id < b.id ? 1 : a.id > b.id ? -1 : 0));
    const batch = points.slice(0, limit);
    const last = batch.at(-1);
    return { points: batch, nextCursor: points.length > limit && last ? {capturedAt: last.capturedAt, id: last.id} : null };
  },

  async clearHistory(monitorId?: string): Promise<number> {
    if (isTauriRuntime()) return invoke<number>('clear_history', { monitorId: monitorId ?? null });
    const history = readDemoHistory();
    const retained = monitorId ? history.filter((point) => point.monitorId !== monitorId) : [];
    localStorage.setItem(HISTORY_KEY, JSON.stringify(retained));
    return history.length - retained.length;
  },

  async refreshMonitor(id: string): Promise<Monitor> {
    if (isTauriRuntime()) return invoke<Monitor>('refresh_monitor', { id });
    const beforeRefresh = readDemoMonitors().find((monitor) => monitor.id === id);
    if (!beforeRefresh) throw new Error('Monitor not found');
    if (beforeRefresh.nextRetryAt && new Date(beforeRefresh.nextRetryAt).getTime() > Date.now()) {
      throw new Error(`Browser demo: refresh is paused until ${beforeRefresh.nextRetryAt}`);
    }
    await pause(650 + Math.random() * 500);
    const monitors = readDemoMonitors();
    const index = monitors.findIndex((monitor) => monitor.id === id);
    if (index < 0) throw new Error('Monitor not found');
    const refreshed = simulatedRefresh(monitors[index]);
    monitors[index] = refreshed;
    writeDemoMonitors(monitors);
    appendHistory(refreshed);
    return refreshed;
  },

  async refreshAll(monitorType: MonitorType): Promise<RefreshBatchResult> {
    if (isTauriRuntime()) return invoke<RefreshBatchResult>('refresh_all', { monitorType });
    const targets = readDemoMonitors().filter((monitor) => monitor.monitorType === monitorType && !monitor.archived);
    const refreshed: Monitor[] = [];
    for (const target of targets) {
      refreshed.push(await this.refreshMonitor(target.id));
    }
    return { updated: refreshed, skipped: [], failed: [] };
  },

  async setMonitorAutoRefresh(id: string, enabled: boolean): Promise<Monitor> {
    if (isTauriRuntime()) return invoke<Monitor>('set_monitor_auto_refresh', { id, enabled });
    const monitors = readDemoMonitors();
    const monitor = monitors.find((item) => item.id === id);
    if (!monitor) throw new Error('Monitor not found');
    monitor.autoRefresh = enabled;
    writeDemoMonitors(monitors);
    return monitor;
  },

  async setMonitorAlertRule(input: SetAlertRuleInput): Promise<Monitor> {
    if (isTauriRuntime()) return invoke<Monitor>('set_monitor_alert_rule', { input });
    const monitors = readDemoMonitors();
    const monitor = monitors.find((item) => item.id === input.id);
    if (!monitor) throw new Error('Monitor not found');
    monitor.alertRule = normalizeAlertRule(input.rule, monitor.monitorType);
    writeDemoMonitors(monitors);
    return monitor;
  },

  async archiveMonitor(id: string, archived: boolean): Promise<void> {
    if (isTauriRuntime()) return invoke<void>('set_monitor_archived', { id, archived });
    const monitors = readDemoMonitors();
    const monitor = monitors.find((item) => item.id === id);
    if (monitor) monitor.archived = archived;
    writeDemoMonitors(monitors);
  },

  async deleteMonitor(id: string): Promise<void> {
    if (isTauriRuntime()) return invoke<void>('delete_monitor', { id });
    const monitors = readDemoMonitors();
    const monitor = monitors.find((item) => item.id === id);
    if (!monitor) throw new Error('Monitor not found');
    if (!monitor.archived) throw new Error('Archive the monitor before deleting it permanently');
    writeDemoMonitors(monitors.filter((item) => item.id !== id));
    localStorage.setItem(HISTORY_KEY, JSON.stringify(readDemoHistory().filter((point) => point.monitorId !== id)));
  },

  async createMonitor(input: CreateMonitorInput): Promise<Monitor> {
    if (isTauriRuntime()) return invoke<Monitor>('create_monitor', { input });
    await pause(700);
    const now = new Date().toISOString();
    const connections = readDemoConnections();
    let connection = input.connectionId
      ? connections.find((item) => item.id === input.connectionId)
      : undefined;
    if (input.connectionId && !connection) throw new Error('Authorization connection not found');
    if (connection && (connection.provider !== input.provider || connection.status !== 'active')) {
      throw new Error('The selected authorization connection is not compatible');
    }
    if (!connection) {
      const method: AuthorizationConnection['method'] = input.credentialMode === 'oauth_cli'
        ? 'oauth_cli'
        : input.credentialMode === 'manual'
          ? 'manual'
          : 'detected_cli';
      connection = {
        id: `demo-connection-${Date.now()}`,
        provider: input.provider,
        method,
        credentialKind: input.credentialKind,
        label: method === 'oauth_cli'
          ? '演示 · OAuth through official CLI'
          : method === 'manual'
            ? '演示 · Secure credential'
            : '演示 · Detected CLI credential',
        providerIdentity: method === 'oauth_cli' ? 'demo-oauth-account' : method === 'manual' ? 'demo-manual-account' : 'demo-detected-account',
        status: 'active',
        linkedMonitorCount: 0,
        createdAt: now,
        updatedAt: now,
      };
      connections.push(connection);
      writeDemoConnections(connections);
    }
    const monitor: Monitor = {
      id: `${input.provider}-${Date.now()}`,
      provider: input.provider,
      product: input.product,
      accountName: input.accountName,
      providerIdentity: connection.providerIdentity,
      monitorType: input.monitorType,
      planTier: input.monitorType === 'coding' ? '已连接（演示）' : undefined,
      billingMode: input.monitorType === 'api' ? 'unknown' : undefined,
      usageWindows: input.monitorType === 'coding' ? [{ id: 'demo-window', label: '演示额度窗口', remainingPercent: 100, usedPercent: 0 }] : [],
      alertRule: { ...DEFAULT_ALERT_RULE },
      status: 'healthy',
      sourceKind: 'demo',
      sourceLabel: input.credentialMode === 'oauth_cli' ? '演示 · 官方 CLI OAuth（未发起真实登录）' : '演示 · 待桌面 Adapter 验证',
      lastSuccessAt: now,
      lastAttemptAt: now,
      consecutiveFailures: 0,
      autoRefresh: true,
      archived: false,
      connectionId: connection.id,
      credentialSource: connection.label,
    };
    const monitors = readDemoMonitors();
    monitors.push(monitor);
    writeDemoMonitors(monitors);
    readDemoConnections();
    appendHistory(monitor);
    return monitor;
  },

  async reauthorizeMonitor(input: ReauthorizeMonitorInput): Promise<Monitor> {
    if (isTauriRuntime()) return invoke<Monitor>('reauthorize_monitor', { input });
    await pause(650);
    const monitors = readDemoMonitors();
    const original = monitors.find((monitor) => monitor.id === input.id);
    if (!original) throw new Error('Monitor not found');
    const connections = readDemoConnections();
    const connection = connections.find((item) => item.id === original.connectionId);
    if (!connection) throw new Error('Authorization connection not found');
    const method: AuthorizationConnection['method'] = input.credentialMode === 'oauth_cli'
      ? 'oauth_cli'
      : input.credentialMode === 'manual'
        ? 'manual'
        : 'detected_cli';
    connection.method = method;
    connection.credentialKind = input.credentialKind;
    connection.label = method === 'oauth_cli'
      ? '演示 · OAuth through official CLI'
      : method === 'manual'
        ? '演示 · Secure credential'
        : '演示 · Detected CLI credential';
    connection.status = 'active';
    connection.updatedAt = new Date().toISOString();
    writeDemoConnections(connections);

    let result: Monitor | undefined;
    const updated = monitors.map((monitor) => {
      if (monitor.connectionId !== connection.id) return monitor;
      const base = {
        ...monitor,
        sourceKind: 'demo' as const,
        sourceLabel: method === 'oauth_cli' ? '演示 · 已通过官方 CLI 重新授权' : '演示 · 已重新授权共享连接',
        credentialSource: connection.label,
      };
      const next = monitor.archived ? base : simulatedRefresh(base);
      if (monitor.id === input.id) result = next;
      return next;
    });
    writeDemoMonitors(updated);
    if (!result) throw new Error('Monitor not found');
    if (!result.archived) appendHistory(result);
    return result;
  },

  async detectCredentials(provider: ProviderId): Promise<CredentialCandidate[]> {
    if (isTauriRuntime()) return invoke<CredentialCandidate[]>('detect_credentials', { provider });
    await pause(500);
    const labels: Partial<Record<ProviderId, [string, string]>> = {
      openai: ['Codex CLI', '~/.codex/auth.json'],
      anthropic: ['Claude Code', '~/.claude/.credentials.json'],
      google: ['Gemini CLI', '~/.gemini/oauth_creds.json'],
      alibaba: ['Qwen Code', '~/.qwen/oauth_creds.json'],
      moonshot: ['Kimi CLI', '~/.kimi/credentials/kimi-code.json'],
    };
    const candidate = labels[provider];
    return candidate ? [{ id: `${provider}-demo`, provider, label: candidate[0], path: candidate[1], kind: 'cli', oauthEligible: true }] : [];
  },

  async exportBackup(): Promise<BackupExportResult> {
    if (isTauriRuntime()) return invoke<BackupExportResult>('export_backup');
    const connections = readDemoConnections();
    const bundle: BrowserBackupBundle = {
      schemaVersion: 4,
      application: 'com.ai-usage-monitor.desktop',
      exportedAt: new Date().toISOString(),
      settings: await this.getSettings(),
      connections: connections.map((connection) => ({
        id: connection.id,
        provider: connection.provider,
        method: connection.method,
        credentialKind: connection.credentialKind,
        label: connection.method === 'oauth_cli'
          ? 'OAuth through official CLI'
          : connection.method === 'oauth_app'
            ? 'OAuth managed by AI Usage Monitor'
            : connection.method === 'detected_cli'
              ? 'Detected CLI credential'
              : connection.method === 'manual'
                ? 'Secure credential'
                : 'Reauthorization required',
      })),
      monitors: readDemoMonitors().map(toBackupMonitor),
      history: readDemoHistory(),
    };
    const day = new Date().toISOString().slice(0, 10);
    downloadJson(`ai-usage-monitor-demo-${day}.json`, JSON.stringify(bundle, null, 2));
    return { canceled: false, monitorCount: bundle.monitors.length, historyCount: bundle.history.length };
  },

  async exportDiagnostics(): Promise<DiagnosticExportResult> {
    if (isTauriRuntime()) return invoke<DiagnosticExportResult>('export_diagnostics');
    const monitors = readDemoMonitors();
    const history = readDemoHistory();
    const statusCounts = history.reduce<Record<string, number>>((counts, point) => {
      counts[point.status] = (counts[point.status] ?? 0) + 1;
      return counts;
    }, {});
    const settings = await this.getSettings();
    const bundle = {
      schemaVersion: 1,
      application: 'com.ai-usage-monitor.desktop',
      appVersion: '1.0.0-browser-demo',
      exportedAt: new Date().toISOString(),
      platform: { operatingSystem: navigator.platform || 'browser', architecture: 'browser-demo' },
      settings: {
        autoRefreshEnabled: settings.autoRefreshEnabled,
        refreshIntervalMinutes: settings.refreshIntervalMinutes,
        retentionDays: settings.retentionDays,
        notificationsEnabled: settings.notificationsEnabled,
        theme: settings.theme,
        language: settings.language,
        launchAtLogin: false,
      },
      monitors: monitors.map((monitor) => ({
        provider: monitor.provider,
        monitorType: monitor.monitorType,
        status: monitor.status,
        sourceKind: 'demo',
        credentialMode: 'demo',
        consecutiveFailures: monitor.consecutiveFailures,
        hasLastSuccess: Boolean(monitor.lastSuccessAt),
        autoRefresh: monitor.autoRefresh,
        notificationsEnabled: monitor.alertRule.enabled,
        archived: monitor.archived,
      })),
      snapshotCount: history.length,
      snapshotStatusCounts: statusCounts,
    };
    const day = new Date().toISOString().slice(0, 10);
    downloadJson(`ai-usage-monitor-demo-diagnostics-${day}.json`, JSON.stringify(bundle, null, 2));
    return { canceled: false, monitorCount: monitors.length, snapshotCount: history.length };
  },

  async importBackup(): Promise<BackupImportResult> {
    if (isTauriRuntime()) return invoke<BackupImportResult>('import_backup');
    const file = await pickJsonFile();
    if (!file) return { canceled: true, importedMonitorCount: 0, skippedMonitorCount: 0, importedHistoryCount: 0 };
    if (file.size > 64 * 1024 * 1024) throw new Error('Backup file exceeds 64 MiB');
    const parsed = JSON.parse(await file.text()) as Partial<BrowserBackupBundle>;
    if ((parsed.schemaVersion !== 1 && parsed.schemaVersion !== 2 && parsed.schemaVersion !== 3 && parsed.schemaVersion !== 4)
      || parsed.application !== 'com.ai-usage-monitor.desktop'
      || !Array.isArray(parsed.monitors)
      || !Array.isArray(parsed.history)
      || ((parsed.schemaVersion === 3 || parsed.schemaVersion === 4) && !Array.isArray(parsed.connections))) {
      throw new Error('Unsupported backup file');
    }
    const backupConnections = new Map<string, BackupConnection>();
    if (parsed.schemaVersion === 3 || parsed.schemaVersion === 4) {
      for (const connection of parsed.connections ?? []) {
        if (!connection || typeof connection.id !== 'string'
          || !BACKUP_PROVIDER_IDS.includes(connection.provider)
          || !['manual', 'detected_cli', 'oauth_app', 'oauth_cli', 'reauthorize'].includes(connection.method)
          || typeof connection.credentialKind !== 'string'
          || typeof connection.label !== 'string'
          || connection.label.includes('/')
          || connection.label.includes('\\')
          || backupConnections.has(connection.id)) {
          throw new Error('Unsupported backup file');
        }
        backupConnections.set(connection.id, connection);
      }
    }
    const current = readDemoMonitors();
    const currentConnections = readDemoConnections();
    const existingIds = new Set(current.map((monitor) => monitor.id));
    const importedIds = new Set<string>();
    const remappedConnections = new Map<string, string>();
    const connectionsToAdd = new Map<string, AuthorizationConnection>();
    let skippedMonitorCount = 0;
    for (const monitor of parsed.monitors) {
      if (!isBackupMonitor(monitor)) throw new Error('Unsupported backup file');
      const hasConnectionSchema = parsed.schemaVersion === 3 || parsed.schemaVersion === 4;
      const backupConnection = hasConnectionSchema && monitor.connectionId
        ? backupConnections.get(monitor.connectionId)
        : undefined;
      if (hasConnectionSchema
        && (!monitor.connectionId || !backupConnection || backupConnection.provider !== monitor.provider)) {
        throw new Error('Unsupported backup file');
      }
      if (existingIds.has(monitor.id)) {
        skippedMonitorCount += 1;
        continue;
      }
      const connectionMapKey = monitor.connectionId ?? `legacy-${monitor.id}`;
      let connectionId = remappedConnections.get(connectionMapKey);
      if (!connectionId) {
        connectionId = `demo-imported-connection-${crypto.randomUUID()}`;
        remappedConnections.set(connectionMapKey, connectionId);
        const method = backupConnection?.method ?? 'reauthorize';
        const now = new Date().toISOString();
        connectionsToAdd.set(connectionId, {
          id: connectionId,
          provider: monitor.provider,
          method,
          credentialKind: backupConnection?.credentialKind ?? '',
          label: `演示导入 · ${backupConnection?.label ?? 'Reauthorization required'}`,
          status: 'auth_required',
          linkedMonitorCount: 0,
          createdAt: now,
          updatedAt: now,
        });
      }
      importedIds.add(monitor.id);
      existingIds.add(monitor.id);
      current.push({
        ...monitor,
        connectionId,
        alertRule: normalizeAlertRule(monitor.alertRule, monitor.monitorType),
        status: 'auth_required',
        sourceKind: 'demo',
        sourceLabel: `演示导入 · ${monitor.sourceLabel} · 需要重新授权`,
        lastAttemptAt: undefined,
        nextRetryAt: undefined,
        errorMessage: 'Credential-free backup imported; reconnect in the desktop app',
        consecutiveFailures: 0,
        credentialSource: 'Reauthorization required',
      });
    }
    writeDemoMonitors(current);
    writeDemoConnections([...currentConnections, ...connectionsToAdd.values()]);
    const importedHistory = parsed.history.filter((point) => importedIds.has(point.monitorId));
    localStorage.setItem(HISTORY_KEY, JSON.stringify([...readDemoHistory(), ...importedHistory]));
    if (parsed.settings) {
      const currentSettings = await this.getSettings();
      const settings = {
        ...DEFAULT_SETTINGS,
        ...parsed.settings,
        launchAtLogin: currentSettings.launchAtLogin,
        diagnosticsEnabled: currentSettings.diagnosticsEnabled,
        appLockEnabled: currentSettings.appLockEnabled,
      };
      localStorage.setItem(SETTINGS_KEY, JSON.stringify(settings));
    }
    return {
      canceled: false,
      importedMonitorCount: importedIds.size,
      skippedMonitorCount,
      importedHistoryCount: importedHistory.length,
    };
  },

  async getSettings(): Promise<AppSettings> {
    if (isTauriRuntime()) return invoke<AppSettings>('get_settings');
    const raw = localStorage.getItem(SETTINGS_KEY);
    const settings = raw ? { ...DEFAULT_SETTINGS, ...(JSON.parse(raw) as Partial<AppSettings>) } : DEFAULT_SETTINGS;
    return { ...settings, diagnosticsEnabled: false, appLockEnabled: false };
  },

  async saveSettings(settings: AppSettings): Promise<AppSettings> {
    const normalized = { ...settings, diagnosticsEnabled: false, appLockEnabled: false };
    if (isTauriRuntime()) return invoke<AppSettings>('save_settings', { settings: normalized });
    localStorage.setItem(SETTINGS_KEY, JSON.stringify(normalized));
    return normalized;
  },
};
