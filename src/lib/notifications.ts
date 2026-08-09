import { isTauriRuntime } from './backend';

export type LocalNotificationPermission = 'unknown' | 'granted' | 'denied' | 'unavailable';

export async function notificationPermission(): Promise<LocalNotificationPermission> {
  if (!isTauriRuntime()) return 'unavailable';
  try {
    const { isPermissionGranted } = await import('@tauri-apps/plugin-notification');
    return await isPermissionGranted() ? 'granted' : 'unknown';
  } catch {
    return 'unavailable';
  }
}

export async function ensureNotificationPermission(): Promise<LocalNotificationPermission> {
  if (!isTauriRuntime()) return 'unavailable';
  try {
    const { isPermissionGranted, requestPermission } = await import('@tauri-apps/plugin-notification');
    if (await isPermissionGranted()) return 'granted';
    const result = await requestPermission();
    return result === 'granted' ? 'granted' : 'denied';
  } catch {
    return 'unavailable';
  }
}

export async function sendTestNotification(locale: string): Promise<void> {
  if (!isTauriRuntime()) throw new Error('System notifications are unavailable in browser demo mode.');
  const permission = await ensureNotificationPermission();
  if (permission !== 'granted') throw new Error('System notification permission is not granted.');
  const { sendNotification } = await import('@tauri-apps/plugin-notification');
  sendNotification({
    title: locale === 'zh-CN' ? 'AI 用量监控' : 'AI Usage Monitor',
    body: locale === 'zh-CN' ? '本地通知工作正常。' : 'Local notifications are working.',
  });
}
