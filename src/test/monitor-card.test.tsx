import { describe, expect, it, vi } from 'vitest';
import { screen } from '@testing-library/react';
import { MonitorCard } from '../components/MonitorCard';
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
});

describe('MonitorCard API summary', () => {
  it('shows an em dash for an unknown prepaid balance, never zero', () => {
    renderCard({ monitorType: 'api', billingMode: 'prepaid', balance: undefined });
    expect(screen.getByText('—')).toBeInTheDocument();
    expect(screen.queryByText('0')).not.toBeInTheDocument();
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
