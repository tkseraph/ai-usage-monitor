import { useEffect, useMemo, useState } from 'react';
import clsx from 'clsx';
import { Archive, CalendarClock, Gauge, RefreshCw, RotateCcw, TriangleAlert } from 'lucide-react';
import { PROVIDER_MAP } from '../data/providers';
import { compactNumber, formatDateTime, formatDateTimeWithZone, formatMoney, formatNumber, formatRelative, isoTitle } from '../lib/format';
import { useI18n } from '../lib/i18n';
import { computeUsagePace } from '../lib/pace';
import type { Monitor, UsageWindow } from '../types';
import { ProgressBar, ProviderMark, SourceBadge, StatusBadge, Switch } from './Primitives';

const RESET_CREDIT_URGENT_WINDOW_MS = 60 * 60 * 1_000;

/**
 * Match CLIProxyAPI Management's expiry emphasis rule: among valid future
 * reset credits, highlight only the soonest one and only during its final hour.
 * Exactly one hour remaining is informational, not urgent.
 */
export function urgentResetCreditIndex(
  expiries: string[] | undefined,
  nowMs: number,
): number | undefined {
  let urgent: { index: number; expiresAtMs: number } | undefined;
  for (const [index, expiresAt] of (expiries ?? []).entries()) {
    const expiresAtMs = Date.parse(expiresAt);
    if (!Number.isFinite(expiresAtMs)) continue;
    const remainingMs = expiresAtMs - nowMs;
    if (remainingMs <= 0 || remainingMs >= RESET_CREDIT_URGENT_WINDOW_MS) continue;
    if (!urgent || expiresAtMs < urgent.expiresAtMs) urgent = { index, expiresAtMs };
  }
  return urgent?.index;
}

function attemptKindLabel(kind: string, zh: boolean): string {
  const labels: Record<string, [string, string]> = {
    oauth_api: ['OAuth 接口', 'OAuth API'],
    official_api: ['官方接口', 'Official API'],
    console_session: ['控制台会话', 'Console session'],
    api_token: ['API Token', 'API token'],
    access_token_api: ['Access Token 接口', 'Access-token API'],
    local_probe: ['本地探测', 'Local probe'],
  };
  return labels[kind]?.[zh ? 0 : 1] ?? kind;
}

function ResetCredits({ count, expiries }: { count: number; expiries: string[] | undefined }) {
  const { t, locale } = useI18n();
  const [nowMs, setNowMs] = useState(() => Date.now());

  // Refresh the urgency state without waiting for a Provider refresh. This lets
  // a credit enter its final-hour warning state while the app sits open.
  useEffect(() => {
    if (!expiries?.length) return undefined;
    const timer = window.setInterval(() => setNowMs(Date.now()), 30_000);
    return () => window.clearInterval(timer);
  }, [expiries]);

  const urgentIndex = useMemo(
    () => urgentResetCreditIndex(expiries, nowMs),
    [expiries, nowMs],
  );

  return (
    <div className="reset-credits">
      <div className="reset-credits__summary">
        <RotateCcw size={14} />
        <span className="reset-credits__title">{t('resetCreditsAvailable')}</span>
        <strong className="reset-credits__count">{count}</strong>
      </div>
      {expiries && expiries.length > 0 && (
        <div className="reset-credits__list">
          {expiries.map((expiresAt, index) => {
            const urgent = index === urgentIndex;
            const iso = isoTitle(expiresAt);
            return (
              <div
                className={clsx('reset-credits__row', urgent && 'reset-credits__row--urgent')}
                key={`${expiresAt}-${index}`}
                title={urgent ? `${iso ?? expiresAt} · ${t('resetCreditExpiringSoon')}` : iso}
              >
                <span className="reset-credits__nth">{t('resetCreditNth').replace('{n}', String(index + 1))}</span>
                <strong className="reset-credits__date">{formatDateTimeWithZone(expiresAt, locale)}</strong>
                <span className="reset-credits__relative">{formatRelative(expiresAt, locale)}</span>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}

function UsageWindowRow({ window, showPace = true }: { window: UsageWindow; showPace?: boolean }) {
  const { t, locale } = useI18n();
  const [nowMs, setNowMs] = useState(() => Date.now());
  const calculated = window.total && window.remaining !== undefined ? (window.remaining / window.total) * 100 : undefined;
  const remainingPercent = window.remainingPercent ?? calculated;
  const usedPercent = window.usedPercent ?? (remainingPercent !== undefined ? 100 - remainingPercent : undefined);
  const amount = window.remaining !== undefined
    ? `${compactNumber(window.remaining, locale)}${window.unit ? ` ${window.unit}` : ''}`
    : null;
  const pace = showPace ? computeUsagePace({ ...window, usedPercent }, nowMs) : undefined;

  useEffect(() => {
    if (!showPace || !window.windowDurationSeconds || !window.resetAt) return undefined;
    const timer = globalThis.window.setInterval(() => setNowMs(Date.now()), 60_000);
    return () => globalThis.window.clearInterval(timer);
  }, [showPace, window.resetAt, window.windowDurationSeconds]);

  const paceDetail = pace?.exhaustsAtMs !== undefined
    ? `${t('paceMayExhaust')} ${formatRelative(new Date(pace.exhaustsAtMs).toISOString(), locale)}${locale === 'zh-CN' ? ` ${t('paceExhaustSuffix')}` : ''}`
    : pace?.willLastToReset
      ? t('paceLastsToReset')
      : undefined;

  return (
    <div className="usage-window">
      <div className="usage-window__topline">
        <div>
          <span className="usage-window__label">{window.label}</span>
          {amount && <span className="usage-window__amount">{amount}</span>}
        </div>
        <div className="usage-window__value">
          {usedPercent !== undefined ? <>{t('used')} <strong>{Math.round(usedPercent)}%</strong></> : t('providerNotSupplied')}
        </div>
      </div>
      {remainingPercent !== undefined && <ProgressBar value={remainingPercent} />}
      <div className="usage-window__meta">
        <span className="usage-window__remaining">
          {remainingPercent !== undefined ? <><strong>{Math.round(remainingPercent)}%</strong> {t('remaining')}</> : '—'}
        </span>
        {window.resetAt && (
          <span title={isoTitle(window.resetAt)}>
            <CalendarClock size={12} /> {window.estimatedReset ? `${t('estimated')} ` : ''}{formatDateTime(window.resetAt, locale)} · {formatRelative(window.resetAt, locale)}
          </span>
        )}
      </div>
      {pace && (
        <div className={clsx('usage-pace', `usage-pace--${pace.state}`)}>
          <Gauge size={13} />
          <span>{t('estimatedPace')}</span>
          <strong>{pace.state === 'over'
            ? `${Math.round(Math.abs(pace.deltaPercent))}pp ${t('paceOver')}`
            : pace.state === 'under'
              ? `${Math.round(Math.abs(pace.deltaPercent))}pp ${t('paceUnder')}`
              : t('paceOnTrack')}</strong>
          {paceDetail && <small>{paceDetail}</small>}
        </div>
      )}
    </div>
  );
}

function ApiSummary({ monitor, showUsagePace }: { monitor: Monitor; showUsagePace: boolean }) {
  const { t, locale } = useI18n();
  const mode = monitor.billingMode ?? 'unknown';
  // Keep the raw signed difference so we can show real over-budget amounts
  // instead of clamping them to zero.
  const budgetDelta = monitor.budget !== undefined && monitor.cycleSpend !== undefined
    ? monitor.budget - monitor.cycleSpend
    : undefined;
  const overBudget = budgetDelta !== undefined && budgetDelta < 0;
  const budgetUsedPercent = monitor.budget && monitor.cycleSpend !== undefined
    ? Math.min(100, Math.max(0, (monitor.cycleSpend / monitor.budget) * 100))
    : undefined;

  if (mode === 'prepaid') {
    return (
      <div className="api-summary">
        <span className="metric-label">{t('balance')}</span>
        <strong className="metric-value">{formatMoney(monitor.balance, monitor.currency, locale)}</strong>
        {(monitor.balanceBreakdown?.paid !== undefined || monitor.balanceBreakdown?.granted !== undefined) && (
          <div className="balance-breakdown" aria-label={locale === 'zh-CN' ? '余额构成' : 'Balance breakdown'}>
            {monitor.balanceBreakdown?.paid !== undefined && (
              <span><small>{t('paidBalance')}</small><strong>{formatMoney(monitor.balanceBreakdown.paid, monitor.currency, locale)}</strong></span>
            )}
            {monitor.balanceBreakdown?.granted !== undefined && (
              <span><small>{t('grantedBalance')}</small><strong>{formatMoney(monitor.balanceBreakdown.granted, monitor.currency, locale)}</strong></span>
            )}
          </div>
        )}
        {monitor.cycleSpend !== undefined && <span className="metric-subtle">{t('cycleSpend')} {formatMoney(monitor.cycleSpend, monitor.currency, locale)}</span>}
      </div>
    );
  }

  if (mode === 'postpaid') {
    const headlineValue = budgetDelta !== undefined ? Math.abs(budgetDelta) : monitor.cycleSpend;
    const headlineLabel = overBudget
      ? `${t('budget')} · ${t('overBudget')}`
      : budgetDelta !== undefined
        ? `${t('budget')} · ${t('remaining')}`
        : t('cycleSpend');
    return (
      <div className="api-summary">
        <span className="metric-label">{headlineLabel}</span>
        <strong className="metric-value">{formatMoney(headlineValue, monitor.currency, locale)}</strong>
        {budgetUsedPercent !== undefined && <ProgressBar value={budgetUsedPercent} />}
        <span className="metric-subtle">
          {t('cycleSpend')} {formatMoney(monitor.cycleSpend, monitor.currency, locale)}
          {monitor.budget !== undefined ? ` / ${formatMoney(monitor.budget, monitor.currency, locale)}` : ''}
        </span>
      </div>
    );
  }

  if (mode === 'free_tier' && monitor.usageWindows.length) {
    return <div className="usage-stack">{monitor.usageWindows.map((window) => <UsageWindowRow key={window.id} window={window} showPace={showUsagePace && monitor.status === 'healthy'} />)}</div>;
  }

  return (
    <div className="api-summary api-summary--unknown">
      <span className="metric-label">{t('unknown')}</span>
      <strong className="metric-value metric-value--small">{t('providerNotSupplied')}</strong>
    </div>
  );
}

export function MonitorCard({ monitor, refreshing, showUsagePace = true, onRefresh, onToggleAutoRefresh, onArchive, archivedView = false }: {
  monitor: Monitor;
  refreshing: boolean;
  showUsagePace?: boolean;
  onRefresh: () => void;
  onToggleAutoRefresh: (enabled: boolean) => void;
  onArchive: () => void;
  archivedView?: boolean;
}) {
  const { t, locale } = useI18n();
  const provider = PROVIDER_MAP[monitor.provider];
  const effectiveStatus = refreshing ? 'refreshing' : monitor.status;

  return (
    <article className={clsx('monitor-card', monitor.status !== 'healthy' && `monitor-card--${monitor.status}`)} style={{ '--provider-accent': provider.accent } as React.CSSProperties}>
      <header className="monitor-card__header">
        <div className="monitor-card__identity">
          <ProviderMark provider={monitor.provider} />
          <div className="monitor-card__names">
            <div className="monitor-card__product-row">
              <span className="product-pill">{monitor.product}</span>
              {monitor.planTier && <span className="plan-pill">{monitor.planTier}</span>}
              {monitor.billingMode && <span className="plan-pill">{t(monitor.billingMode)}</span>}
            </div>
            <h3>{monitor.accountName}</h3>
            <p>{monitor.providerIdentity ?? provider.name}</p>
          </div>
        </div>
        <StatusBadge status={effectiveStatus} />
      </header>

      {(monitor.status === 'stale' || monitor.status === 'error' || monitor.status === 'auth_required' || monitor.status === 'rate_limited') && (
        <div className={clsx('monitor-notice', `monitor-notice--${monitor.status}`)}>
          <TriangleAlert size={15} />
          <div>
            <strong>{monitor.status === 'stale' ? t('dataStale') : t(monitor.status)}</strong>
            {monitor.errorMessage && <p>{monitor.errorMessage}</p>}
            <span>
              {monitor.consecutiveFailures > 0 && `${t('failures')} ${monitor.consecutiveFailures}`}
              {monitor.nextRetryAt && ` · ${t('retryAt')} ${formatRelative(monitor.nextRetryAt, locale)}`}
            </span>
          </div>
        </div>
      )}

      <div className="monitor-card__body">
        {monitor.monitorType === 'coding' && monitor.resetCreditCount !== undefined && (
          <ResetCredits count={monitor.resetCreditCount} expiries={monitor.resetCreditExpiries} />
        )}
        {monitor.monitorType === 'coding'
          ? monitor.usageWindows.length
            ? <div className="usage-stack">{monitor.usageWindows.map((window) => <UsageWindowRow key={window.id} window={window} showPace={showUsagePace && monitor.status === 'healthy'} />)}</div>
            : <div className="empty-metric">{t('providerNotSupplied')}</div>
          : <ApiSummary monitor={monitor} showUsagePace={showUsagePace} />}
      </div>

      <div className="monitor-card__provenance">
        <SourceBadge kind={monitor.sourceKind} label={monitor.sourceLabel} />
        <span title={monitor.sourceLabel}>{monitor.sourceLabel}</span>
        {monitor.sourceAttempts && monitor.sourceAttempts.length > 0 && (
          <div className="source-attempts" aria-label={t('sourceAttempts')}>
            <span>{t('sourceAttempts')}</span>
            {monitor.sourceAttempts.map((attempt, index) => (
              <span
                className={clsx('source-attempt', `source-attempt--${attempt.status}`)}
                key={`${attempt.strategyId}-${index}`}
                title={`${attempt.strategyId}${attempt.failureCategory ? ` · ${attempt.failureCategory}` : ''}`}
              >
                {attemptKindLabel(attempt.kind, locale === 'zh-CN')}
              </span>
            ))}
          </div>
        )}
        <span className="dot-separator">•</span>
        <span>{t('lastUpdated')} {formatRelative(monitor.lastSuccessAt, locale)}</span>
      </div>

      <footer className="monitor-card__footer">
        <button className="icon-button icon-button--labeled" onClick={onRefresh} disabled={refreshing || archivedView} title={t('manualRefresh')}>
          <RefreshCw size={16} className={refreshing ? 'spin' : ''} /> <span>{t('manualRefresh')}</span>
        </button>
        <div className="monitor-card__footer-spacer" />
        {!archivedView && (
          <label className="compact-toggle-label" title={t('participate')}>
            <span>{t('autoRefresh')}</span>
            <Switch checked={monitor.autoRefresh} onChange={onToggleAutoRefresh} label={t('participate')} compact />
          </label>
        )}
        <button className="icon-button" onClick={onArchive} title={archivedView ? t('restore') : t('archive')}>
          {archivedView ? <RotateCcw size={17} /> : <Archive size={17} />}
        </button>
      </footer>
    </article>
  );
}
