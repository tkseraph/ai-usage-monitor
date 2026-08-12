import { describe, expect, it, vi } from 'vitest';
import { screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { DEFAULT_SETTINGS } from '../data/demo';
import { SettingsPage } from '../pages/SettingsPage';
import { renderWithI18n } from './helpers';

function renderSettings(overrides: Partial<Parameters<typeof SettingsPage>[0]> = {}) {
  const props: Parameters<typeof SettingsPage>[0] = {
    settings: { ...DEFAULT_SETTINGS },
    notificationPermissionState: 'granted',
    updateState: { status: 'idle' },
    appVersion: '0.1.0',
    onChange: vi.fn(),
    onToggleNotifications: vi.fn(async () => undefined),
    onTestNotification: vi.fn(async () => undefined),
    onCheckForUpdates: vi.fn(async () => undefined),
    onInstallUpdate: vi.fn(async () => undefined),
    onExportBackup: vi.fn(async () => undefined),
    onImportBackup: vi.fn(async () => undefined),
    onExportDiagnostics: vi.fn(async () => undefined),
    ...overrides,
  };
  renderWithI18n(<SettingsPage {...props} />);
  return props;
}

describe('SettingsPage updates', () => {
  it('shows current version and invokes a manual update check', async () => {
    const user = userEvent.setup();
    const props = renderSettings();
    expect(screen.getAllByText(/current version 0\.1\.0/i).length).toBeGreaterThan(0);
    await user.click(screen.getByRole('button', { name: /check for updates/i }));
    expect(props.onCheckForUpdates).toHaveBeenCalledOnce();
  });

  it('shows release notes and requires an explicit install action', async () => {
    const user = userEvent.setup();
    const props = renderSettings({
      updateState: {
        status: 'available',
        currentVersion: '0.1.0',
        version: '0.2.0',
        notes: 'Security fixes and provider updates.',
      },
    });
    expect(screen.getByText('Security fixes and provider updates.')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: /download & install/i }));
    expect(props.onInstallUpdate).toHaveBeenCalledOnce();
  });

  it('persists the estimated usage pace preference', async () => {
    const user = userEvent.setup();
    const props = renderSettings();
    await user.click(screen.getByRole('switch', { name: /show estimated usage pace/i }));
    expect(props.onChange).toHaveBeenCalledWith(expect.objectContaining({ showUsagePace: false }));
  });

  it('shows signature verification during download', () => {
    renderSettings({
      updateState: { status: 'downloading', downloadedBytes: 50, totalBytes: 100 },
    });
    expect(screen.getByText(/verifying signature · 50%/i)).toBeInTheDocument();
  });
});

describe('SettingsPage notification permission', () => {
  it('shows a test action only when permission is granted', async () => {
    const user = userEvent.setup();
    const props = renderSettings({ notificationPermissionState: 'granted' });
    await user.click(screen.getByRole('button', { name: /^test$/i }));
    expect(props.onTestNotification).toHaveBeenCalledOnce();
  });

  it('reports denied permission and does not pretend notifications are enabled', () => {
    renderSettings({ notificationPermissionState: 'denied' });
    expect(screen.getByText(/permission denied/i)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^test$/i })).not.toBeInTheDocument();
  });
});
