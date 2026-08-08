use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::{
    models::{
        ConnectionMethod, ConnectionRecord, ConnectionStatus, CredentialCandidate, ProviderId,
    },
    oauth::OAuthTokenBundle,
};

const KEYRING_SERVICE: &str = "com.ai-usage-monitor.credentials";
const MAX_CREDENTIAL_FILE_BYTES: u64 = 1_048_576;
const CLIPROXYAPI_AUTH_DIR: &str = "~/.cli-proxy-api";

#[derive(Zeroize, ZeroizeOnDrop)]
pub struct ResolvedCredential {
    #[zeroize(skip)]
    pub kind: String,
    pub secret: String,
}

#[derive(Debug, Deserialize, Serialize, Zeroize, ZeroizeOnDrop)]
struct CliProxyApiCodexFields {
    access_token: String,
    account_id: Option<String>,
    email: Option<String>,
}

#[derive(Clone, Default)]
pub struct CredentialStore;

impl CredentialStore {
    pub fn save_manual(&self, key: &str, secret: &str) -> Result<(), String> {
        if secret.trim().len() < 6 {
            return Err("Credential value is too short".into());
        }
        let entry = keyring::Entry::new(KEYRING_SERVICE, key)
            .map_err(|_| "Could not access the system credential store".to_string())?;
        entry
            .set_password(secret)
            .map_err(|_| "Could not save the credential in the system credential store".to_string())
    }

    pub fn delete_manual(&self, key: &str) -> Result<(), String> {
        let entry = keyring::Entry::new(KEYRING_SERVICE, key)
            .map_err(|_| "Could not access the system credential store".to_string())?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err(
                "Could not delete the app-owned credential from the system credential store".into(),
            ),
        }
    }

    pub fn load_app_owned(
        &self,
        key: &str,
        kind: &str,
    ) -> Result<Option<ResolvedCredential>, String> {
        let entry = keyring::Entry::new(KEYRING_SERVICE, key)
            .map_err(|_| "Could not access the system credential store".to_string())?;
        match entry.get_password() {
            Ok(secret) => Ok(Some(ResolvedCredential {
                kind: kind.to_string(),
                secret,
            })),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err("Could not read the credential from the system credential store".into()),
        }
    }

    pub fn save_oauth_bundle(&self, key: &str, bundle: &OAuthTokenBundle) -> Result<(), String> {
        let encoded = bundle.encode()?;
        self.save_manual(key, &encoded)
    }

    #[allow(dead_code)]
    pub fn load_oauth_bundle(&self, key: &str) -> Result<Option<OAuthTokenBundle>, String> {
        self.load_app_owned(key, "oauth_token_bundle_v1")?
            .map(|resolved| OAuthTokenBundle::decode(&resolved.secret))
            .transpose()
    }

    pub fn resolve(&self, record: &ConnectionRecord) -> Result<ResolvedCredential, String> {
        if record.connection.status != ConnectionStatus::Active {
            return Err("The authorization connection requires reauthorization".into());
        }
        match record.connection.method {
            ConnectionMethod::Manual | ConnectionMethod::OauthApp => {
                let key = record
                    .credential_store_key
                    .as_deref()
                    .ok_or_else(|| "The secure credential reference is missing".to_string())?;
                self.load_app_owned(key, &record.connection.credential_kind)?
                    .ok_or_else(|| {
                        "The credential is no longer present in the system credential store"
                            .to_string()
                    })
            }
            ConnectionMethod::DetectedCli | ConnectionMethod::OauthCli => {
                let reference = record
                    .credential_path
                    .as_deref()
                    .ok_or_else(|| "The detected credential reference is missing".to_string())?;
                if !is_allowed_reference(record.connection.provider, reference) {
                    return Err(
                        "The detected credential path is not an approved provider location".into(),
                    );
                }
                if let Some(variable) = reference.strip_prefix("env://") {
                    let secret = std::env::var(variable).map_err(|_| {
                        format!("Environment variable {variable} is no longer available")
                    })?;
                    return Ok(ResolvedCredential {
                        kind: record.connection.credential_kind.clone(),
                        secret,
                    });
                }
                let path = expand_home(reference)?;
                ensure_reference_stays_in_home(&path)?;
                let file = open_cli_credential_file(&path)?;
                // Re-validate containment against the opened descriptor, not the path string, so a
                // symlink planted between the check above and the open cannot redirect the read
                // outside the approved home directory.
                ensure_open_file_stays_in_home(&file)?;
                let mut secret = read_cli_credential_file(file)?;
                if record.connection.credential_kind == "cliproxyapi_codex_oauth" {
                    let selected = select_cliproxyapi_codex_fields(&secret);
                    secret.zeroize();
                    return Ok(ResolvedCredential {
                        kind: record.connection.credential_kind.clone(),
                        secret: selected?,
                    });
                }
                Ok(ResolvedCredential {
                    kind: record.connection.credential_kind.clone(),
                    secret,
                })
            }
            ConnectionMethod::Reauthorize => Err("Unsupported credential mode".into()),
        }
    }
}

pub fn detect_credentials(provider: ProviderId) -> Vec<CredentialCandidate> {
    let mut candidates = Vec::new();
    for &(id, label, path, kind) in file_candidates(provider) {
        if expand_home(path)
            .map(|candidate| supported_credential_file(&candidate))
            .unwrap_or(false)
        {
            candidates.push(CredentialCandidate {
                id: id.into(),
                label: label.into(),
                path: path.into(),
                kind: kind.into(),
                provider,
                oauth_eligible: true,
            });
        }
    }
    candidates.extend(detect_cliproxyapi_codex_credentials(provider));
    for variable in environment_candidates(provider) {
        if std::env::var(variable)
            .map(|value| !value.trim().is_empty())
            .unwrap_or(false)
        {
            candidates.push(CredentialCandidate {
                id: format!(
                    "{}-env-{}",
                    provider.as_str(),
                    variable.to_ascii_lowercase()
                ),
                label: format!("Environment variable {variable}"),
                path: format!("env://{variable}"),
                kind: "env_api_key".into(),
                provider,
                oauth_eligible: false,
            });
        }
    }
    candidates
}

pub fn is_allowed_reference(provider: ProviderId, reference: &str) -> bool {
    file_candidates(provider)
        .iter()
        .any(|(_, _, path, _)| *path == reference)
        || is_allowed_cliproxyapi_codex_reference(provider, reference)
        || reference
            .strip_prefix("env://")
            .map(|variable| environment_candidates(provider).contains(&variable))
            .unwrap_or(false)
}

fn detect_cliproxyapi_codex_credentials(provider: ProviderId) -> Vec<CredentialCandidate> {
    let Ok(directory) = expand_home(CLIPROXYAPI_AUTH_DIR) else {
        return Vec::new();
    };
    detect_cliproxyapi_codex_credentials_in(provider, &directory, CLIPROXYAPI_AUTH_DIR)
}

fn detect_cliproxyapi_codex_credentials_in(
    provider: ProviderId,
    directory: &Path,
    reference_root: &str,
) -> Vec<CredentialCandidate> {
    if provider != ProviderId::Openai {
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir(directory) else {
        return Vec::new();
    };

    let mut candidates = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let file_name = entry.file_name().into_string().ok()?;
            if !is_cliproxyapi_codex_filename(&file_name)
                || !supported_credential_file(&entry.path())
            {
                return None;
            }
            let account_label = file_name
                .strip_prefix("codex-")
                .and_then(|name| name.strip_suffix(".json"))
                .unwrap_or(&file_name);
            Some(CredentialCandidate {
                id: format!("openai-cliproxyapi-{file_name}"),
                label: format!("CLIProxyAPI · {account_label}"),
                path: format!("{reference_root}/{file_name}"),
                kind: "cliproxyapi_codex_oauth".into(),
                provider,
                // This is a read-only credential source created by a separate local tool. It is
                // intentionally not eligible for the "OAuth through official CLI" workflow.
                oauth_eligible: false,
            })
        })
        .collect::<Vec<_>>();
    candidates.sort_by(|left, right| left.label.cmp(&right.label));
    candidates
}

fn select_cliproxyapi_codex_fields(secret: &str) -> Result<String, String> {
    let mut selected = serde_json::from_str::<CliProxyApiCodexFields>(secret)
        .map_err(|_| "The selected CLIProxyAPI Codex file is unreadable".to_string())?;
    if selected.access_token.trim().is_empty() {
        return Err("The selected CLIProxyAPI Codex file has no access token".into());
    }
    selected.account_id = selected
        .account_id
        .take()
        .filter(|value| !value.trim().is_empty());
    selected.email = selected
        .email
        .take()
        .filter(|value| !value.trim().is_empty());
    serde_json::to_string(&selected)
        .map_err(|_| "Could not prepare the selected CLIProxyAPI Codex credential".to_string())
}

fn is_allowed_cliproxyapi_codex_reference(provider: ProviderId, reference: &str) -> bool {
    if provider != ProviderId::Openai {
        return false;
    }
    let Some(file_name) = reference.strip_prefix("~/.cli-proxy-api/") else {
        return false;
    };
    !file_name.contains('/')
        && !file_name.contains('\\')
        && is_cliproxyapi_codex_filename(file_name)
}

fn is_cliproxyapi_codex_filename(file_name: &str) -> bool {
    let normalized = file_name.to_ascii_lowercase();
    normalized.starts_with("codex-")
        && normalized.ends_with(".json")
        && normalized.len() > "codex-.json".len()
}

fn file_candidates(
    provider: ProviderId,
) -> &'static [(&'static str, &'static str, &'static str, &'static str)] {
    match provider {
        ProviderId::Openai => &[(
            "openai-codex-cli",
            "Codex CLI",
            "~/.codex/auth.json",
            "codex_cli",
        )],
        ProviderId::Anthropic => &[(
            "anthropic-claude-code",
            "Claude Code",
            "~/.claude/.credentials.json",
            "claude_cli",
        )],
        ProviderId::Google => &[(
            "google-gemini-cli",
            "Gemini CLI",
            "~/.gemini/oauth_creds.json",
            "gemini_cli",
        )],
        ProviderId::Alibaba => &[(
            "alibaba-qwen-code",
            "Qwen Code",
            "~/.qwen/oauth_creds.json",
            "qwen_cli",
        )],
        ProviderId::Moonshot => &[(
            "moonshot-kimi-cli",
            "Kimi CLI",
            "~/.kimi/credentials/kimi-code.json",
            "kimi_cli",
        )],
        ProviderId::Zhipu | ProviderId::Deepseek => &[],
    }
}

fn environment_candidates(provider: ProviderId) -> &'static [&'static str] {
    match provider {
        ProviderId::Openai => &["OPENAI_ADMIN_KEY", "OPENAI_API_KEY"],
        ProviderId::Anthropic => &["ANTHROPIC_ADMIN_KEY", "ANTHROPIC_API_KEY"],
        ProviderId::Google => &["GEMINI_API_KEY", "GOOGLE_API_KEY"],
        ProviderId::Alibaba => &["DASHSCOPE_API_KEY"],
        ProviderId::Zhipu => &["GLM_API_KEY", "ZAI_API_KEY", "ZHIPUAI_API_KEY"],
        ProviderId::Moonshot => &["MOONSHOT_API_KEY", "KIMI_API_KEY"],
        ProviderId::Deepseek => &["DEEPSEEK_API_KEY"],
    }
}

fn ensure_reference_stays_in_home(path: &Path) -> Result<(), String> {
    if !path.is_absolute() {
        return Err("Credential paths must resolve to an absolute location".into());
    }
    let home = dirs::home_dir()
        .ok_or_else(|| "Home directory is unavailable".to_string())?
        .canonicalize()
        .map_err(|_| "Could not validate the home directory".to_string())?;
    let canonical = path
        .canonicalize()
        .map_err(|_| "The referenced CLI credential file is no longer available".to_string())?;
    if !canonical.starts_with(&home) {
        return Err(
            "The referenced CLI credential resolved outside the approved home directory".into(),
        );
    }
    Ok(())
}

fn open_cli_credential_file(path: &Path) -> Result<fs::File, String> {
    if !path.is_absolute() {
        return Err("Credential paths must resolve to an absolute location".into());
    }
    let link_metadata = fs::symlink_metadata(path)
        .map_err(|_| "The referenced CLI credential file is no longer available".to_string())?;
    if metadata_is_symlink_or_reparse(&link_metadata) {
        return Err("The referenced CLI credential file must not be a symbolic link".into());
    }

    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }

    options
        .open(path)
        .map_err(|_| "Could not safely open the referenced CLI credential file".to_string())
}

fn read_cli_credential_file(file: fs::File) -> Result<String, String> {
    let metadata = file
        .metadata()
        .map_err(|_| "Could not validate the referenced CLI credential file".to_string())?;
    if metadata_is_symlink_or_reparse(&metadata) || !metadata.is_file() {
        return Err("The referenced CLI credential file is not a supported regular file".into());
    }
    if metadata.len() > MAX_CREDENTIAL_FILE_BYTES {
        return Err("The referenced CLI credential file exceeds the 1 MiB limit".into());
    }

    let mut secret = String::new();
    let mut limited = file.take(MAX_CREDENTIAL_FILE_BYTES + 1);
    if limited.read_to_string(&mut secret).is_err() {
        secret.zeroize();
        return Err("Could not read the referenced CLI credential file".into());
    }
    if secret.len() as u64 > MAX_CREDENTIAL_FILE_BYTES {
        secret.zeroize();
        return Err("The referenced CLI credential file exceeds the 1 MiB limit".into());
    }
    Ok(secret)
}

// Resolves the real path of an already-open file descriptor, immune to the path string being
// renamed or symlink-swapped after opening. Used to confirm the credential we are about to read
// still lives inside the approved home directory. Only implemented where the OS gives a clean
// fd-to-path lookup; elsewhere the path-based pre-check in `ensure_reference_stays_in_home`
// remains the containment guard.
#[cfg(target_os = "linux")]
fn opened_file_path(file: &fs::File) -> Result<PathBuf, String> {
    use std::os::unix::io::AsRawFd;
    fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd()))
        .map_err(|_| "Could not resolve the opened credential file location".to_string())
}

#[cfg(target_os = "macos")]
fn opened_file_path(file: &fs::File) -> Result<PathBuf, String> {
    use std::os::unix::io::AsRawFd;
    let mut buffer = vec![0_i8; libc::PATH_MAX as usize];
    let result = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETPATH, buffer.as_mut_ptr()) };
    if result != 0 {
        return Err("Could not resolve the opened credential file location".to_string());
    }
    let bytes = unsafe {
        std::ffi::CStr::from_ptr(buffer.as_ptr())
            .to_bytes()
            .to_vec()
    };
    let os_string: std::ffi::OsString = std::os::unix::ffi::OsStringExt::from_vec(bytes);
    Ok(PathBuf::from(os_string))
}

// Windows resolves the real path of an already-open handle via
// GetFinalPathNameByHandleW, which is immune to the path string being renamed
// or symlink-swapped after opening. This closes the containment gap left by the
// path-based pre-check alone.
#[cfg(target_os = "windows")]
fn opened_file_path(file: &fs::File) -> Result<PathBuf, String> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFinalPathNameByHandleW, FILE_NAME_NORMALIZED, VOLUME_NAME_DOS,
    };

    let handle = file.as_raw_handle() as windows_sys::Win32::Foundation::HANDLE;
    // Grow the buffer until the path fits. GetFinalPathNameByHandleW returns the
    // required length when the buffer is too small, or the written length on success.
    let mut capacity: u32 = 260; // MAX_PATH
    loop {
        let mut buffer = vec![0_u16; capacity as usize];
        let written = unsafe {
            GetFinalPathNameByHandleW(
                handle,
                buffer.as_mut_ptr(),
                capacity,
                VOLUME_NAME_DOS | FILE_NAME_NORMALIZED,
            )
        };
        if written == 0 {
            return Err("Could not resolve the opened credential file location".to_string());
        }
        if written >= capacity {
            capacity = written + 1;
            continue;
        }
        buffer.truncate(written as usize);
        let raw = String::from_utf16_lossy(&buffer);
        // Strip the \\?\ extended-length prefix so the result canonicalizes and
        // compares cleanly against the home directory.
        let stripped = raw
            .strip_prefix("\\\\?\\UNC\\")
            .map(|rest| format!("\\\\{rest}"))
            .or_else(|| raw.strip_prefix("\\\\?\\").map(str::to_owned))
            .unwrap_or(raw);
        return Ok(PathBuf::from(stripped));
    }
}

fn ensure_open_file_stays_in_home(file: &fs::File) -> Result<(), String> {
    ensure_open_file_stays_in_home_inner(file)
}

#[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
fn ensure_open_file_stays_in_home_inner(file: &fs::File) -> Result<(), String> {
    let home = dirs::home_dir()
        .ok_or_else(|| "Home directory is unavailable".to_string())?
        .canonicalize()
        .map_err(|_| "Could not validate the home directory".to_string())?;
    let real = opened_file_path(file)?
        .canonicalize()
        .map_err(|_| "The opened credential file is no longer available".to_string())?;
    if !real.starts_with(&home) {
        return Err(
            "The referenced CLI credential resolved outside the approved home directory".into(),
        );
    }
    Ok(())
}

// Other platforms fall back to the reparse-point flags on open plus the
// path-based containment pre-check; there is no clean fd-to-path lookup here.
#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
fn ensure_open_file_stays_in_home_inner(_file: &fs::File) -> Result<(), String> {
    Ok(())
}

fn metadata_is_symlink_or_reparse(metadata: &fs::Metadata) -> bool {
    if metadata.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;
        return metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0;
    }
    #[cfg(not(windows))]
    {
        false
    }
}

fn supported_credential_file(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|metadata| {
            !metadata_is_symlink_or_reparse(&metadata)
                && metadata.is_file()
                && metadata.len() <= MAX_CREDENTIAL_FILE_BYTES
        })
        .unwrap_or(false)
}

fn expand_home(path: &str) -> Result<PathBuf, String> {
    if path == "~" {
        return dirs::home_dir().ok_or_else(|| "Home directory is unavailable".to_string());
    }
    if let Some(rest) = path.strip_prefix("~/") {
        return dirs::home_dir()
            .map(|home| home.join(rest))
            .ok_or_else(|| "Home directory is unavailable".to_string());
    }
    let path = Path::new(path);
    if path.is_absolute() {
        Ok(path.to_path_buf())
    } else {
        Err("Credential paths must use an approved home-directory location".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn credential_test_root() -> PathBuf {
        let root = std::env::temp_dir().join(format!("usage-credential-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn read_test_file(path: &Path) -> Result<String, String> {
        open_cli_credential_file(path).and_then(read_cli_credential_file)
    }

    #[test]
    fn accepts_small_regular_credential_files() {
        let root = credential_test_root();
        let path = root.join("auth.json");
        std::fs::write(&path, "{}").unwrap();
        assert!(supported_credential_file(&path));
        assert_eq!(read_test_file(&path).unwrap(), "{}");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn rereads_rotated_cli_credentials_instead_of_caching_them() {
        let root = credential_test_root();
        let path = root.join("auth.json");
        std::fs::write(&path, r#"{"access_token":"first-token"}"#).unwrap();
        let mut first = read_test_file(&path).unwrap();
        assert!(first.contains("first-token"));
        first.zeroize();

        std::fs::write(&path, r#"{"access_token":"rotated-token"}"#).unwrap();
        let mut rotated = read_test_file(&path).unwrap();
        assert!(rotated.contains("rotated-token"));
        assert!(!rotated.contains("first-token"));
        rotated.zeroize();
        let _ = std::fs::remove_dir_all(root);
    }

    #[cfg(unix)]
    #[test]
    fn accepts_safe_atomic_cli_file_replacement() {
        let root = credential_test_root();
        let path = root.join("auth.json");
        let replacement = root.join("auth.next.json");
        std::fs::write(&path, r#"{"access_token":"old-token"}"#).unwrap();
        std::fs::write(&replacement, r#"{"access_token":"new-token"}"#).unwrap();
        std::fs::rename(&replacement, &path).unwrap();

        let mut secret = read_test_file(&path).unwrap();
        assert!(secret.contains("new-token"));
        assert!(!secret.contains("old-token"));
        secret.zeroize();
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn reports_cli_credential_deletion_after_a_previous_read() {
        let root = credential_test_root();
        let path = root.join("auth.json");
        std::fs::write(&path, r#"{"access_token":"temporary-token"}"#).unwrap();
        let mut secret = read_test_file(&path).unwrap();
        secret.zeroize();
        std::fs::remove_file(&path).unwrap();

        let error = read_test_file(&path).unwrap_err();
        assert!(error.contains("no longer available"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn rejects_cli_credential_files_over_one_mibibyte() {
        let root = credential_test_root();
        let path = root.join("auth.json");
        let file = std::fs::File::create(&path).unwrap();
        file.set_len(MAX_CREDENTIAL_FILE_BYTES + 1).unwrap();

        let error = read_test_file(&path).unwrap_err();
        assert!(error.contains("1 MiB"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn detects_cliproxyapi_codex_files_as_read_only_local_candidates() {
        let root = credential_test_root();
        std::fs::write(
            root.join("codex-a1b2c3d4-user@example.com-plus.json"),
            r#"{"type":"codex","access_token":"must-not-be-read-during-detection"}"#,
        )
        .unwrap();
        std::fs::write(root.join("claude-user@example.com.json"), "{}").unwrap();
        std::fs::create_dir(root.join("codex-not-a-file.json")).unwrap();

        let candidates =
            detect_cliproxyapi_codex_credentials_in(ProviderId::Openai, &root, "~/.cli-proxy-api");
        assert_eq!(candidates.len(), 1);
        assert_eq!(
            candidates[0].path,
            "~/.cli-proxy-api/codex-a1b2c3d4-user@example.com-plus.json"
        );
        assert_eq!(candidates[0].kind, "cliproxyapi_codex_oauth");
        assert!(!candidates[0].oauth_eligible);
        assert!(candidates[0].label.starts_with("CLIProxyAPI · "));
        assert!(detect_cliproxyapi_codex_credentials_in(
            ProviderId::Anthropic,
            &root,
            "~/.cli-proxy-api"
        )
        .is_empty());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn keeps_only_codex_request_fields_from_a_selected_cliproxyapi_file() {
        let mut selected = select_cliproxyapi_codex_fields(
            r#"{
                "type":"codex",
                "access_token":"access-secret",
                "refresh_token":"refresh-must-not-reach-adapter",
                "id_token":"identity-must-not-reach-adapter",
                "account_id":"account-123",
                "email":"user@example.com",
                "expired":"2099-01-01T00:00:00Z"
            }"#,
        )
        .unwrap();
        assert!(selected.contains("access-secret"));
        assert!(selected.contains("account-123"));
        assert!(selected.contains("user@example.com"));
        assert!(!selected.contains("refresh"));
        assert!(!selected.contains("identity-must"));
        assert!(!selected.contains("expired"));
        selected.zeroize();
    }

    #[test]
    fn rejects_selected_cliproxyapi_files_without_an_access_token() {
        assert!(select_cliproxyapi_codex_fields(
            r#"{"type":"codex","refresh_token":"refresh-only"}"#
        )
        .is_err());
    }

    #[test]
    fn allows_only_single_file_cliproxyapi_codex_references() {
        assert!(is_allowed_reference(
            ProviderId::Openai,
            "~/.cli-proxy-api/codex-a1b2c3d4-user@example.com-plus.json"
        ));
        assert!(!is_allowed_reference(
            ProviderId::Openai,
            "~/.cli-proxy-api/../.codex/auth.json"
        ));
        assert!(!is_allowed_reference(
            ProviderId::Openai,
            "~/.cli-proxy-api/claude-user@example.com.json"
        ));
        assert!(!is_allowed_reference(
            ProviderId::Anthropic,
            "~/.cli-proxy-api/codex-a1b2c3d4-user@example.com-plus.json"
        ));
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlinked_cliproxyapi_candidates() {
        use std::os::unix::fs::symlink;

        let root = credential_test_root();
        let target = root.join("target.json");
        let link = root.join("codex-linked-account.json");
        std::fs::write(&target, r#"{"type":"codex"}"#).unwrap();
        symlink(&target, &link).unwrap();
        assert!(detect_cliproxyapi_codex_credentials_in(
            ProviderId::Openai,
            &root,
            "~/.cli-proxy-api"
        )
        .is_empty());
        let _ = std::fs::remove_dir_all(root);
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlinked_and_substituted_credential_files() {
        use std::os::unix::fs::symlink;

        let root = credential_test_root();
        let target = root.join("target.json");
        let link = root.join("auth.json");
        std::fs::write(&target, "secret").unwrap();
        symlink(&target, &link).unwrap();
        assert!(!supported_credential_file(&link));
        assert!(read_test_file(&link).unwrap_err().contains("symbolic link"));

        std::fs::remove_file(&link).unwrap();
        std::fs::write(&link, "regular-secret").unwrap();
        let mut regular = read_test_file(&link).unwrap();
        regular.zeroize();
        std::fs::remove_file(&link).unwrap();
        symlink(&target, &link).unwrap();
        assert!(read_test_file(&link).is_err());
        let _ = std::fs::remove_dir_all(root);
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[test]
    fn opened_file_check_rejects_files_outside_home() {
        // Temp dirs live outside the user home, so an opened fd there must fail containment even
        // though the file itself is a perfectly regular, non-symlink credential file.
        let root = credential_test_root();
        let path = root.join("auth.json");
        std::fs::write(&path, "{}").unwrap();
        let file = open_cli_credential_file(&path).unwrap();
        let error = ensure_open_file_stays_in_home(&file).unwrap_err();
        assert!(error.contains("outside the approved home directory"));
        drop(file);
        let _ = std::fs::remove_dir_all(root);
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[test]
    fn opened_file_check_accepts_files_inside_home() {
        let home = dirs::home_dir().unwrap();
        let root = home.join(format!(".usage-monitor-fd-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("auth.json");
        std::fs::write(&path, "{}").unwrap();
        let file = open_cli_credential_file(&path).unwrap();
        ensure_open_file_stays_in_home(&file).unwrap();
        drop(file);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn reading_a_cli_credential_never_modifies_the_file() {
        let root = credential_test_root();
        let path = root.join("auth.json");
        let contents = r#"{"access_token":"token","refresh_token":"keep-me"}"#;
        std::fs::write(&path, contents).unwrap();
        let before_meta = std::fs::metadata(&path).unwrap();
        let before_mtime = before_meta.modified().unwrap();
        let before_len = before_meta.len();

        let mut read_back = read_test_file(&path).unwrap();
        assert_eq!(read_back, contents);
        read_back.zeroize();

        let after_meta = std::fs::metadata(&path).unwrap();
        assert_eq!(after_meta.len(), before_len);
        assert_eq!(after_meta.modified().unwrap(), before_mtime);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), contents);
        let _ = std::fs::remove_dir_all(root);
    }
}
