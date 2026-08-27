import type { AlertRule, AppSettings, HistoryPoint, Monitor } from '../types';

const isoAgo = (minutes: number) => new Date(Date.now() - minutes * 60_000).toISOString();
const isoAhead = (minutes: number) => new Date(Date.now() + minutes * 60_000).toISOString();

export const DEFAULT_ALERT_RULE: AlertRule = {
  enabled: true,
  quotaWarningPercent: 20,
  quotaCriticalPercent: 10,
  consecutiveFailureThreshold: 3,
  notifyAuthFailure: true,
};

export const DEFAULT_SETTINGS: AppSettings = {
  autoRefreshEnabled: true,
  refreshIntervalMinutes: 30,
  retentionDays: 365,
  theme: 'system',
  language: 'system',
  launchAtLogin: false,
  notificationsEnabled: true,
  updateChecksEnabled: true,
  diagnosticsEnabled: false,
  showUsagePace: true,
  appLockEnabled: false,
};

export const DEMO_MONITORS: Monitor[] = [
  {
    id: 'codex-work', provider: 'openai', product: 'Codex', accountName: '工作账号',
    providerIdentity: 'work@example.com', monitorType: 'coding', planTier: 'Plus',
    usageWindows: [
      { id: 'five-hour', label: '5 小时额度', remainingPercent: 74, usedPercent: 26, resetAt: isoAhead(188), windowDurationSeconds: 5 * 60 * 60 },
      { id: 'weekly', label: '周额度', remainingPercent: 41, usedPercent: 59, resetAt: isoAhead(5480), windowDurationSeconds: 7 * 24 * 60 * 60 },
    ],
    alertRule: { ...DEFAULT_ALERT_RULE },
    resetCreditCount: 2,
    resetCreditExpiries: [isoAhead(41), isoAhead(21 * 60)],
    status: 'healthy', sourceKind: 'internal', sourceLabel: '本地 Codex 会话 · 非公开只读接口',
    sourceAttempts: [{ strategyId: 'openai.codex.oauth_usage', kind: 'oauth_api', status: 'succeeded' }],
    lastSuccessAt: isoAgo(7), lastAttemptAt: isoAgo(7), consecutiveFailures: 0,
    autoRefresh: true, archived: false, credentialSource: '~/.codex/auth.json',
  },
  {
    id: 'claude-personal', provider: 'anthropic', product: 'Claude Code', accountName: '个人账号',
    providerIdentity: 'personal@example.com', monitorType: 'coding', planTier: 'Max',
    usageWindows: [
      { id: 'session', label: '会话额度', remainingPercent: 88, usedPercent: 12, resetAt: isoAhead(235) },
      { id: 'weekly', label: '周额度', remainingPercent: 63, usedPercent: 37, resetAt: isoAhead(7140) },
    ],
    alertRule: { ...DEFAULT_ALERT_RULE },
    status: 'healthy', sourceKind: 'local', sourceLabel: 'Claude Code OAuth',
    lastSuccessAt: isoAgo(12), lastAttemptAt: isoAgo(12), consecutiveFailures: 0,
    autoRefresh: true, archived: false, credentialSource: 'Claude Code credentials',
  },
  {
    id: 'glm-team', provider: 'zhipu', product: 'GLM Coding Plan', accountName: '团队订阅',
    providerIdentity: 'team@example.cn', monitorType: 'coding', planTier: 'Pro',
    usageWindows: [
      { id: 'monthly', label: '月度 Token', remainingPercent: 19, usedPercent: 81, remaining: 1_900_000, total: 10_000_000, unit: 'tokens', resetAt: isoAhead(9810) },
    ],
    alertRule: { ...DEFAULT_ALERT_RULE },
    status: 'stale', sourceKind: 'internal', sourceLabel: '授权会话 · 非公开只读接口',
    lastSuccessAt: isoAgo(94), lastAttemptAt: isoAgo(31), errorMessage: '厂商接口暂时返回 503，正在等待下一次重试。',
    nextRetryAt: isoAhead(14), consecutiveFailures: 2, autoRefresh: true, archived: false,
  },
  {
    id: 'deepseek-main', provider: 'deepseek', product: 'DeepSeek API', accountName: '主 API 账户',
    providerIdentity: 'acct_•••7291', monitorType: 'api', billingMode: 'prepaid', currency: 'CNY', balance: 286.42,
    balanceBreakdown: { paid: 250, granted: 36.42 },
    cycleSpend: 37.18, usageWindows: [], alertRule: { ...DEFAULT_ALERT_RULE },
    status: 'healthy', sourceKind: 'official', sourceLabel: '官方余额 API',
    lastSuccessAt: isoAgo(4), lastAttemptAt: isoAgo(4), consecutiveFailures: 0, autoRefresh: true, archived: false,
  },
  {
    id: 'openai-api', provider: 'openai', product: 'OpenAI API', accountName: '开发组织',
    providerIdentity: 'org_•••3fd2', monitorType: 'api', billingMode: 'postpaid', currency: 'USD', cycleSpend: 18.73, budget: 100,
    usageWindows: [], alertRule: { ...DEFAULT_ALERT_RULE },
    status: 'healthy', sourceKind: 'official', sourceLabel: '官方组织成本 API',
    lastSuccessAt: isoAgo(9), lastAttemptAt: isoAgo(9), consecutiveFailures: 0, autoRefresh: true, archived: false,
  },
  {
    id: 'moonshot-api', provider: 'moonshot', product: 'Moonshot API', accountName: '测试账户',
    providerIdentity: 'user_•••8810', monitorType: 'api', billingMode: 'prepaid', currency: 'CNY', balance: 42.08,
    usageWindows: [], alertRule: { ...DEFAULT_ALERT_RULE },
    status: 'auth_required', sourceKind: 'official', sourceLabel: '官方余额 API',
    lastSuccessAt: isoAgo(1440), lastAttemptAt: isoAgo(28), errorMessage: '访问令牌已失效，请重新授权。',
    consecutiveFailures: 3, autoRefresh: false, archived: false,
  },
  {
    id: 'gemini-free', provider: 'google', product: 'Gemini API', accountName: '原型项目',
    providerIdentity: 'project-ai-lab', monitorType: 'api', billingMode: 'free_tier',
    usageWindows: [
      { id: 'daily-requests', label: '每日请求', remainingPercent: 68, usedPercent: 32, remaining: 1020, total: 1500, unit: 'requests', resetAt: isoAhead(440) },
    ],
    alertRule: { ...DEFAULT_ALERT_RULE },
    status: 'healthy', sourceKind: 'official', sourceLabel: '官方配额 API',
    lastSuccessAt: isoAgo(18), lastAttemptAt: isoAgo(18), consecutiveFailures: 0, autoRefresh: true, archived: false,
  },
];

export const DEMO_HISTORY: HistoryPoint[] = DEMO_MONITORS.flatMap((monitor, monitorIndex) =>
  Array.from({ length: 14 }, (_, index) => {
    const daysAgo = 13 - index;
    const drift = monitor.monitorType === 'api' ? index * (monitorIndex % 2 ? 1.4 : -2.1) : index * -1.7;
    const baseBalance = monitor.balance ?? monitor.budget ?? 100;
    const baseRemaining = monitor.usageWindows[0]?.remainingPercent ?? 75;
    const usageWindows = monitor.usageWindows.map((window, windowIndex) => {
      const sourceRemaining = window.remainingPercent
        ?? (window.usedPercent === undefined ? undefined : 100 - window.usedPercent);
      if (sourceRemaining === undefined) return { ...window };
      const remainingPercent = Math.max(
        0,
        Math.min(100, sourceRemaining - drift + windowIndex * 0.8),
      );
      return {
        ...window,
        remainingPercent,
        usedPercent: 100 - remainingPercent,
      };
    });
    return {
      id: `${monitor.id}-${index}`,
      monitorId: monitor.id,
      capturedAt: new Date(Date.now() - daysAgo * 86_400_000).toISOString(),
      balance: monitor.monitorType === 'api' ? Math.max(0, Number((baseBalance + drift).toFixed(2))) : undefined,
      remainingPercent: monitor.monitorType === 'coding' ? Math.max(4, Math.min(100, baseRemaining - drift)) : undefined,
      usageWindows,
      status: index === 11 && monitor.id === 'glm-team' ? 'error' : 'healthy',
    };
  }),
);
