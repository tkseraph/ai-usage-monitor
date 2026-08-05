use std::{
    fs,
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
                let metadata = fs::symlink_metadata(&path).map_err(|_| {
                    "The referenced CLI credential file is no longer available".to_string()
                })?;
                if metadata.file_type().is_symlink()
                    || !metadata.is_file()
                    || metadata.len() > MAX_CREDENTIAL_FILE_BYTES
                {
                    return Err(
                        "The referenced CLI credential file is not a supported regular file".into(),
                    );
                }
                let secret = fs::read_to_string(&path)
                    .map_err(|_| "Could not read the referenced CLI credential file".to_string())?;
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

fn supported_credential_file(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .map(|metadata| {
            !metadata.file_type().is_symlink()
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

    #[test]
    fn accepts_small_regular_credential_files() {
        let path =
            std::env::temp_dir().join(format!("usage-credential-{}.json", uuid::Uuid::new_v4()));
        std::fs::write(&path, "{}").unwrap();
        assert!(supported_credential_file(&path));
        let _ = std::fs::remove_file(path);
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlinked_credential_files() {
        use std::os::unix::fs::symlink;
        let root = std::env::temp_dir().join(format!("usage-credential-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let target = root.join("target.json");
        let link = root.join("auth.json");
        std::fs::write(&target, "secret").unwrap();
        symlink(&target, &link).unwrap();
        assert!(!supported_credential_file(&link));
        let _ = std::fs::remove_dir_all(root);
    }
}
