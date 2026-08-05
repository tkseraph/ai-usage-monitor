use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::{
    models::{
        ConnectionMethod, ConnectionRecord, ConnectionStatus, CredentialCandidate, ProviderId,
    },
    oauth::OAuthTokenBundle,
};

const KEYRING_SERVICE: &str = "com.ai-usage-monitor.credentials";
const MAX_CREDENTIAL_FILE_BYTES: u64 = 1_048_576;

#[derive(Zeroize, ZeroizeOnDrop)]
pub struct ResolvedCredential {
    #[zeroize(skip)]
    pub kind: String,
    pub secret: String,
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
                let secret = read_cli_credential_file(&path)?;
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
            });
        }
    }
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
            });
        }
    }
    candidates
}

pub fn is_allowed_reference(provider: ProviderId, reference: &str) -> bool {
    file_candidates(provider)
        .iter()
        .any(|(_, _, path, _)| *path == reference)
        || reference
            .strip_prefix("env://")
            .map(|variable| environment_candidates(provider).contains(&variable))
            .unwrap_or(false)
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

fn read_cli_credential_file(path: &Path) -> Result<String, String> {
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

    let file = options
        .open(path)
        .map_err(|_| "Could not safely open the referenced CLI credential file".to_string())?;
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

    #[test]
    fn accepts_small_regular_credential_files() {
        let root = credential_test_root();
        let path = root.join("auth.json");
        std::fs::write(&path, "{}").unwrap();
        assert!(supported_credential_file(&path));
        assert_eq!(read_cli_credential_file(&path).unwrap(), "{}");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn rereads_rotated_cli_credentials_instead_of_caching_them() {
        let root = credential_test_root();
        let path = root.join("auth.json");
        std::fs::write(&path, r#"{"access_token":"first-token"}"#).unwrap();
        let mut first = read_cli_credential_file(&path).unwrap();
        assert!(first.contains("first-token"));
        first.zeroize();

        std::fs::write(&path, r#"{"access_token":"rotated-token"}"#).unwrap();
        let mut rotated = read_cli_credential_file(&path).unwrap();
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

        let mut secret = read_cli_credential_file(&path).unwrap();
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
        let mut secret = read_cli_credential_file(&path).unwrap();
        secret.zeroize();
        std::fs::remove_file(&path).unwrap();

        let error = read_cli_credential_file(&path).unwrap_err();
        assert!(error.contains("no longer available"));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn rejects_cli_credential_files_over_one_mibibyte() {
        let root = credential_test_root();
        let path = root.join("auth.json");
        let file = std::fs::File::create(&path).unwrap();
        file.set_len(MAX_CREDENTIAL_FILE_BYTES + 1).unwrap();

        let error = read_cli_credential_file(&path).unwrap_err();
        assert!(error.contains("1 MiB"));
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
        assert!(read_cli_credential_file(&link)
            .unwrap_err()
            .contains("symbolic link"));

        std::fs::remove_file(&link).unwrap();
        std::fs::write(&link, "regular-secret").unwrap();
        let mut regular = read_cli_credential_file(&link).unwrap();
        regular.zeroize();
        std::fs::remove_file(&link).unwrap();
        symlink(&target, &link).unwrap();
        assert!(read_cli_credential_file(&link).is_err());
        let _ = std::fs::remove_dir_all(root);
    }
}
