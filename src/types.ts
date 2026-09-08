export type ProviderId =
  | 'openai'
  | 'alibaba'
  | 'zhipu'
  | 'moonshot'
  | 'deepseek'
  | 'google'
  | 'anthropic';

export type MonitorType = 'coding' | 'api';
export type MonitorStatus = 'healthy' | 'stale' | 'error' | 'auth_required' | 'rate_limited' | 'refreshing';
export type SourceKind = 'official' | 'local' | 'internal' | 'demo';
export type BillingMode = 'prepaid' | 'postpaid' | 'free_tier' | 'unknown';
export type ConnectionMethod = 'manual' | 'detected_cli' | 'oauth_app' | 'oauth_cli' | 'reauthorize';
export type ConnectionStatus = 'active' | 'auth_required';

export interface AuthorizationConnection {
  id: string;
  provider: ProviderId;
  method: ConnectionMethod;
  credentialKind: string;
  label: string;
  providerIdentity?: string;
  status: ConnectionStatus;
  /** Fine-grained authorization scope (e.g. `openai.codex.oauth`). */
  scopeId?: string;
  linkedMonitorCount: number;
  createdAt: string;
  updatedAt: string;
}

export type CapabilityStatus = 'verified' | 'experimental' | 'disabled';

/** One monitorable capability as reported by the native manifest. */
export interface Capability {
  id: string;
  provider: ProviderId;
  monitorType: MonitorType;
  products: string[];
  status: CapabilityStatus;
  acceptedScopes: string[];
  sourceLabel: string;
}

export interface OAuthCapability {
  provider: ProviderId;
  monitorType: MonitorType;
  method: ConnectionMethod;
  label: string;
  description: string;
  cliName?: string;
  cliInstalled?: boolean;
  launchSupported?: boolean;
  delegatedFlow?: 'browser' | 'device' | 'interactive';
}

export type DelegatedCliOAuthPhase =
  | 'starting'
  | 'awaiting_authorization'
  | 'completed'
  | 'cancelled'
  | 'expired'
  | 'failed';
export type DelegatedCliOAuthErrorCategory =
  | 'launch_failed'
  | 'runtime_unavailable'
  | 'already_authenticated'
  | 'interactive_terminal_required'
  | 'device_auth_unavailable'
  | 'network_unavailable'
  | 'browser_launch_failed'
  | 'security_rejected'
  | 'authorization_failed'
  | 'timed_out';

export interface DelegatedCliOAuthSessionView {
  sessionId: string;
  provider: ProviderId;
  monitorType: MonitorType;
  cliName: string;
  flow: 'browser' | 'device' | 'interactive';
  phase: DelegatedCliOAuthPhase;
  expiresAt: string;
  browserOpened: boolean;
  userCode?: string;
  candidateCount?: number;
  errorCategory?: DelegatedCliOAuthErrorCategory;
}

export type OAuthFlowKind = 'authorization_code_pkce' | 'device_code';
export type OAuthSessionPhase =
  | 'awaiting_browser'
  | 'awaiting_device_authorization'
  | 'exchanging'
  | 'ready'
  | 'completed'
  | 'cancelled'
  | 'denied'
  | 'expired'
  | 'failed';
export type OAuthErrorCategory =
  | 'access_denied'
  | 'expired'
  | 'network'
  | 'provider'
  | 'invalid_callback'
  | 'storage';

export interface OAuthSessionView {
  sessionId: string;
  provider: ProviderId;
  monitorType: MonitorType;
  flow: OAuthFlowKind;
  phase: OAuthSessionPhase;
  expiresAt: string;
  verificationUri?: string;
  verificationUriComplete?: string;
  userCode?: string;
  pollIntervalSeconds?: number;
  providerIdentity?: string;
  errorCategory?: OAuthErrorCategory;
}

export interface UsageWindow {
  id: string;
  label: string;
  remainingPercent?: number;
  usedPercent?: number;
  remaining?: number;
  used?: number;
  total?: number;
  unit?: string;
  resetAt?: string;
  estimatedReset?: boolean;
  /** Provider-reported or contract-defined duration; absent means pace is hidden. */
  windowDurationSeconds?: number;
}

export type SourceAttemptStatus = 'unavailable' | 'succeeded' | 'failed';

export interface SourceAttempt {
  strategyId: string;
  kind: string;
  status: SourceAttemptStatus;
  /** Redacted machine-readable category only; no raw Provider error. */
  failureCategory?: string;
}

export interface AlertRule {
  enabled: boolean;
  quotaWarningPercent: number;
  quotaCriticalPercent: number;
  apiBalanceThreshold?: number;
  consecutiveFailureThreshold: number;
  notifyAuthFailure: boolean;
}

export interface BalanceBreakdown {
  /** Credit purchased or topped up by the account owner. */
  paid?: number;
  /** Promotional or Provider-granted credit. */
  granted?: number;
}

export interface Monitor {
  id: string;
  provider: ProviderId;
  product: string;
  accountName: string;
  providerIdentity?: string;
  monitorType: MonitorType;
  capabilityId?: string;
  planTier?: string;
  billingMode?: BillingMode;
  currency?: string;
  balance?: number;
  balanceBreakdown?: BalanceBreakdown;
  cycleSpend?: number;
  budget?: number;
  usageWindows: UsageWindow[];
  alertRule: AlertRule;
  status: MonitorStatus;
  sourceKind: SourceKind;
  sourceLabel: string;
  sourceAttempts?: SourceAttempt[];
  lastSuccessAt?: string;
  lastAttemptAt?: string;
  nextRetryAt?: string;
  errorMessage?: string;
  consecutiveFailures: number;
  autoRefresh: boolean;
  archived: boolean;
  connectionId?: string;
  credentialSource?: string;
  resetCreditCount?: number;
  resetCreditExpiries?: string[];
  /** Machine-readable category of the most recent failure, if any. */
  failureCategory?: string;
}

/** One skipped/failed entry in a batch refresh. */
export interface RefreshSkip {
  monitorId: string;
  /** `cooldown` | `in_flight` | `archived` | `auth_required` | `error` */
  reason: string;
  message?: string;
}

/** Structured outcome of a whole-page refresh. */
export interface RefreshBatchResult {
  updated: Monitor[];
  skipped: RefreshSkip[];
  failed: RefreshSkip[];
}

export interface HistoryPoint {
  id: string;
  monitorId: string;
  capturedAt: string;
  balance?: number;
  balanceBreakdown?: BalanceBreakdown;
  remainingPercent?: number;
  status: MonitorStatus;
  cycleSpend?: number;
  budget?: number;
  currency?: string;
  failureCategory?: string;
  /** Full usage-window set captured at this point; empty for legacy rows. */
  usageWindows?: UsageWindow[];
}

export interface HistoryCursor { capturedAt: string; id: string }
export interface HistoryBatch { points: HistoryPoint[]; nextCursor: HistoryCursor | null }

export interface AppSettings {
  autoRefreshEnabled: boolean;
  refreshIntervalMinutes: number;
  retentionDays: number;
  theme: 'system' | 'light' | 'dark';
  language: 'system' | 'zh-CN' | 'en';
  launchAtLogin: boolean;
  notificationsEnabled: boolean;
  updateChecksEnabled: boolean;
  diagnosticsEnabled: boolean;
  showUsagePace: boolean;
  appLockEnabled: boolean;
}

export interface CredentialCandidate {
  id: string;
  label: string;
  path: string;
  kind: string;
  provider: ProviderId;
  oauthEligible: boolean;
}

export interface CreateMonitorInput {
  provider: ProviderId;
  monitorType: MonitorType;
  product: string;
  accountName: string;
  connectionId?: string;
  credentialMode: 'detected' | 'detected_cli' | 'manual' | 'oauth_cli';
  credentialKind: string;
  credentialValue?: string;
  credentialPath?: string;
}

export interface ReauthorizeMonitorInput {
  id: string;
  credentialMode: 'detected' | 'detected_cli' | 'manual' | 'oauth_cli';
  credentialKind: string;
  credentialValue?: string;
  credentialPath?: string;
}

export interface SwitchMonitorConnectionInput {
  monitorId: string;
  connectionId: string;
}

export interface SetAlertRuleInput {
  id: string;
  rule: AlertRule;
}

export interface BackupExportResult {
  canceled: boolean;
  monitorCount: number;
  historyCount: number;
}

export interface DiagnosticExportResult {
  canceled: boolean;
  monitorCount: number;
  snapshotCount: number;
}

export interface BackupImportResult {
  canceled: boolean;
  importedMonitorCount: number;
  skippedMonitorCount: number;
  importedHistoryCount: number;
}

export interface ProviderDefinition {
  id: ProviderId;
  name: string;
  nameZh: string;
  short: string;
  accent: string;
  tint: string;
  codingProducts: string[];
  apiProducts: string[];
}

export type PageId = 'coding' | 'api' | 'history' | 'accounts' | 'settings';
