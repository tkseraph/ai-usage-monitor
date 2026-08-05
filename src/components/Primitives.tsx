import clsx from 'clsx';
import { AlertCircle, Check, Clock3, FlaskConical, KeyRound, ShieldCheck, WifiOff } from 'lucide-react';
import claudeLogo from '../assets/provider-logos/claude.svg';
import deepseekLogo from '../assets/provider-logos/deepseek.svg';
import geminiLogo from '../assets/provider-logos/gemini.svg';
import chatglmLogo from '../assets/provider-logos/chatglm.svg';
import kimiLogo from '../assets/provider-logos/kimi.svg';
import openaiLogo from '../assets/provider-logos/openai.svg';
import qwenLogo from '../assets/provider-logos/qwen.svg';
import { PROVIDER_MAP } from '../data/providers';
import { useI18n } from '../lib/i18n';
import type { MonitorStatus, ProviderId, SourceKind } from '../types';

export function Switch({ checked, onChange, label, compact = false, disabled = false }: {
  checked: boolean; onChange: (value: boolean) => void; label: string; compact?: boolean; disabled?: boolean;
}) {
  return (
    <button
      type="button"
      className={clsx('switch', compact && 'switch--compact', checked && 'is-on')}
      role="switch"
      aria-checked={checked}
      aria-label={label}
      title={label}
      disabled={disabled}
      onClick={() => onChange(!checked)}
    >
      <span className="switch__thumb" />
    </button>
  );
}

const PROVIDER_LOGOS: Record<ProviderId, string> = {
  openai: openaiLogo,
  alibaba: qwenLogo,
  zhipu: chatglmLogo,
  moonshot: kimiLogo,
  deepseek: deepseekLogo,
  google: geminiLogo,
  anthropic: claudeLogo,
};

export function ProviderMark({ provider, size = 'md' }: { provider: ProviderId; size?: 'sm' | 'md' | 'lg' }) {
  const definition = PROVIDER_MAP[provider];
  return (
    <span
      className={clsx('provider-mark', `provider-mark--${size}`, `provider-mark--${provider}`)}
      style={{ '--provider-accent': definition.accent, '--provider-tint': definition.tint } as React.CSSProperties}
      aria-label={definition.name}
      role="img"
    >
      <img src={PROVIDER_LOGOS[provider]} alt="" aria-hidden="true" draggable={false} />
    </span>
  );
}

const statusIcons: Record<MonitorStatus, React.ReactNode> = {
  healthy: <Check size={12} strokeWidth={2.8} />,
  stale: <Clock3 size={12} />,
  error: <AlertCircle size={12} />,
  auth_required: <KeyRound size={12} />,
  rate_limited: <WifiOff size={12} />,
  refreshing: <span className="spinner spinner--tiny" />,
};

export function StatusBadge({ status }: { status: MonitorStatus }) {
  const { t } = useI18n();
  return <span className={clsx('status-badge', `status-badge--${status}`)}>{statusIcons[status]} {t(status)}</span>;
}

export function SourceBadge({ kind, label }: { kind: SourceKind; label: string }) {
  const { t } = useI18n();
  const icon = kind === 'official' ? <ShieldCheck size={12} /> : kind === 'demo' ? <FlaskConical size={12} /> : <KeyRound size={12} />;
  return <span className={clsx('source-badge', `source-badge--${kind}`)} title={label}>{icon}{t(kind)}</span>;
}

const PROGRESS_HIGH_THRESHOLD = 70;
const PROGRESS_MEDIUM_THRESHOLD = 30;

export function ProgressBar({ value, tone }: { value: number; tone?: 'good' | 'warn' | 'danger' }) {
  const normalized = Math.max(0, Math.min(100, value));
  const inferred = tone ?? (normalized >= PROGRESS_HIGH_THRESHOLD
    ? 'good'
    : normalized >= PROGRESS_MEDIUM_THRESHOLD
      ? 'warn'
      : 'danger');
  return (
    <div className="progress" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={normalized}>
      <span className={clsx('progress__fill', `progress__fill--${inferred}`)} style={{ width: `${normalized}%` }} />
    </div>
  );
}
