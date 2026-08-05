import { useEffect, useRef, useState } from 'react';
import { Check, CloudCog, Copy, ExternalLink, KeyRound, LogIn, RefreshCw, ShieldCheck, Square } from 'lucide-react';
import { backend, isTauriRuntime } from '../lib/backend';
import type {
  CredentialCandidate,
  DelegatedCliOAuthSessionView,
  MonitorType,
  OAuthCapability,
  ProviderId,
} from '../types';

const TERMINAL_PHASES = new Set<DelegatedCliOAuthSessionView['phase']>([
  'completed',
  'cancelled',
  'expired',
  'failed',
]);

export function DelegatedOAuthPanel({
  provider,
  monitorType,
  capabilities,
  candidates,
  selectedCandidate,
  detecting,
  locale,
  onSelectCandidate,
  onRescan,
}: {
  provider: ProviderId;
  monitorType: MonitorType;
  capabilities: OAuthCapability[];
  candidates: CredentialCandidate[];
  selectedCandidate: string;
  detecting: boolean;
  locale: 'zh-CN' | 'en';
  onSelectCandidate: (id: string) => void;
  onRescan: () => Promise<void>;
}) {
  const capability = capabilities.find((item) => item.method === 'oauth_cli');
  const [session, setSession] = useState<DelegatedCliOAuthSessionView>();
  const [starting, setStarting] = useState(false);
  const [flowError, setFlowError] = useState('');
  const sessionRef = useRef<DelegatedCliOAuthSessionView>();
  const rescannedSessionRef = useRef('');

  useEffect(() => {
    sessionRef.current = session;
  }, [session]);

  useEffect(() => () => {
    const current = sessionRef.current;
    if (current && !TERMINAL_PHASES.has(current.phase)) {
      void backend.cancelDelegatedCliOAuth(current.sessionId).catch(() => undefined);
    }
  }, []);

  useEffect(() => {
    if (!session || TERMINAL_PHASES.has(session.phase)) return;
    const timer = window.setInterval(() => {
      void backend.inspectDelegatedCliOAuth(session.sessionId)
        .then((next) => {
          setSession(next);
          setFlowError('');
        })
        .catch((cause) => setFlowError(cause instanceof Error ? cause.message : String(cause)));
    }, 700);
    return () => window.clearInterval(timer);
  }, [session?.sessionId, session?.phase]);

  useEffect(() => {
    if (session?.phase !== 'completed' || rescannedSessionRef.current === session.sessionId) return;
    rescannedSessionRef.current = session.sessionId;
    void onRescan();
  }, [onRescan, session?.phase, session?.sessionId]);

  const start = async () => {
    onSelectCandidate('');
    setStarting(true);
    setFlowError('');
    try {
      const next = await backend.beginDelegatedCliOAuth(provider, monitorType);
      setSession(next);
    } catch (cause) {
      setFlowError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setStarting(false);
    }
  };

  const cancel = async () => {
    if (!session) return;
    try {
      setSession(await backend.cancelDelegatedCliOAuth(session.sessionId));
    } catch (cause) {
      setFlowError(cause instanceof Error ? cause.message : String(cause));
    }
  };

  const reset = () => {
    setSession(undefined);
    setFlowError('');
  };

  const copyCode = async () => {
    if (!session?.userCode) return;
    await navigator.clipboard?.writeText(session.userCode).catch(() => undefined);
  };

  if (!capability) return null;

  const pending = session && !TERMINAL_PHASES.has(session.phase);
  const canLaunch = capability.launchSupported && capability.cliInstalled;
  const cliName = capability.cliName ?? 'Official CLI';
  const capabilityLabel = locale === 'zh-CN'
    ? capability.launchSupported
      ? `通过 ${cliName} 获取授权链接`
      : `通过 ${cliName} 完成 OAuth`
    : capability.launchSupported
      ? `Authorization link through ${cliName}`
      : `OAuth through ${cliName}`;
  const capabilityDescription = locale === 'zh-CN'
    ? capability.launchSupported
      ? `由官方 ${cliName} 生成授权链接并拥有认证文件。`
      : `请在 ${cliName} 的交互式终端中完成官方 OAuth 登录，之后返回并重新扫描凭证元数据。`
    : capability.launchSupported
      ? `The official ${cliName} generates the authorization link and owns the resulting credential file.`
      : `Complete the official interactive sign-in in ${cliName}, then return here and rescan credential metadata.`;

  return (
    <div className="oauth-delegated-flow">
      {!isTauriRuntime() && (
        <div className="oauth-demo-note">
          {locale === 'zh-CN'
            ? '浏览器演示：只模拟授权阶段，不会运行 CLI、打开真实链接或读取本机文件。'
            : 'Browser demo: phases are simulated; no CLI runs, real link opens, or local file is read.'}
        </div>
      )}

      <div className="oauth-capability-card">
        <span className="oauth-capability-card__icon"><LogIn size={20} /></span>
        <div>
          <strong>{capabilityLabel}</strong>
          <p>{capabilityDescription}</p>
          <div className="oauth-cli-availability">
            <span className={capability.cliInstalled ? 'is-available' : ''} />
            {capability.cliInstalled
              ? (locale === 'zh-CN' ? `已检测到 ${cliName}` : `${cliName} detected`)
              : (locale === 'zh-CN' ? `未检测到 ${cliName}` : `${cliName} not detected`)}
          </div>
        </div>
      </div>

      {capability.launchSupported ? (
        <div className="oauth-launch-box">
          {!session && (
            <>
              <div>
                <strong>{locale === 'zh-CN' ? '通过授权链接登录' : 'Sign in with an authorization link'}</strong>
                <span>{locale === 'zh-CN'
                  ? `点击后仅启动内置白名单中的官方 ${cliName} 登录命令。授权链接和认证文件均由 CLI 生成并拥有。`
                  : `This starts only the built-in allowlisted ${cliName} login command. The CLI generates and owns both the link and credential file.`}</span>
              </div>
              <button className="button button--primary" disabled={!canLaunch || starting} onClick={() => void start()}>
                {starting ? <span className="spinner spinner--tiny" /> : <ExternalLink size={16} />}
                {locale === 'zh-CN' ? '获取授权链接并登录' : 'Get authorization link & sign in'}
              </button>
              {!capability.cliInstalled && (
                <small>{locale === 'zh-CN'
                  ? `请先从厂商官方渠道安装 ${cliName}。本应用不会代为下载或执行远程脚本。`
                  : `Install ${cliName} from the Provider's official channel first. This app never downloads or runs remote scripts.`}</small>
              )}
            </>
          )}

          {session && (
            <div className={`oauth-session oauth-session--${session.phase}`}>
              {(session.phase === 'starting' || session.phase === 'awaiting_authorization') && (
                <>
                  <span className="spinner" />
                  <div>
                    <strong>{session.phase === 'starting'
                      ? (locale === 'zh-CN' ? `正在启动 ${session.cliName}…` : `Starting ${session.cliName}…`)
                      : session.browserOpened
                        ? (locale === 'zh-CN' ? '授权链接已在系统浏览器中打开' : 'Authorization link opened in your system browser')
                        : (locale === 'zh-CN' ? '官方 CLI 正在等待授权' : 'The official CLI is waiting for authorization')}</strong>
                    <span>{locale === 'zh-CN'
                      ? '请在厂商页面完成登录、验证码、MFA 或同意授权；本应用不会读取这些页面。'
                      : 'Complete sign-in, CAPTCHA, MFA, or consent on the Provider page. This app cannot read that page.'}</span>
                  </div>
                  <button className="button button--ghost button--small" onClick={() => void cancel()}><Square size={13} />{locale === 'zh-CN' ? '取消' : 'Cancel'}</button>
                </>
              )}

              {session.userCode && pending && (
                <div className="oauth-user-code">
                  <span>{locale === 'zh-CN' ? '一次性用户代码' : 'One-time user code'}</span>
                  <strong>{session.userCode}</strong>
                  <button className="icon-button" onClick={() => void copyCode()} title={locale === 'zh-CN' ? '复制代码' : 'Copy code'}><Copy size={15} /></button>
                </div>
              )}

              {session.phase === 'completed' && (
                <>
                  <Check size={21} />
                  <div>
                    <strong>{locale === 'zh-CN' ? '官方 CLI 已完成授权' : 'Official CLI authorization completed'}</strong>
                    <span>{locale === 'zh-CN'
                      ? '已重新扫描标准位置的文件元数据。请在下方明确选择 CLI 创建的凭证文件。'
                      : 'Standard locations were rescanned for file metadata. Explicitly select the credential created by the CLI below.'}</span>
                  </div>
                </>
              )}

              {(session.phase === 'cancelled' || session.phase === 'expired' || session.phase === 'failed') && (
                <>
                  <KeyRound size={20} />
                  <div>
                    <strong>{session.phase === 'cancelled'
                      ? (locale === 'zh-CN' ? '授权已取消' : 'Authorization cancelled')
                      : session.phase === 'expired'
                        ? (locale === 'zh-CN' ? '授权链接已过期' : 'Authorization link expired')
                        : (locale === 'zh-CN' ? '官方 CLI 未完成授权' : 'Official CLI did not complete authorization')}</strong>
                    <span>{locale === 'zh-CN'
                      ? '没有创建授权连接，也没有读取或修改 CLI 凭证。可以重新尝试。'
                      : 'No connection was created and no CLI credential was read or modified. You can retry.'}</span>
                  </div>
                  <button className="button button--secondary button--small" onClick={reset}>{locale === 'zh-CN' ? '重试' : 'Retry'}</button>
                </>
              )}
            </div>
          )}
        </div>
      ) : (
        <div className="oauth-interactive-note">
          <ExternalLink size={17} />
          <div>
            <strong>{locale === 'zh-CN' ? '此官方 CLI 需要交互式终端登录' : 'This official CLI requires an interactive terminal sign-in'}</strong>
            <span>{locale === 'zh-CN'
              ? `请自行在 ${cliName} 中选择官方 OAuth 登录。完成后回到这里点击“重新扫描”；本应用不会执行任意 Shell 命令。`
              : `Choose the official OAuth sign-in inside ${cliName}, then return and select Rescan. This app does not execute arbitrary shell commands.`}</span>
          </div>
        </div>
      )}

      <div className="oauth-security-note">
        <ShieldCheck size={17} />
        <span>{locale === 'zh-CN'
          ? '不索取厂商账号密码，不复制 OAuth client ID，不将授权码或 Token 发送到 WebView。认证文件由官方 CLI 创建；本应用仅在你明确选择后只读引用。'
          : 'No Provider password, copied OAuth client ID, authorization code, or token enters the webview. The official CLI creates the credential; this app references it read-only only after your explicit selection.'}</span>
      </div>

      <div className="credential-section-title">
        <h3>{locale === 'zh-CN' ? '选择登录后生成的 CLI 凭证' : 'Select the credential created after sign-in'}</h3>
        <button className="button button--secondary button--small" disabled={detecting || Boolean(pending)} onClick={() => void onRescan()}>
          <RefreshCw size={14} className={detecting ? 'spin' : ''} />{locale === 'zh-CN' ? '重新扫描' : 'Rescan'}
        </button>
      </div>

      {detecting ? (
        <div className="detecting"><span className="spinner" />{locale === 'zh-CN' ? '仅检查标准位置的文件元数据…' : 'Checking file metadata at standard locations only…'}</div>
      ) : candidates.length ? (
        <div className="candidate-list">
          {candidates.map((candidate) => (
            <button key={candidate.id} className={selectedCandidate === candidate.id ? 'is-selected' : ''} onClick={() => onSelectCandidate(candidate.id)}>
              <CloudCog size={19} />
              <span><strong>{candidate.label}</strong><small>{candidate.path} · {locale === 'zh-CN' ? '只读引用' : 'read-only reference'}</small></span>
              {selectedCandidate === candidate.id && <Check size={16} />}
            </button>
          ))}
        </div>
      ) : (
        <div className="no-candidates">
          <LogIn size={22} />
          <strong>{locale === 'zh-CN' ? '尚未检测到官方 CLI 登录' : 'No official CLI login detected yet'}</strong>
          <span>{locale === 'zh-CN' ? '完成官方 CLI 登录后点击“重新扫描”。' : 'Complete official CLI sign-in, then choose Rescan.'}</span>
        </div>
      )}

      {flowError && <div className="form-error">{flowError}</div>}
    </div>
  );
}
