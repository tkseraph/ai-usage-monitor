#![cfg_attr(not(unix), allow(dead_code))]

use std::{
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWriteExt},
    process::{Child, ChildStdin, ChildStdout, Command},
    task::JoinHandle,
    time::timeout,
};

const CODEX_APP_SERVER_ARGS: &[&str] = &["-s", "read-only", "-a", "untrusted", "app-server"];
const MAX_AUTH_FILE_BYTES: u64 = 1024 * 1024;
const MAX_RPC_LINE_BYTES: usize = 64 * 1024;
const MAX_STDERR_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RpcReplyKind {
    Result,
    Error,
}

#[derive(Debug, PartialEq, Eq)]
struct CodexAppServerObservation {
    account_reply: Option<RpcReplyKind>,
    rate_limits_reply: Option<RpcReplyKind>,
    failure: Option<CodexAppServerProbeError>,
    auth_file_changed: bool,
    interactive_auth_hint: bool,
}

#[derive(Debug)]
struct CodexAppServerProbeConfig {
    executable: PathBuf,
    codex_home: PathBuf,
    auth_file: PathBuf,
    initialize_timeout: Duration,
    request_timeout: Duration,
}

impl CodexAppServerProbeConfig {
    fn new(executable: PathBuf, codex_home: PathBuf) -> Self {
        let auth_file = codex_home.join("auth.json");
        Self {
            executable,
            codex_home,
            auth_file,
            initialize_timeout: Duration::from_secs(8),
            request_timeout: Duration::from_secs(3),
        }
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
enum CodexAppServerProbeError {
    #[error("Codex app-server probe path is invalid")]
    InvalidPath,
    #[error("Codex app-server probe could not fingerprint the selected auth file")]
    AuthFingerprint,
    #[error("Codex app-server probe could not launch the fixed command")]
    Launch,
    #[error("Codex app-server probe could not write JSON-RPC input")]
    Write,
    #[error("Codex app-server probe returned malformed JSON-RPC data")]
    Malformed,
    #[error("Codex app-server probe output exceeded the safety limit")]
    OutputTooLarge,
    #[error("Codex app-server probe timed out during {0}")]
    Timeout(&'static str),
}

#[derive(Debug, PartialEq, Eq)]
struct FileFingerprint {
    exists: bool,
    size: u64,
    sha256: Option<[u8; 32]>,
}

async fn probe_codex_app_server(
    config: &CodexAppServerProbeConfig,
) -> Result<CodexAppServerObservation, CodexAppServerProbeError> {
    validate_probe_paths(config)?;
    let before = fingerprint_auth_file(&config.auth_file)?;
    let mut process = RpcProcess::spawn(config).await?;

    let probe_result = async {
        let initialize = process
            .request(
                1,
                "initialize",
                json!({
                    "clientInfo": {
                        "name": "ai-usage-monitor-probe",
                        "version": env!("CARGO_PKG_VERSION"),
                    }
                }),
                config.initialize_timeout,
            )
            .await?;
        if initialize != RpcReplyKind::Result {
            return Err(CodexAppServerProbeError::Malformed);
        }
        process.notify("initialized", json!({})).await?;
        let account_reply = process
            .request(2, "account/read", json!({}), config.request_timeout)
            .await?;
        let rate_limits_reply = process
            .request(
                3,
                "account/rateLimits/read",
                json!({}),
                config.request_timeout,
            )
            .await?;
        Ok((account_reply, rate_limits_reply))
    }
    .await;

    let stderr = process.shutdown().await;
    let after = fingerprint_auth_file(&config.auth_file)?;
    let (account_reply, rate_limits_reply, failure) = match probe_result {
        Ok((account, limits)) => (Some(account), Some(limits), None),
        Err(error) => (None, None, Some(error)),
    };

    Ok(CodexAppServerObservation {
        account_reply,
        rate_limits_reply,
        failure,
        auth_file_changed: before != after,
        interactive_auth_hint: contains_interactive_auth_hint(&stderr),
    })
}

fn validate_probe_paths(
    config: &CodexAppServerProbeConfig,
) -> Result<(), CodexAppServerProbeError> {
    let home = config
        .codex_home
        .canonicalize()
        .map_err(|_| CodexAppServerProbeError::InvalidPath)?;
    if !home.is_dir() {
        return Err(CodexAppServerProbeError::InvalidPath);
    }
    let executable = config
        .executable
        .canonicalize()
        .map_err(|_| CodexAppServerProbeError::InvalidPath)?;
    if !executable.is_file() {
        return Err(CodexAppServerProbeError::InvalidPath);
    }
    if config.auth_file.file_name().and_then(|name| name.to_str()) != Some("auth.json") {
        return Err(CodexAppServerProbeError::InvalidPath);
    }
    let auth_parent = config
        .auth_file
        .parent()
        .ok_or(CodexAppServerProbeError::InvalidPath)?
        .canonicalize()
        .map_err(|_| CodexAppServerProbeError::InvalidPath)?;
    if auth_parent != home {
        return Err(CodexAppServerProbeError::InvalidPath);
    }
    Ok(())
}

fn fingerprint_auth_file(path: &Path) -> Result<FileFingerprint, CodexAppServerProbeError> {
    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(FileFingerprint {
                exists: false,
                size: 0,
                sha256: None,
            });
        }
        Err(_) => return Err(CodexAppServerProbeError::AuthFingerprint),
    };
    if !metadata.file_type().is_file() || metadata.len() > MAX_AUTH_FILE_BYTES {
        return Err(CodexAppServerProbeError::AuthFingerprint);
    }
    let bytes = std::fs::read(path).map_err(|_| CodexAppServerProbeError::AuthFingerprint)?;
    let digest: [u8; 32] = Sha256::digest(&bytes).into();
    Ok(FileFingerprint {
        exists: true,
        size: metadata.len(),
        sha256: Some(digest),
    })
}

struct RpcProcess {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: ChildStdout,
    stderr_task: JoinHandle<Vec<u8>>,
}

impl RpcProcess {
    async fn spawn(config: &CodexAppServerProbeConfig) -> Result<Self, CodexAppServerProbeError> {
        let executable = config
            .executable
            .canonicalize()
            .map_err(|_| CodexAppServerProbeError::InvalidPath)?;
        let mut command = Command::new(executable);
        command
            .args(CODEX_APP_SERVER_ARGS)
            .current_dir(&config.codex_home)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .env_clear()
            .env("CODEX_HOME", &config.codex_home)
            .env("HOME", &config.codex_home)
            .env("CI", "1")
            .env("NO_COLOR", "1")
            .env("CLICOLOR", "0");
        for key in [
            "PATH",
            "SYSTEMROOT",
            "WINDIR",
            "COMSPEC",
            "TMP",
            "TEMP",
            "TMPDIR",
            "HTTP_PROXY",
            "HTTPS_PROXY",
            "NO_PROXY",
            "SSL_CERT_FILE",
            "SSL_CERT_DIR",
        ] {
            if let Some(value) = std::env::var_os(key) {
                command.env(key, value);
            }
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.as_std_mut().process_group(0);
            command.env("BROWSER", "/usr/bin/false");
            command.env("GIT_ASKPASS", "/usr/bin/false");
            command.env("SSH_ASKPASS", "/usr/bin/false");
        }

        let mut child = command
            .spawn()
            .map_err(|_| CodexAppServerProbeError::Launch)?;
        let stdin = child.stdin.take().ok_or(CodexAppServerProbeError::Launch)?;
        let stdout = child
            .stdout
            .take()
            .ok_or(CodexAppServerProbeError::Launch)?;
        let stderr = child
            .stderr
            .take()
            .ok_or(CodexAppServerProbeError::Launch)?;
        let stderr_task = tokio::spawn(read_capped_output(stderr, MAX_STDERR_BYTES));
        Ok(Self {
            child,
            stdin: Some(stdin),
            stdout,
            stderr_task,
        })
    }

    async fn notify(
        &mut self,
        method: &str,
        params: Value,
    ) -> Result<(), CodexAppServerProbeError> {
        self.write_message(json!({ "method": method, "params": params }))
            .await
    }

    async fn request(
        &mut self,
        id: u64,
        method: &'static str,
        params: Value,
        wait: Duration,
    ) -> Result<RpcReplyKind, CodexAppServerProbeError> {
        self.write_message(json!({ "id": id, "method": method, "params": params }))
            .await?;
        timeout(wait, self.read_reply(id))
            .await
            .map_err(|_| CodexAppServerProbeError::Timeout(method))?
    }

    async fn write_message(&mut self, value: Value) -> Result<(), CodexAppServerProbeError> {
        let mut bytes = serde_json::to_vec(&value).map_err(|_| CodexAppServerProbeError::Write)?;
        bytes.push(b'\n');
        let stdin = self.stdin.as_mut().ok_or(CodexAppServerProbeError::Write)?;
        stdin
            .write_all(&bytes)
            .await
            .map_err(|_| CodexAppServerProbeError::Write)?;
        stdin
            .flush()
            .await
            .map_err(|_| CodexAppServerProbeError::Write)
    }

    async fn read_reply(&mut self, id: u64) -> Result<RpcReplyKind, CodexAppServerProbeError> {
        loop {
            let line = read_capped_line(&mut self.stdout, MAX_RPC_LINE_BYTES).await?;
            let value: Value =
                serde_json::from_slice(&line).map_err(|_| CodexAppServerProbeError::Malformed)?;
            if value.get("id").is_none() {
                continue;
            }
            if value.get("id").and_then(Value::as_u64) != Some(id) {
                continue;
            }
            if value.get("result").is_some() {
                return Ok(RpcReplyKind::Result);
            }
            if value.get("error").is_some() {
                return Ok(RpcReplyKind::Error);
            }
            return Err(CodexAppServerProbeError::Malformed);
        }
    }

    async fn shutdown(mut self) -> Vec<u8> {
        self.stdin.take();
        if timeout(Duration::from_millis(500), self.child.wait())
            .await
            .is_err()
        {
            terminate_process_tree(&mut self.child).await;
        }
        timeout(Duration::from_millis(500), self.stderr_task)
            .await
            .ok()
            .and_then(Result::ok)
            .unwrap_or_default()
    }
}

async fn read_capped_line<R: AsyncRead + Unpin>(
    reader: &mut R,
    maximum: usize,
) -> Result<Vec<u8>, CodexAppServerProbeError> {
    let mut line = Vec::with_capacity(1024);
    let mut byte = [0_u8; 1];
    loop {
        let read = reader
            .read(&mut byte)
            .await
            .map_err(|_| CodexAppServerProbeError::Malformed)?;
        if read == 0 {
            return Err(CodexAppServerProbeError::Malformed);
        }
        if byte[0] == b'\n' {
            return Ok(line);
        }
        if line.len() >= maximum {
            return Err(CodexAppServerProbeError::OutputTooLarge);
        }
        line.push(byte[0]);
    }
}

async fn read_capped_output<R: AsyncRead + Unpin>(mut reader: R, maximum: usize) -> Vec<u8> {
    let mut output = Vec::with_capacity(1024);
    let mut chunk = [0_u8; 1024];
    while let Ok(read) = reader.read(&mut chunk).await {
        if read == 0 {
            break;
        }
        let remaining = maximum.saturating_sub(output.len());
        if remaining == 0 {
            break;
        }
        output.extend_from_slice(&chunk[..read.min(remaining)]);
    }
    output
}

fn contains_interactive_auth_hint(output: &[u8]) -> bool {
    let text = String::from_utf8_lossy(output).to_ascii_lowercase();
    [
        "open this url",
        "open a browser",
        "visit this url",
        "verification_uri",
        "device code",
        "sign in to continue",
        "log in to continue",
    ]
    .iter()
    .any(|needle| text.contains(needle))
}

async fn terminate_process_tree(child: &mut Child) {
    #[cfg(unix)]
    if let Some(process_id) = child.id() {
        if let Ok(process_group) = i32::try_from(process_id) {
            unsafe {
                libc::kill(-process_group, libc::SIGTERM);
            }
            if timeout(Duration::from_secs(1), child.wait()).await.is_ok() {
                return;
            }
            unsafe {
                libc::kill(-process_group, libc::SIGKILL);
            }
            let _ = child.wait().await;
            return;
        }
    }
    let _ = child.kill().await;
}

#[cfg(test)]
mod tests {
    use std::fs;
    #[cfg(unix)]
    use std::time::Instant;

    use super::*;

    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;

    fn temp_dir(label: &str) -> PathBuf {
        let path =
            std::env::temp_dir().join(format!("ai-usage-monitor-{label}-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&path).unwrap();
        path
    }

    #[cfg(unix)]
    fn write_stub(home: &Path, body: &str) -> PathBuf {
        let path = home.join("codex-stub");
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        let mut permissions = fs::metadata(&path).unwrap().permissions();
        permissions.set_mode(0o700);
        fs::set_permissions(&path, permissions).unwrap();
        path
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn fixed_rpc_sequence_keeps_selected_auth_file_unchanged() {
        let home = temp_dir("codex-rpc-sequence");
        let auth = home.join("auth.json");
        let log = home.join("methods.log");
        fs::write(&auth, r#"{"tokens":{"access_token":"fixture"}}"#).unwrap();
        let executable = write_stub(
            &home,
            &format!(
                r#"
while IFS= read -r line; do
  printf '%s\n' "$line" >> '{}'
  case "$line" in
    *'"method":"initialize"'*) printf '%s\n' '{{"id":1,"result":{{}}}}' ;;
    *'"method":"initialized"'*) ;;
    *'"method":"account/read"'*) printf '%s\n' '{{"id":2,"result":{{"account":null}}}}' ;;
    *'"method":"account/rateLimits/read"'*) printf '%s\n' '{{"id":3,"error":{{"message":"not logged in"}}}}' ;;
  esac
done
"#,
                log.display()
            ),
        );
        let observation =
            probe_codex_app_server(&CodexAppServerProbeConfig::new(executable, home.clone()))
                .await
                .unwrap();

        assert_eq!(observation.account_reply, Some(RpcReplyKind::Result));
        assert_eq!(observation.rate_limits_reply, Some(RpcReplyKind::Error));
        assert_eq!(observation.failure, None);
        assert!(!observation.auth_file_changed);
        assert!(!observation.interactive_auth_hint);
        let calls = fs::read_to_string(log).unwrap();
        for method in [
            "initialize",
            "initialized",
            "account/read",
            "account/rateLimits/read",
        ] {
            assert!(calls.contains(method));
        }
        let _ = fs::remove_dir_all(home);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn probe_reports_cli_owned_auth_file_mutation() {
        let home = temp_dir("codex-rpc-mutation");
        fs::write(home.join("auth.json"), r#"{"fixture":true}"#).unwrap();
        let executable = write_stub(
            &home,
            r#"
while IFS= read -r line; do
  case "$line" in
    *'"method":"initialize"'*)
      printf '%s' '{"changed":true}' > "$CODEX_HOME/auth.json"
      printf '%s\n' '{"id":1,"result":{}}'
      ;;
    *'"method":"initialized"'*) ;;
    *'"method":"account/read"'*) printf '%s\n' '{"id":2,"result":{}}' ;;
    *'"method":"account/rateLimits/read"'*) printf '%s\n' '{"id":3,"result":{}}' ;;
  esac
done
"#,
        );
        let observation =
            probe_codex_app_server(&CodexAppServerProbeConfig::new(executable, home.clone()))
                .await
                .unwrap();
        assert!(observation.auth_file_changed);
        let _ = fs::remove_dir_all(home);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn probe_reports_interactive_login_output_without_exposing_it() {
        let home = temp_dir("codex-rpc-login-hint");
        let executable = write_stub(
            &home,
            r#"
printf '%s\n' 'Open this URL in a browser to sign in to continue' >&2
while IFS= read -r line; do
  case "$line" in
    *'"method":"initialize"'*) printf '%s\n' '{"id":1,"result":{}}' ;;
    *'"method":"initialized"'*) ;;
    *'"method":"account/read"'*) printf '%s\n' '{"id":2,"error":{"message":"auth"}}' ;;
    *'"method":"account/rateLimits/read"'*) printf '%s\n' '{"id":3,"error":{"message":"auth"}}' ;;
  esac
done
"#,
        );
        let observation =
            probe_codex_app_server(&CodexAppServerProbeConfig::new(executable, home.clone()))
                .await
                .unwrap();
        assert!(observation.interactive_auth_hint);
        let _ = fs::remove_dir_all(home);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn hung_rpc_is_terminated_within_the_request_budget() {
        let home = temp_dir("codex-rpc-timeout");
        let executable = write_stub(
            &home,
            r#"
while IFS= read -r line; do
  case "$line" in
    *'"method":"initialize"'*) printf '%s\n' '{"id":1,"result":{}}' ;;
    *'"method":"initialized"'*) ;;
    *'"method":"account/read"'*) sleep 30 ;;
  esac
done
"#,
        );
        let mut config = CodexAppServerProbeConfig::new(executable, home.clone());
        config.request_timeout = Duration::from_millis(150);
        let started = Instant::now();
        let observation = probe_codex_app_server(&config).await.unwrap();
        assert_eq!(
            observation.failure,
            Some(CodexAppServerProbeError::Timeout("account/read"))
        );
        assert!(started.elapsed() < Duration::from_secs(3));
        let _ = fs::remove_dir_all(home);
    }

    #[tokio::test]
    async fn rpc_line_reader_rejects_oversized_output_before_newline() {
        let (mut writer, mut reader) = tokio::io::duplex(MAX_RPC_LINE_BYTES * 2);
        let write = tokio::spawn(async move {
            writer
                .write_all(&vec![b'x'; MAX_RPC_LINE_BYTES + 1])
                .await
                .unwrap();
        });
        let error = read_capped_line(&mut reader, MAX_RPC_LINE_BYTES)
            .await
            .unwrap_err();
        assert!(matches!(error, CodexAppServerProbeError::OutputTooLarge));
        write.await.unwrap();
    }

    /// Opt-in live probe. It always uses a fresh empty CODEX_HOME, blocks common
    /// browser launch helpers, and never reads the user's real Codex auth file.
    #[cfg(unix)]
    #[tokio::test]
    #[ignore = "requires CODEX_APP_SERVER_PATH and explicit local execution"]
    async fn live_codex_app_server_with_empty_temporary_home_is_non_interactive() {
        let executable = PathBuf::from(std::env::var_os("CODEX_APP_SERVER_PATH").unwrap());
        let home = temp_dir("codex-rpc-live-empty-home");
        let observation =
            probe_codex_app_server(&CodexAppServerProbeConfig::new(executable, home.clone()))
                .await
                .unwrap();
        assert!(!observation.auth_file_changed);
        assert!(!observation.interactive_auth_hint);
        eprintln!(
            "Codex app-server empty-home probe: failure={:?}, account={:?}, rate_limits={:?}",
            observation.failure, observation.account_reply, observation.rate_limits_reply
        );
        let _ = fs::remove_dir_all(home);
    }
}
