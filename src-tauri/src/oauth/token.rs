use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

const TOKEN_BUNDLE_VERSION: u32 = 1;

#[derive(Debug, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OAuthTokenBundle {
    pub version: u32,
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub token_type: Option<String>,
    pub expires_at: Option<String>,
}

impl OAuthTokenBundle {
    pub fn new(
        access_token: String,
        refresh_token: Option<String>,
        token_type: Option<String>,
        expires_at: Option<String>,
    ) -> Self {
        Self {
            version: TOKEN_BUNDLE_VERSION,
            access_token,
            refresh_token,
            token_type,
            expires_at,
        }
    }

    pub fn encode(&self) -> Result<Zeroizing<String>, String> {
        serde_json::to_string(self)
            .map(Zeroizing::new)
            .map_err(|_| "Could not encode the OAuth token bundle".to_string())
    }

    pub fn decode(encoded: &str) -> Result<Self, String> {
        let bundle: Self = serde_json::from_str(encoded)
            .map_err(|_| "The stored OAuth token bundle is invalid".to_string())?;
        if bundle.version != TOKEN_BUNDLE_VERSION || bundle.access_token.trim().is_empty() {
            return Err("The stored OAuth token bundle version is unsupported".into());
        }
        Ok(bundle)
    }

    pub fn rotate(
        &mut self,
        access_token: String,
        refresh_token: Option<String>,
        token_type: Option<String>,
        expires_at: Option<String>,
    ) {
        self.access_token.zeroize();
        self.access_token = access_token;
        if let Some(refresh_token) = refresh_token {
            if let Some(previous) = self.refresh_token.as_mut() {
                previous.zeroize();
            }
            self.refresh_token = Some(refresh_token);
        }
        self.token_type = token_type.or_else(|| self.token_type.take());
        self.expires_at = expires_at;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_bundle_is_versioned_and_rotates_refresh_tokens_atomically() {
        let mut bundle = OAuthTokenBundle::new(
            "access-a".into(),
            Some("refresh-a".into()),
            Some("Bearer".into()),
            Some("2026-08-05T01:00:00Z".into()),
        );
        bundle.rotate(
            "access-b".into(),
            None,
            None,
            Some("2026-08-05T02:00:00Z".into()),
        );
        assert_eq!(bundle.access_token, "access-b");
        assert_eq!(bundle.refresh_token.as_deref(), Some("refresh-a"));
        assert_eq!(bundle.token_type.as_deref(), Some("Bearer"));

        bundle.rotate(
            "access-c".into(),
            Some("refresh-c".into()),
            Some("DPoP".into()),
            None,
        );
        assert_eq!(bundle.refresh_token.as_deref(), Some("refresh-c"));
        assert_eq!(bundle.token_type.as_deref(), Some("DPoP"));

        let encoded = bundle.encode().unwrap();
        let decoded = OAuthTokenBundle::decode(&encoded).unwrap();
        assert_eq!(decoded.version, TOKEN_BUNDLE_VERSION);
        assert_eq!(decoded.access_token, "access-c");
    }

    #[test]
    fn rejects_unknown_bundle_versions() {
        let error = OAuthTokenBundle::decode(
            r#"{"version":2,"accessToken":"secret","refreshToken":null,"tokenType":null,"expiresAt":null}"#,
        )
        .unwrap_err();
        assert!(error.contains("version"));
    }
}
