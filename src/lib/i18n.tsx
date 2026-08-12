import { createContext, useContext, useEffect, useMemo, useState, type ReactNode } from 'react';

type Locale = 'zh-CN' | 'en';

const messages: Record<Locale, Record<string, string>> = {
  'zh-CN': {
    appName: 'AI 用量监控', coding: 'Coding Plan', api: 'API 余额', history: '历史趋势', accounts: '账号与凭证', accountsShort: '账号', settings: '设置',
    overview: '用量概览', codingSubtitle: '集中查看编码订阅的额度窗口与重置时间', apiSubtitle: '监控 API 余额、消费与免费配额',
    refreshAll: '刷新全部', refreshing: '刷新中', addAccount: '添加账号', searchPlaceholder: '搜索账号、产品或 Provider',
    allProviders: '全部 Provider', allStatuses: '全部状态', healthy: '正常', stale: '数据过期', error: '异常', auth_required: '需要授权', rate_limited: '限流等待',
    autoRefresh: '定时刷新', on: '开启', off: '关闭', nextRun: '下次约', lastUpdated: '最后成功', source: '数据源',
    remaining: '剩余', used: '已使用', reset: '重置', estimated: '预计', providerNotSupplied: 'Provider 未提供',
    estimatedPace: '估算节奏', paceOver: '高于可持续节奏', paceUnder: '低于可持续节奏', paceOnTrack: '接近可持续节奏', paceMayExhaust: '按当前节奏可能在', paceExhaustSuffix: '用尽', paceLastsToReset: '按当前节奏可持续至重置', sourceAttempts: '来源尝试',
    manualRefresh: '单独刷新', participate: '参与定时刷新', details: '详情', archive: '归档', retryAt: '可重试', failures: '连续失败',
    prepaid: '预付费', postpaid: '后付费', free_tier: '免费层', unknown: '未知模式', balance: '账户余额', paidBalance: '付费余额', grantedBalance: '赠送余额', cycleSpend: '本期消费', budget: '预算', overBudget: '已超支',
    demoBanner: '当前是浏览器演示模式。数据均标记为演示；Tauri 桌面版会调用本机 Provider Adapter。',
    empty: '没有符合条件的监控项', emptyHint: '调整筛选条件，或添加一个新账号。',
    globalAuto: '全局定时刷新', interval: '刷新周期', minutes: '分钟', theme: '主题', language: '语言', retention: '历史保留',
    system: '跟随系统', light: '浅色', dark: '深色', chinese: '简体中文', english: 'English', year: '1 年', forever: '永久', days: '天',
    launchAtLogin: '登录时启动', diagnostics: '匿名诊断', appLock: '应用隐私锁', privacyNote: '凭证保存在系统安全存储中，前端不会读取明文。',
    historyTitle: '历史与趋势', historySubtitle: '查看余额、剩余额度及获取状态的本地快照', exportCsv: '导出 CSV', selectMonitor: '选择监控项', usageWindow: '额度窗口', metric: '指标',
    noHistory: '该监控项还没有历史数据', noHistoryForMetric: '该指标在此监控项上没有历史数据', accountManagement: '账号管理', accountSubtitle: '管理逻辑账号、凭证来源与归档状态', active: '活跃', archived: '已归档',
    credential: '凭证来源', monitorType: '监控类型', restore: '恢复', permanentDelete: '永久删除',
    addTitle: '添加监控账号', stepProvider: '选择 Provider', stepType: '选择监控类型', stepCredential: '连接凭证', stepDetails: '账号信息',
    detectLocal: '自动检测本地凭证', manualInput: '手动输入凭证', detectHint: '扫描已知 CLI 的标准凭证位置，不会读取厂商密码。',
    manualHint: '手动输入的密钥将交给系统钥匙串保存。', credentialValue: 'API Key / Access Token', displayName: '账号名称', product: '产品',
    back: '上一步', continue: '继续', create: '创建并验证', cancel: '取消', detectedCredentials: '检测到的凭证', noCredentials: '未检测到可用凭证',
    webDemoCredential: '浏览器演示凭证', liveSource: '实时', nonPublic: '非公开', official: '官方', local: '本地会话', demo: '演示',
    dataStale: '正在显示最后一次成功数据', settingsSaved: '设置已保存', compactCards: '紧凑卡片',
    resetCreditsAvailable: '主动重置次数', resetCreditNth: '第 {n} 次', resetCreditExpiringSoon: '将在 1 小时内过期',
  },
  en: {
    appName: 'AI Usage Monitor', coding: 'Coding Plans', api: 'API Balance', history: 'History', accounts: 'Accounts & Credentials', accountsShort: 'Accounts', settings: 'Settings',
    overview: 'Usage overview', codingSubtitle: 'Track coding subscription windows and reset times', apiSubtitle: 'Monitor API balance, spend, and free-tier quotas',
    refreshAll: 'Refresh all', refreshing: 'Refreshing', addAccount: 'Add account', searchPlaceholder: 'Search account, product, or provider',
    allProviders: 'All providers', allStatuses: 'All statuses', healthy: 'Healthy', stale: 'Stale', error: 'Error', auth_required: 'Authorization needed', rate_limited: 'Rate limited',
    autoRefresh: 'Scheduled refresh', on: 'On', off: 'Off', nextRun: 'Next around', lastUpdated: 'Last success', source: 'Source',
    remaining: 'Remaining', used: 'Used', reset: 'Resets', estimated: 'Estimated', providerNotSupplied: 'Not provided by provider',
    estimatedPace: 'Estimated pace', paceOver: 'over sustainable pace', paceUnder: 'under sustainable pace', paceOnTrack: 'near sustainable pace', paceMayExhaust: 'May run out', paceExhaustSuffix: '', paceLastsToReset: 'Likely lasts until reset', sourceAttempts: 'Source attempts',
    manualRefresh: 'Refresh', participate: 'Include in scheduled refresh', details: 'Details', archive: 'Archive', retryAt: 'Retry at', failures: 'Consecutive failures',
    prepaid: 'Prepaid', postpaid: 'Postpaid', free_tier: 'Free tier', unknown: 'Unknown', balance: 'Balance', paidBalance: 'Paid balance', grantedBalance: 'Granted balance', cycleSpend: 'Cycle spend', budget: 'Budget', overBudget: 'Over budget',
    demoBanner: 'Browser demo mode. All values are marked as demo; the Tauri desktop build uses local provider adapters.',
    empty: 'No matching monitors', emptyHint: 'Adjust filters or add a new account.',
    globalAuto: 'Global scheduled refresh', interval: 'Refresh interval', minutes: 'min', theme: 'Theme', language: 'Language', retention: 'History retention',
    system: 'System', light: 'Light', dark: 'Dark', chinese: '简体中文', english: 'English', year: '1 year', forever: 'Forever', days: 'days',
    launchAtLogin: 'Launch at login', diagnostics: 'Anonymous diagnostics', appLock: 'Privacy lock', privacyNote: 'Credentials stay in the OS secure store and plaintext is never exposed to the UI.',
    historyTitle: 'History & trends', historySubtitle: 'Inspect local snapshots of balances, remaining quota, and retrieval health', exportCsv: 'Export CSV', selectMonitor: 'Select monitor', usageWindow: 'Usage window', metric: 'Metric',
    noHistory: 'No history is available for this monitor', noHistoryForMetric: 'No history for this metric on this monitor', accountManagement: 'Account management', accountSubtitle: 'Manage logical accounts, credential sources, and archived monitors', active: 'Active', archived: 'Archived',
    credential: 'Credential source', monitorType: 'Monitor type', restore: 'Restore', permanentDelete: 'Delete permanently',
    addTitle: 'Add monitor account', stepProvider: 'Choose provider', stepType: 'Choose monitor type', stepCredential: 'Connect credential', stepDetails: 'Account details',
    detectLocal: 'Detect local credentials', manualInput: 'Enter credential manually', detectHint: 'Scans standard CLI locations and never asks for your provider password.',
    manualHint: 'Manually entered secrets are stored by the operating-system credential vault.', credentialValue: 'API key / access token', displayName: 'Account name', product: 'Product',
    back: 'Back', continue: 'Continue', create: 'Create & validate', cancel: 'Cancel', detectedCredentials: 'Detected credentials', noCredentials: 'No credentials detected',
    webDemoCredential: 'Browser demo credential', liveSource: 'Live', nonPublic: 'Non-public', official: 'Official', local: 'Local session', demo: 'Demo',
    dataStale: 'Showing the last successful snapshot', settingsSaved: 'Settings saved', compactCards: 'Compact cards',
    resetCreditsAvailable: 'Active resets', resetCreditNth: 'Reset #{n}', resetCreditExpiringSoon: 'Expires within 1 hour',
  },
};

interface I18nContextValue {
  locale: Locale;
  setLocale: (locale: Locale) => void;
  t: (key: string) => string;
}

const I18nContext = createContext<I18nContextValue | null>(null);

function systemLocale(): Locale {
  return navigator.language.toLowerCase().startsWith('zh') ? 'zh-CN' : 'en';
}

export function I18nProvider({ children }: { children: ReactNode }) {
  const stored = localStorage.getItem('usage-monitor-locale') as Locale | null;
  const [locale, setLocaleState] = useState<Locale>(stored ?? systemLocale());

  useEffect(() => {
    document.documentElement.lang = locale;
  }, [locale]);

  const value = useMemo<I18nContextValue>(() => ({
    locale,
    setLocale(next) {
      localStorage.setItem('usage-monitor-locale', next);
      setLocaleState(next);
    },
    t: (key) => messages[locale][key] ?? key,
  }), [locale]);
  return <I18nContext.Provider value={value}>{children}</I18nContext.Provider>;
}

export function useI18n() {
  const value = useContext(I18nContext);
  if (!value) throw new Error('useI18n must be used within I18nProvider');
  return value;
}
