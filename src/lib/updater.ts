import { invoke } from '@tauri-apps/api/core';
import type { DownloadEvent, Update } from '@tauri-apps/plugin-updater';
import { getVersion } from '@tauri-apps/api/app';
import { isTauriRuntime } from './backend';

export type AppUpdateStatus =
  | 'idle'
  | 'checking'
  | 'available'
  | 'up_to_date'
  | 'downloading'
  | 'installed'
  | 'unavailable'
  | 'error';

export interface AppUpdateState {
  status: AppUpdateStatus;
  currentVersion?: string;
  version?: string;
  date?: string;
  notes?: string;
  downloadedBytes?: number;
  totalBytes?: number;
  message?: string;
}

let pendingUpdate: Update | null = null;

export async function currentAppVersion(): Promise<string> {
  if (!isTauriRuntime()) return '1.0.0-demo';
  return getVersion();
}

export async function checkForAppUpdate(): Promise<AppUpdateState> {
  const currentVersion = await currentAppVersion();
  if (!isTauriRuntime()) {
    return { status: 'unavailable', currentVersion, message: 'Update checks are available only in the signed desktop build.' };
  }

  if (pendingUpdate) {
    await pendingUpdate.close().catch(() => undefined);
    pendingUpdate = null;
  }

  try {
    if (!await invoke<boolean>('updater_available')) {
      return {status: 'unavailable', currentVersion, message: '此构建未配置签名更新通道 / No signed update channel is configured for this build.'};
    }
    const { check } = await import('@tauri-apps/plugin-updater');
    const update = await check({ timeout: 20_000 });
    if (!update) return { status: 'up_to_date', currentVersion };
    pendingUpdate = update;
    return {
      status: 'available',
      currentVersion: update.currentVersion,
      version: update.version,
      date: update.date,
      notes: update.body,
    };
  } catch (error) {
    return {
      status: 'error',
      currentVersion,
      message: error instanceof Error ? error.message : String(error),
    };
  }
}

export async function installAvailableUpdate(
  onProgress: (state: AppUpdateState) => void,
): Promise<AppUpdateState> {
  const update = pendingUpdate;
  if (!update) {
    return { status: 'error', message: 'No verified update is ready to install.' };
  }

  let downloadedBytes = 0;
  let totalBytes: number | undefined;
  const base: AppUpdateState = {
    status: 'downloading',
    currentVersion: update.currentVersion,
    version: update.version,
    date: update.date,
    notes: update.body,
  };

  const report = (event: DownloadEvent) => {
    if (event.event === 'Started') {
      totalBytes = event.data.contentLength;
      onProgress({ ...base, downloadedBytes, totalBytes });
    } else if (event.event === 'Progress') {
      downloadedBytes += event.data.chunkLength;
      onProgress({ ...base, downloadedBytes, totalBytes });
    }
  };

  try {
    await update.downloadAndInstall(report, { timeout: 120_000 });
    pendingUpdate = null;
    return {
      ...base,
      status: 'installed',
      downloadedBytes,
      totalBytes,
    };
  } catch (error) {
    return {
      ...base,
      status: 'error',
      downloadedBytes,
      totalBytes,
      message: error instanceof Error ? error.message : String(error),
    };
  }
}

export async function dismissAvailableUpdate(): Promise<void> {
  if (!pendingUpdate) return;
  await pendingUpdate.close().catch(() => undefined);
  pendingUpdate = null;
}
