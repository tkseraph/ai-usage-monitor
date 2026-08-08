import type { ReactElement } from 'react';
import { render } from '@testing-library/react';
import { I18nProvider } from '../lib/i18n';
import type { Monitor } from '../types';

export function renderWithI18n(ui: ReactElement) {
  return render(<I18nProvider>{ui}</I18nProvider>);
}

let monitorSeq = 0;

export function makeMonitor(overrides: Partial<Monitor>): Monitor {
  monitorSeq += 1;
  return {
    id: `monitor-${monitorSeq}`,
    provider: 'openai',
    product: 'Codex',
    accountName: 'Test account',
    monitorType: 'coding',
    usageWindows: [],
    alertRule: {
      enabled: false,
      quotaWarningPercent: 20,
      quotaCriticalPercent: 10,
      consecutiveFailureThreshold: 3,
      notifyAuthFailure: true,
    },
    status: 'healthy',
    sourceKind: 'official',
    sourceLabel: 'Test source',
    consecutiveFailures: 0,
    autoRefresh: true,
    archived: false,
    ...overrides,
  };
}

export const noop = () => {};
