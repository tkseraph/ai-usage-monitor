use std::{
    collections::HashMap,
    env,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, MutexGuard,
    },
    time::Duration as StdDuration,
};

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use chrono::{DateTime, Duration, Utc};
use rand::{rngs::OsRng, RngCore};
use serde::{Deserialize, Serialize};
use tauri::AppHandle;
use tokio::{
    io::AsyncReadExt,
    process::Command,
    sync::mpsc,
    time::{sleep, timeout},
};
use url::Url;
use zeroize::Zeroize;

use crate::{
    credentials::detect_credentials,
    models::{MonitorType, ProviderId},
};

const SESSION_ID_BYTES: usize = 32;
const MAX_PENDING_SESSIONS: usize = 16;
const MAX_RETAINED_SESSIONS: usize = 64;
const SESSION_LIFETIME_MINUTES: i64 = 15;
const TERMINAL_RETENTION_MINUTES: i64 = 10;
const OUTPUT_BUFFER_LIMIT: usize = 16 * 1024;
const OUTPUT_TAIL_BYTES: usize = 2 * 1024;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DelegatedCliOAuthFlow {
    Browser,
    Device,
    Interactive,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DelegatedCliOAuthPhase {
    Starting,
    AwaitingAuthorization,
    Completed,
    Cancelled,
    Expired,
    Failed,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DelegatedCliOAuthErrorCategory {
    LaunchFailed,
    AuthorizationFailed,
    TimedOut,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DelegatedCliOAuthSessionView {
    pub session_id: String,
    pub provider: ProviderId,
    pub monitor_type: MonitorType,
    pub cli_name: String,
    pub flow: DelegatedCliOAuthFlow,
    pub phase: DelegatedCliOAuthPhase,
    pub expires_at: String,
    pub browser_opened: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub candidate_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_category: Option<DelegatedCliOAuthErrorCategory>,
}

#[derive(Debug, Clone, Copy)]
pub struct DelegatedCliDefinition {
    pub cli_name: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    pub executable_name: &'static str,
    pub args: &'static [&'static str],
    pub flow: DelegatedCliOAuthFlow,
    pub launch_supported: bool,
    allowed_hosts: &'static [&'static str],
    home_candidates: &'static [&'static str],
    absolute_candidates: &'static [&'static str],
}

const OPENAI: DelegatedCliDefinition = DelegatedCliDefinition {
    cli_name: "Codex CLI",
    label: "Authorization link through Codex CLI",
    description: "AI Usage Monitor starts the official Codex CLI device flow. Codex generates the authorization link and owns the resulting credential file.",
    executable_name: "codex",
    args: &["login", "--device-auth"],
    flow: DelegatedCliOAuthFlow::Device,
    launch_supported: true,
    allowed_hosts: &["openai.com", "chatgpt.com"],
    home_candidates: &[".local/bin/codex", ".npm-global/bin/codex"],
    absolute_candidates: &["/opt/homebrew/bin/codex", "/usr/local/bin/codex"],
};

const ANTHROPIC: DelegatedCliDefinition = DelegatedCliDefinition {
    cli_name: "Claude Code",
    label: "Authorization link through Claude Code",
    description: "AI Usage Monitor starts the official Claude Code sign-in command. Claude Code owns the OAuth client identity, callback, and resulting credential file.",
    executable_name: "claude",
    args: &["auth", "login", "--claudeai"],
    flow: DelegatedCliOAuthFlow::Browser,
    launch_supported: true,
    allowed_hosts: &["anthropic.com", "claude.ai"],
    home_candidates: &[".local/bin/claude"],
    absolute_candidates: &["/opt/homebrew/bin/claude", "/usr/local/bin/claude"],
};

const GOOGLE: DelegatedCliDefinition = DelegatedCliDefinition {
    cli_name: "Gemini CLI",
    label: "OAuth through Gemini CLI",
    description: "Gemini CLI currently requires its own interactive terminal sign-in. Complete that official flow, then return here and rescan the credential metadata.",
    executable_name: "gemini",
    args: &[],
    flow: DelegatedCliOAuthFlow::Interactive,
    launch_supported: false,
    allowed_hosts: &["accounts.google.com"],
    home_candidates: &[".local/bin/gemini", ".npm-global/bin/gemini"],
    absolute_candidates: &["/opt/homebrew/bin/gemini", "/usr/local/bin/gemini"],
};

const ALIBABA: DelegatedCliDefinition = DelegatedCliDefinition {
    cli_name: "Qwen Code",
    label: "OAuth through Qwen Code",
    description: "Qwen Code currently requires its own interactive terminal sign-in. Complete that official flow, then return here and rescan the credential metadata.",
    executable_name: "qwen",
    args: &[],
    flow: DelegatedCliOAuthFlow::Interactive,
    launch_supported: false,
    allowed_hosts: &["qwen.ai", "aliyun.com"],
    home_candidates: &[".local/bin/qwen", ".npm-global/bin/qwen"],
    absolute_candidates: &["/opt/homebrew/bin/qwen", "/usr/local/bin/qwen"],
};

const MOONSHOT: DelegatedCliDefinition = DelegatedCliDefinition {
    cli_name: "Kimi CLI",
    label: "Authorization link through Kimi CLI",
    description: "AI Usage Monitor starts the official Kimi CLI device-code flow. Kimi CLI generates the authorization link and owns the resulting credential file.",
    executable_name: "kimi",
    args: &["login"],
    flow: DelegatedCliOAuthFlow::Device,
    launch_supported: true,
    allowed_hosts: &["kimi.com", "moonshot.cn", "moonshot.ai"],
    home_candidates: &[".kimi-code/bin/kimi", ".local/bin/kimi"],
    absolute_candidates: &["/opt/homebrew/bin/kimi", "/usr/local/bin/kimi"],
};

pub fn definition(
    provider: ProviderId,
    monitor_type: MonitorType,
) -> Option<&'static DelegatedCliDefinition> {
    if monitor_type != MonitorType::Coding {
        return None;
    }
    match provider {
        ProviderId::Openai => Some(&OPENAI),
        ProviderId::Anthropic => Some(&ANTHROPIC),
        ProviderId::Google => Some(&GOOGLE),
        ProviderId::Alibaba => Some(&ALIBABA),
        ProviderId::Moonshot => Some(&MOONSHOT),
        ProviderId::Zhipu | ProviderId::Deepseek => None,
    }
}

pub fn cli_is_installed(definition: &DelegatedCliDefinition) -> bool {
    resolve_executable(definition).is_some()
}

#[derive(Clone)]
struct DelegatedCancellation {
    cancelled: Arc<AtomicBool>,
    notify: Arc<tokio::sync::Notify>,
}

impl DelegatedCancellation {
    fn new() -> Self {
        Self {
            cancelled: Arc::new(AtomicBool::new(false)),
            notify: Arc::new(tokio::sync::Notify::new()),
        }
    }

    fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        self.notify.notify_waiters();
    }

    async fn cancelled(&self) {
        loop {
            if self.cancelled.load(Ordering::Acquire) {
                return;
            }
            let notified = self.notify.notified();
            if self.cancelled.load(Ordering::Acquire) {
                return;
            }
            notified.await;
        }
    }
}

pub struct DelegatedCliSessionStart {
    pub view: DelegatedCliOAuthSessionView,
    definition: &'static DelegatedCliDefinition,
    executable: PathBuf,
    cancellation: DelegatedCancellation,
}

#[derive(Clone, Default)]
pub struct DelegatedCliOAuthManager {
    sessions: Arc<Mutex<HashMap<String, DelegatedCliSession>>>,
}

struct DelegatedCliSession {
    id: String,
    provider: ProviderId,
    monitor_type: MonitorType,
    cli_name: String,
    flow: DelegatedCliOAuthFlow,
    phase: DelegatedCliOAuthPhase,
    expires_at: DateTime<Utc>,
    browser_opened: bool,
    user_code: Option<String>,
    candidate_count: Option<usize>,
    error_category: Option<DelegatedCliOAuthErrorCategory>,
    cancellation: DelegatedCancellation,
}

impl DelegatedCliOAuthManager {
    pub fn begin(
        &self,
        provider: ProviderId,
        monitor_type: MonitorType,
    ) -> Result<DelegatedCliSessionStart, String> {
        let definition = definition(provider, monitor_type)
            .ok_or_else(|| "Official CLI OAuth is unavailable for this monitor".to_string())?;
        if !definition.launch_supported {
            return Err(format!(
                "{} requires an interactive terminal sign-in; complete it in the official CLI, then rescan here",
                definition.cli_name
            ));
        }
        let executable = resolve_executable(definition).ok_or_else(|| {
            format!(
                "{} is not installed or is not available in an approved executable location",
                definition.cli_name
            )
        })?;

        let now = Utc::now();
        let mut sessions = self.lock()?;
        prepare_session_slot(&mut sessions, now)?;
        let id = opaque_session_id();
        let cancellation = DelegatedCancellation::new();
        let session = DelegatedCliSession {
            id: id.clone(),
            provider,
            monitor_type,
            cli_name: definition.cli_name.into(),
            flow: definition.flow,
            phase: DelegatedCliOAuthPhase::Starting,
            expires_at: now + Duration::minutes(SESSION_LIFETIME_MINUTES),
            browser_opened: false,
            user_code: None,
            candidate_count: None,
            error_category: None,
            cancellation: cancellation.clone(),
        };
        let view = session.view();
        sessions.insert(id, session);
        Ok(DelegatedCliSessionStart {
            view,
            definition,
            executable,
            cancellation,
        })
    }

    pub fn inspect(&self, session_id: &str) -> Result<DelegatedCliOAuthSessionView, String> {
        validate_session_id(session_id)?;
        let now = Utc::now();
        let mut sessions = self.lock()?;
        let session = sessions
            .get_mut(session_id)
            .ok_or_else(|| "Official CLI OAuth session not found".to_string())?;
        session.expire_if_needed(now);
        Ok(session.view())
    }

    pub fn cancel(&self, session_id: &str) -> Result<DelegatedCliOAuthSessionView, String> {
        validate_session_id(session_id)?;
        let mut sessions = self.lock()?;
        let session = sessions
            .get_mut(session_id)
            .ok_or_else(|| "Official CLI OAuth session not found".to_string())?;
        if !is_terminal_phase(session.phase) {
            session.phase = DelegatedCliOAuthPhase::Cancelled;
            session.error_category = None;
            session.cancellation.cancel();
        }
        Ok(session.view())
    }

    fn mark_waiting(&self, session_id: &str) {
        let _ = self.update_pending(session_id, |session| {
            session.phase = DelegatedCliOAuthPhase::AwaitingAuthorization;
        });
    }

    fn update_presentation(
        &self,
        session_id: &str,
        browser_opened: bool,
        user_code: Option<String>,
    ) {
        let _ = self.update_pending(session_id, |session| {
            session.browser_opened |= browser_opened;
            if user_code.is_some() {
                session.user_code = user_code;
            }
        });
    }

    fn complete(&self, session_id: &str, candidate_count: usize) {
        let _ = self.update_pending(session_id, |session| {
            session.phase = DelegatedCliOAuthPhase::Completed;
            session.candidate_count = Some(candidate_count);
            session.error_category = None;
        });
    }

    fn fail(&self, session_id: &str, category: DelegatedCliOAuthErrorCategory) {
        let _ = self.update_pending(session_id, |session| {
            session.phase = if category == DelegatedCliOAuthErrorCategory::TimedOut {
                DelegatedCliOAuthPhase::Expired
            } else {
                DelegatedCliOAuthPhase::Failed
            };
            session.error_category = Some(category);
            session.cancellation.cancel();
        });
    }

    fn update_pending<F>(&self, session_id: &str, update: F) -> Result<(), String>
    where
        F: FnOnce(&mut DelegatedCliSession),
    {
        let mut sessions = self.lock()?;
        let session = sessions
            .get_mut(session_id)
            .ok_or_else(|| "Official CLI OAuth session not found".to_string())?;
        if !is_terminal_phase(session.phase) {
            update(session);
        }
        Ok(())
    }

    fn lock(&self) -> Result<MutexGuard<'_, HashMap<String, DelegatedCliSession>>, String> {
        self.sessions
            .lock()
            .map_err(|_| "Official CLI OAuth session manager is unavailable".to_string())
    }
}

impl DelegatedCliSession {
    fn view(&self) -> DelegatedCliOAuthSessionView {
        DelegatedCliOAuthSessionView {
            session_id: self.id.clone(),
            provider: self.provider,
            monitor_type: self.monitor_type,
            cli_name: self.cli_name.clone(),
            flow: self.flow,
            phase: self.phase,
            expires_at: self.expires_at.to_rfc3339(),
            browser_opened: self.browser_opened,
            user_code: self.user_code.clone(),
            candidate_count: self.candidate_count,
            error_category: self.error_category,
        }
    }

    fn expire_if_needed(&mut self, now: DateTime<Utc>) {
        if now >= self.expires_at && !is_terminal_phase(self.phase) {
            self.phase = DelegatedCliOAuthPhase::Expired;
            self.error_category = Some(DelegatedCliOAuthErrorCategory::TimedOut);
            self.cancellation.cancel();
        }
    }
}

pub async fn run_delegated_cli_authorization(
    manager: DelegatedCliOAuthManager,
    app: AppHandle,
    start: DelegatedCliSessionStart,
) {
    let session_id = start.view.session_id.clone();
    let provider = start.view.provider;
    let mut command = Command::new(&start.executable);
    command
        .args(start.definition.args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .env("NO_COLOR", "1")
        .env("CLICOLOR", "0");
    if let Some(home) = dirs::home_dir() {
        command.current_dir(home);
    }

    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(_) => {
            manager.fail(&session_id, DelegatedCliOAuthErrorCategory::LaunchFailed);
            return;
        }
    };
    manager.mark_waiting(&session_id);

    let (output_tx, mut output_rx) = mpsc::channel::<Vec<u8>>(16);
    if let Some(stdout) = child.stdout.take() {
        spawn_output_reader(stdout, output_tx.clone());
    }
    if let Some(stderr) = child.stderr.take() {
        spawn_output_reader(stderr, output_tx.clone());
    }
    drop(output_tx);

    let mut inspector = OutputInspector::default();
    let lifetime = sleep(StdDuration::from_secs(
        (SESSION_LIFETIME_MINUTES * 60) as u64,
    ));
    tokio::pin!(lifetime);

    loop {
        tokio::select! {
            _ = start.cancellation.cancelled() => {
                let _ = child.kill().await;
                return;
            }
            _ = &mut lifetime => {
                let _ = child.kill().await;
                manager.fail(&session_id, DelegatedCliOAuthErrorCategory::TimedOut);
                return;
            }
            output = output_rx.recv() => {
                if let Some(mut output) = output {
                    let presentation = inspector.inspect(provider, &output);
                    output.zeroize();
                    let mut browser_opened = false;
                    if let Some(url) = presentation.authorization_url {
                        if !inspector.browser_opened {
                            inspector.browser_opened = true;
                            browser_opened = open_system_browser(&app, url.as_str()).await;
                        }
                    }
                    manager.update_presentation(
                        &session_id,
                        browser_opened,
                        presentation.user_code,
                    );
                }
            }
            status = child.wait() => {
                match status {
                    Ok(status) if status.success() => {
                        // Give the official CLI a brief moment to finish an atomic credential-file
                        // replacement before metadata-only detection runs.
                        sleep(StdDuration::from_millis(250)).await;
                        let candidate_count = detect_credentials(provider)
                            .into_iter()
                            .filter(|candidate| !candidate.path.starts_with("env://"))
                            .count();
                        manager.complete(&session_id, candidate_count);
                    }
                    Ok(_) => manager.fail(
                        &session_id,
                        DelegatedCliOAuthErrorCategory::AuthorizationFailed,
                    ),
                    Err(_) => manager.fail(
                        &session_id,
                        DelegatedCliOAuthErrorCategory::LaunchFailed,
                    ),
                }
                return;
            }
        }
    }
}

fn spawn_output_reader<R>(mut reader: R, sender: mpsc::Sender<Vec<u8>>)
where
    R: tokio::io::AsyncRead + Unpin + Send + 'static,
{
    tauri::async_runtime::spawn(async move {
        let mut chunk = vec![0_u8; 1024];
        loop {
            match reader.read(&mut chunk).await {
                Ok(0) | Err(_) => break,
                Ok(read) => {
                    if sender.send(chunk[..read].to_vec()).await.is_err() {
                        break;
                    }
                }
            }
        }
        chunk.zeroize();
    });
}

#[derive(Default)]
struct OutputInspector {
    buffer: Vec<u8>,
    browser_opened: bool,
    user_code: Option<String>,
}

struct OutputPresentation {
    authorization_url: Option<Url>,
    user_code: Option<String>,
}

impl OutputInspector {
    fn inspect(&mut self, provider: ProviderId, output: &[u8]) -> OutputPresentation {
        if self.buffer.len() + output.len() > OUTPUT_BUFFER_LIMIT {
            let keep_from = self.buffer.len().saturating_sub(OUTPUT_TAIL_BYTES);
            let mut tail = self.buffer.split_off(keep_from);
            self.buffer.zeroize();
            self.buffer.append(&mut tail);
        }
        self.buffer.extend_from_slice(output);
        let text = String::from_utf8_lossy(&self.buffer);
        let authorization_url = extract_allowed_url(provider, &text);
        let user_code = extract_user_code(&text);
        if user_code.is_some() {
            self.user_code = user_code.clone();
        }
        OutputPresentation {
            authorization_url,
            user_code: user_code.or_else(|| self.user_code.clone()),
        }
    }
}

impl Drop for OutputInspector {
    fn drop(&mut self) {
        self.buffer.zeroize();
        if let Some(code) = self.user_code.as_mut() {
            code.zeroize();
        }
    }
}

fn extract_allowed_url(provider: ProviderId, text: &str) -> Option<Url> {
    let definition = definition(provider, MonitorType::Coding)?;
    for (start, _) in text.match_indices("https://") {
        let candidate = &text[start..];
        let end = candidate
            .char_indices()
            .find(|(index, character)| {
                *index > 0
                    && (character.is_whitespace()
                        || character.is_control()
                        || matches!(character, '"' | '\'' | '<' | '>' | '`'))
            })
            .map(|(index, _)| index)
            .unwrap_or(candidate.len());
        let candidate = candidate[..end].trim_end_matches(|character: char| {
            matches!(character, '.' | ',' | ';' | ')' | ']' | '}')
        });
        let Ok(url) = Url::parse(candidate) else {
            continue;
        };
        let Some(host) = url.host_str().map(str::to_ascii_lowercase) else {
            continue;
        };
        if url.scheme() == "https"
            && url.username().is_empty()
            && url.password().is_none()
            && definition
                .allowed_hosts
                .iter()
                .any(|allowed| host == *allowed || host.ends_with(&format!(".{allowed}")))
        {
            return Some(url);
        }
    }
    None
}

fn extract_user_code(text: &str) -> Option<String> {
    text.split(|character: char| !(character.is_ascii_alphanumeric() || character == '-'))
        .filter(|candidate| (7..=17).contains(&candidate.len()))
        .filter(|candidate| candidate.contains('-'))
        .filter(|candidate| !candidate.starts_with('-') && !candidate.ends_with('-'))
        .filter(|candidate| {
            candidate
                .bytes()
                .all(|value| value.is_ascii_uppercase() || value.is_ascii_digit() || value == b'-')
        })
        .find(|candidate| {
            let meaningful = candidate
                .bytes()
                .filter(|value| value.is_ascii_uppercase() || value.is_ascii_digit())
                .count();
            meaningful >= 6
        })
        .map(str::to_string)
}

async fn open_system_browser(_app: &AppHandle, url: &str) -> bool {
    let parsed = match Url::parse(url) {
        Ok(parsed) if parsed.scheme() == "https" => parsed,
        _ => return false,
    };

    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = Command::new("/usr/bin/open");
        command.arg(parsed.as_str());
        command
    };
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut command = Command::new("rundll32.exe");
        command.args(["url.dll,FileProtocolHandler", parsed.as_str()]);
        command
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = {
        let mut command = Command::new("xdg-open");
        command.arg(parsed.as_str());
        command
    };

    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    matches!(
        timeout(StdDuration::from_secs(5), command.status()).await,
        Ok(Ok(status)) if status.success()
    )
}

fn resolve_executable(definition: &DelegatedCliDefinition) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(home) = dirs::home_dir() {
        candidates.extend(
            definition
                .home_candidates
                .iter()
                .map(|candidate| home.join(candidate)),
        );
        #[cfg(windows)]
        if let Ok(app_data) = env::var("APPDATA") {
            candidates.push(
                PathBuf::from(app_data)
                    .join("npm")
                    .join(format!("{}.cmd", definition.executable_name)),
            );
        }
    }
    candidates.extend(definition.absolute_candidates.iter().map(PathBuf::from));
    if let Some(path) = env::var_os("PATH") {
        for directory in env::split_paths(&path) {
            candidates.push(directory.join(definition.executable_name));
            #[cfg(windows)]
            {
                candidates.push(directory.join(format!("{}.exe", definition.executable_name)));
                candidates.push(directory.join(format!("{}.cmd", definition.executable_name)));
            }
        }
    }
    candidates
        .into_iter()
        .find(|candidate| executable_is_file(candidate))
}

fn executable_is_file(path: &Path) -> bool {
    path.canonicalize()
        .ok()
        .and_then(|resolved| resolved.metadata().ok())
        .map(|metadata| metadata.is_file())
        .unwrap_or(false)
}

fn prepare_session_slot(
    sessions: &mut HashMap<String, DelegatedCliSession>,
    now: DateTime<Utc>,
) -> Result<(), String> {
    for session in sessions.values_mut() {
        session.expire_if_needed(now);
    }
    sessions.retain(|_, session| {
        !is_terminal_phase(session.phase)
            || now < session.expires_at + Duration::minutes(TERMINAL_RETENTION_MINUTES)
    });
    if sessions
        .values()
        .filter(|session| !is_terminal_phase(session.phase))
        .count()
        >= MAX_PENDING_SESSIONS
    {
        return Err("Too many official CLI OAuth sessions are active".into());
    }
    while sessions.len() >= MAX_RETAINED_SESSIONS {
        let Some(oldest) = sessions
            .iter()
            .filter(|(_, session)| is_terminal_phase(session.phase))
            .min_by_key(|(_, session)| session.expires_at)
            .map(|(id, _)| id.clone())
        else {
            return Err("Too many official CLI OAuth sessions are active".into());
        };
        sessions.remove(&oldest);
    }
    Ok(())
}

fn is_terminal_phase(phase: DelegatedCliOAuthPhase) -> bool {
    matches!(
        phase,
        DelegatedCliOAuthPhase::Completed
            | DelegatedCliOAuthPhase::Cancelled
            | DelegatedCliOAuthPhase::Expired
            | DelegatedCliOAuthPhase::Failed
    )
}

fn opaque_session_id() -> String {
    let mut bytes = [0_u8; SESSION_ID_BYTES];
    OsRng.fill_bytes(&mut bytes);
    let id = URL_SAFE_NO_PAD.encode(bytes);
    bytes.zeroize();
    id
}

fn validate_session_id(session_id: &str) -> Result<(), String> {
    if session_id.len() != 43
        || !session_id
            .bytes()
            .all(|value| value.is_ascii_alphanumeric() || value == b'-' || value == b'_')
    {
        return Err("Invalid official CLI OAuth session ID".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_fixed_reviewed_commands_can_be_launched() {
        assert_eq!(OPENAI.args, ["login", "--device-auth"]);
        assert_eq!(ANTHROPIC.args, ["auth", "login", "--claudeai"]);
        assert_eq!(MOONSHOT.args, ["login"]);
        assert_eq!(
            definition(ProviderId::Openai, MonitorType::Coding)
                .map(|definition| definition.launch_supported),
            Some(true)
        );
        assert_eq!(
            definition(ProviderId::Anthropic, MonitorType::Coding)
                .map(|definition| definition.launch_supported),
            Some(true)
        );
        assert_eq!(
            definition(ProviderId::Moonshot, MonitorType::Coding)
                .map(|definition| definition.launch_supported),
            Some(true)
        );
        assert_eq!(
            definition(ProviderId::Google, MonitorType::Coding)
                .map(|definition| definition.launch_supported),
            Some(false)
        );
        assert_eq!(
            definition(ProviderId::Alibaba, MonitorType::Coding)
                .map(|definition| definition.launch_supported),
            Some(false)
        );
        assert!(definition(ProviderId::Deepseek, MonitorType::Coding).is_none());
        assert!(definition(ProviderId::Openai, MonitorType::Api).is_none());
    }

    #[test]
    fn extracts_only_https_authorization_urls_for_the_selected_provider() {
        let text = "Ignore http://auth.openai.com/device and https://evil.example/openai. Open https://auth.openai.com/codex/device?state=opaque now.";
        let url = extract_allowed_url(ProviderId::Openai, text).unwrap();
        assert_eq!(url.host_str(), Some("auth.openai.com"));
        assert!(extract_allowed_url(
            ProviderId::Anthropic,
            "https://auth.openai.com/codex/device"
        )
        .is_none());
        assert!(
            extract_allowed_url(ProviderId::Openai, "https://openai.com.evil.example/device")
                .is_none()
        );
    }

    #[test]
    fn extracts_presentation_code_without_exposing_cli_output() {
        assert_eq!(
            extract_user_code("Enter this one-time code: ABCD-EFGH"),
            Some("ABCD-EFGH".into())
        );
        assert_eq!(extract_user_code("lower-case-code"), None);
    }

    #[test]
    fn cancellation_is_terminal_and_late_completion_cannot_overwrite_it() {
        let manager = DelegatedCliOAuthManager::default();
        let cancellation = DelegatedCancellation::new();
        let now = Utc::now();
        let id = opaque_session_id();
        manager.sessions.lock().unwrap().insert(
            id.clone(),
            DelegatedCliSession {
                id: id.clone(),
                provider: ProviderId::Openai,
                monitor_type: MonitorType::Coding,
                cli_name: "Mock CLI".into(),
                flow: DelegatedCliOAuthFlow::Device,
                phase: DelegatedCliOAuthPhase::AwaitingAuthorization,
                expires_at: now + Duration::minutes(5),
                browser_opened: false,
                user_code: None,
                candidate_count: None,
                error_category: None,
                cancellation,
            },
        );
        manager.cancel(&id).unwrap();
        manager.complete(&id, 1);
        assert_eq!(
            manager.inspect(&id).unwrap().phase,
            DelegatedCliOAuthPhase::Cancelled
        );
    }

    #[test]
    fn serialized_views_contain_no_process_output_or_authorization_url() {
        let view = DelegatedCliOAuthSessionView {
            session_id: opaque_session_id(),
            provider: ProviderId::Moonshot,
            monitor_type: MonitorType::Coding,
            cli_name: "Kimi CLI".into(),
            flow: DelegatedCliOAuthFlow::Device,
            phase: DelegatedCliOAuthPhase::AwaitingAuthorization,
            expires_at: Utc::now().to_rfc3339(),
            browser_opened: true,
            user_code: Some("ABCD-EFGH".into()),
            candidate_count: None,
            error_category: None,
        };
        let encoded = serde_json::to_string(&view).unwrap();
        assert!(!encoded.contains("authorizationUrl"));
        assert!(!encoded.contains("access_token"));
        assert!(!encoded.contains("device_code"));
        assert!(encoded.contains("ABCD-EFGH"));
    }
}
