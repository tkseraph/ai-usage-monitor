import { describe, expect, it, vi } from 'vitest';
import { screen } from '@testing-library/react';
import { MonitorCard, urgentResetCreditIndex } from '../components/MonitorCard';
import { makeMonitor, noop, renderWithI18n } from './helpers';

function renderCard(overrides: Parameters<typeof makeMonitor>[0]) {
  const monitor = makeMonitor(overrides);
  return renderWithI18n(
    <MonitorCard
      monitor={monitor}
      refreshing={false}
      onRefresh={noop}
      onToggleAutoRefresh={noop}
      onArchive={noop}
    />,
  );
}

describe('MonitorCard usage windows', () => {
  it('renders the used and remaining percent for a coding window', () => {
    renderCard({
      monitorType: 'coding',
      usageWindows: [
        { id: 'w1', label: '5-hour limit', usedPercent: 40, remainingPercent: 60 },
      ],
    });
    expect(screen.getByText('5-hour limit')).toBeInTheDocument();
    expect(screen.getByText('40%')).toBeInTheDocument();
    expect(screen.getByText('60%')).toBeInTheDocument();
  });

  it('shows "not provided" instead of a fabricated zero when a window has no utilization', () => {
    renderCard({
      monitorType: 'coding',
      usageWindows: [{ id: 'w1', label: 'Weekly limit' }],
    });
    expect(screen.getByText(/not provided by provider/i)).toBeInTheDocument();
    expect(screen.queryByText('0%')).not.toBeInTheDocument();
  });

  it('shows an empty-state (not zero) when a coding monitor has no windows at all', () => {
    renderCard({ monitorType: 'coding', usageWindows: [] });
    expect(screen.getByText(/not provided by provider/i)).toBeInTheDocument();
    expect(screen.queryByText('0%')).not.toBeInTheDocument();
  });

  it('does not put an invalid reset time into the tooltip ISO string', () => {
    renderCard({
      monitorType: 'coding',
      usageWindows: [
        { id: 'w1', label: '5-hour', usedPercent: 10, remainingPercent: 90, resetAt: 'not-a-date' },
      ],
    });
    // The reset span is rendered (resetAt is truthy) but its title must not be
    // an "Invalid Date" artifact — isoTitle returns undefined for bad input.
    const label = screen.getByText('5-hour');
    const meta = label.closest('.usage-window')?.querySelector('[title]');
    expect(meta?.getAttribute('title') ?? '').not.toMatch(/invalid/i);
  });
  it('renders a pace estimate only from an exact reset and explicit duration', () => {
    const now = Date.parse('2026-08-12T04:00:00Z');
    vi.useFakeTimers();
    vi.setSystemTime(now);
    let view: ReturnType<typeof renderCard> | undefined;
    try {
      view = renderCard({
        monitorType: 'coding',
        status: 'healthy',
        usageWindows: [{
          id: 'weekly',
          label: 'Weekly limit',
          usedPercent: 60,
          remainingPercent: 40,
          resetAt: '2026-08-15T16:00:00Z',
          estimatedReset: false,
          windowDurationSeconds: 7 * 24 * 60 * 60,
        }],
      });
      expect(screen.getByText('Estimated pace')).toBeInTheDocument();
      expect(screen.getByText(/over sustainable pace/i)).toBeInTheDocument();
    } finally {
      view?.unmount();
      vi.useRealTimers();
    }
  });

  it('respects the user preference that disables pace display', () => {
    const monitor = makeMonitor({
      monitorType: 'coding',
      status: 'healthy',
      usageWindows: [{
        id: 'weekly',
        label: 'Weekly limit',
        usedPercent: 60,
        resetAt: '2026-08-15T16:00:00Z',
        windowDurationSeconds: 7 * 24 * 60 * 60,
      }],
    });
    renderWithI18n(
      <MonitorCard
        monitor={monitor}
        refreshing={false}
        showUsagePace={false}
        onRefresh={noop}
        onToggleAutoRefresh={noop}
        onArchive={noop}
      />,
    );
    expect(screen.queryByText('Estimated pace')).not.toBeInTheDocument();
  });

  it('hides pace for stale data and unknown window durations', () => {
    renderCard({
      monitorType: 'coding',
      status: 'stale',
      usageWindows: [{
        id: 'weekly',
        label: 'Weekly limit',
        usedPercent: 60,
        resetAt: '2026-08-15T16:00:00Z',
        windowDurationSeconds: 7 * 24 * 60 * 60,
      }],
    });
    expect(screen.queryByText('Estimated pace')).not.toBeInTheDocument();
  });
});

describe('MonitorCard source attempts', () => {
  it('shows only reviewed source metadata and failure category', () => {
    renderCard({
      sourceAttempts: [
        { strategyId: 'openai.codex.cli_rpc', kind: 'local_probe', status: 'unavailable' },
        { strategyId: 'openai.codex.oauth_usage', kind: 'oauth_api', status: 'succeeded' },
      ],
    });
    expect(screen.getByLabelText('Source attempts')).toBeInTheDocument();
    expect(screen.getByText('OAuth API')).toBeInTheDocument();
    expect(screen.getByText('Local probe')).toBeInTheDocument();
    expect(screen.queryByText(/https?:\/\//)).not.toBeInTheDocument();
  });
});

describe('Codex reset credit expiry emphasis', () => {
  const now = Date.parse('2026-08-12T04:00:00Z');

  it('selects only the soonest future credit during its final hour', () => {
    expect(urgentResetCreditIndex([
      '2026-08-12T04:41:00Z',
      '2026-08-13T01:00:00Z',
      '2026-08-12T04:52:00Z',
    ], now)).toBe(0);
  });

  it('does not mark exactly one hour remaining as urgent', () => {
    expect(urgentResetCreditIndex(['2026-08-12T05:00:00Z'], now)).toBeUndefined();
  });

  it('ignores expired and invalid dates rather than warning on the wrong row', () => {
    expect(urgentResetCreditIndex([
      '2026-08-12T03:59:59Z',
      'not-a-date',
      '2026-08-12T04:30:00Z',
    ], now)).toBe(2);
  });

  it('renders the soonest final-hour credit with the danger treatment', () => {
    vi.useFakeTimers();
    vi.setSystemTime(now);
    let view: ReturnType<typeof renderCard> | undefined;
    try {
      view = renderCard({
        provider: 'openai',
        monitorType: 'coding',
        resetCreditCount: 2,
        resetCreditExpiries: ['2026-08-12T04:41:00Z', '2026-08-13T01:00:00Z'],
      });
      const urgentRow = screen.getByText('Reset #1').closest('.reset-credits__row');
      const ordinaryRow = screen.getByText('Reset #2').closest('.reset-credits__row');
      expect(urgentRow).toHaveClass('reset-credits__row--urgent');
      expect(urgentRow).toHaveAttribute('title', expect.stringContaining('Expires within 1 hour'));
      expect(ordinaryRow).not.toHaveClass('reset-credits__row--urgent');
    } finally {
      view?.unmount();
      vi.useRealTimers();
    }
  });
});

describe('MonitorCard API summary', () => {
  it('shows an em dash for an unknown prepaid balance, never zero', () => {
    renderCard({ monitorType: 'api', billingMode: 'prepaid', balance: undefined });
    expect(screen.getByText('—')).toBeInTheDocument();
    expect(screen.queryByText('0')).not.toBeInTheDocument();
  });

  it('shows paid and granted DeepSeek balances without recomputing the total', () => {
    renderCard({
      provider: 'deepseek',
      monitorType: 'api',
      billingMode: 'prepaid',
      currency: 'USD',
      balance: 50,
      balanceBreakdown: { paid: 40, granted: 10 },
    });
    expect(screen.getByText('Paid balance')).toBeInTheDocument();
    expect(screen.getByText('Granted balance')).toBeInTheDocument();
    expect(screen.getByText('$40.00')).toBeInTheDocument();
    expect(screen.getByText('$10.00')).toBeInTheDocument();
    expect(screen.getByText('$50.00')).toBeInTheDocument();
  });

  it('omits an unknown breakdown component instead of showing it as zero', () => {
    renderCard({
      provider: 'deepseek',
      monitorType: 'api',
      billingMode: 'prepaid',
      currency: 'USD',
      balance: 12,
      balanceBreakdown: { granted: 2 },
    });
    expect(screen.queryByText('Paid balance')).not.toBeInTheDocument();
    expect(screen.getByText('Granted balance')).toBeInTheDocument();
    expect(screen.queryByText('$0.00')).not.toBeInTheDocument();
  });

  it('flags an over-budget postpaid monitor instead of clamping to zero', () => {
    renderCard({
      monitorType: 'api',
      billingMode: 'postpaid',
      currency: 'USD',
      budget: 50,
      cycleSpend: 80,
    });
    expect(screen.getByText(/over budget/i)).toBeInTheDocument();
  });

  it('shows remaining budget when under budget', () => {
    renderCard({
      monitorType: 'api',
      billingMode: 'postpaid',
      currency: 'USD',
      budget: 100,
      cycleSpend: 30,
    });
    expect(screen.getByText(/remaining/i)).toBeInTheDocument();
  });

  it('renders the unknown placeholder when billing mode is unknown', () => {
    renderCard({ monitorType: 'api', billingMode: 'unknown', usageWindows: [] });
    // 'Unknown' appears both as the billing-mode pill and the summary label.
    expect(screen.getAllByText('Unknown').length).toBeGreaterThan(0);
    expect(screen.getByText(/not provided by provider/i)).toBeInTheDocument();
  });
});

describe('MonitorCard status notice', () => {
  it('shows the stale notice with the error message and failure count', () => {
    renderCard({
      status: 'stale',
      errorMessage: 'Network unreachable',
      consecutiveFailures: 3,
    });
    expect(screen.getByText('Network unreachable')).toBeInTheDocument();
    expect(screen.getByText(/3/)).toBeInTheDocument();
  });

  it('disables the refresh button while refreshing', () => {
    const monitor = makeMonitor({});
    renderWithI18n(
      <MonitorCard
        monitor={monitor}
        refreshing
        onRefresh={noop}
        onToggleAutoRefresh={noop}
        onArchive={noop}
      />,
    );
    const buttons = screen.getAllByRole('button');
    expect(buttons[0]).toBeDisabled();
  });
});
