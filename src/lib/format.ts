export function formatDateTime(value: string | undefined, locale: string) {
  if (!value) return '—';
  const date = new Date(value);
  return new Intl.DateTimeFormat(locale, {
    month: '2-digit', day: '2-digit', hour: '2-digit', minute: '2-digit',
  }).format(date);
}

export function formatDateTimeWithZone(value: string | undefined, locale: string) {
  if (!value) return '—';
  const date = new Date(value);
  const parts = new Intl.DateTimeFormat(locale, {
    month: '2-digit', day: '2-digit', hour: '2-digit', minute: '2-digit', timeZoneName: 'shortOffset',
  }).formatToParts(date);
  const zone = parts.find((part) => part.type === 'timeZoneName')?.value ?? '';
  const dateTime = parts.filter((part) => part.type !== 'timeZoneName').map((part) => part.value).join('');
  return zone ? `${dateTime} ${zone}` : dateTime;
}

export function formatRelative(value: string | undefined, locale: string) {
  if (!value) return '—';
  const diff = new Date(value).getTime() - Date.now();
  const abs = Math.abs(diff);
  const formatter = new Intl.RelativeTimeFormat(locale, { numeric: 'auto' });
  if (abs < 60_000) return formatter.format(Math.round(diff / 1000), 'second');
  if (abs < 3_600_000) return formatter.format(Math.round(diff / 60_000), 'minute');
  if (abs < 86_400_000) return formatter.format(Math.round(diff / 3_600_000), 'hour');
  return formatter.format(Math.round(diff / 86_400_000), 'day');
}

export function formatNumber(value: number | undefined, locale: string, maximumFractionDigits = 2) {
  if (value === undefined) return '—';
  return new Intl.NumberFormat(locale, { maximumFractionDigits }).format(value);
}

export function formatMoney(value: number | undefined, currency: string | undefined, locale: string) {
  if (value === undefined) return '—';
  if (!currency) return formatNumber(value, locale);
  try {
    return new Intl.NumberFormat(locale, { style: 'currency', currency, maximumFractionDigits: 2 }).format(value);
  } catch {
    return `${formatNumber(value, locale)} ${currency}`;
  }
}

export function compactNumber(value: number | undefined, locale: string) {
  if (value === undefined) return '—';
  return new Intl.NumberFormat(locale, { notation: 'compact', maximumFractionDigits: 1 }).format(value);
}
