#[allow(dead_code)]
mod device;
#[allow(dead_code)]
mod engine;
#[allow(dead_code)]
mod loopback;
#[allow(dead_code)]
mod pkce;
#[allow(dead_code)]
mod session;
#[allow(dead_code)]
mod token;

pub use session::{OAuthSessionManager, OAuthSessionView};
pub use token::OAuthTokenBundle;

use crate::models::{ConnectionMethod, MonitorType, OAuthCapability, ProviderId};

// This registry intentionally remains empty until this application has its own verified
// Provider registration or explicit permission to use a public native/device client.
const APP_MANAGED_CAPABILITIES: &[(ProviderId, MonitorType)] = &[];

pub fn capabilities(provider: ProviderId, monitor_type: MonitorType) -> Vec<OAuthCapability> {
    let mut capabilities = delegated_capabilities(provider, monitor_type);
    if APP_MANAGED_CAPABILITIES.contains(&(provider, monitor_type)) {
        capabilities.push(OAuthCapability {
            provider,
            monitor_type,
            method: ConnectionMethod::OauthApp,
            label: "Browser authorization managed by AI Usage Monitor".into(),
            description:
                "Authorization opens in the system browser and tokens remain in the operating system credential store."
                    .into(),
            cli_name: None,
        });
    }
    capabilities
}

pub fn supports_app_managed(provider: ProviderId, monitor_type: MonitorType) -> bool {
    APP_MANAGED_CAPABILITIES.contains(&(provider, monitor_type))
}

fn delegated_capabilities(provider: ProviderId, monitor_type: MonitorType) -> Vec<OAuthCapability> {
    if monitor_type != MonitorType::Coding {
        return Vec::new();
    }

    let (label, description, cli_name) = match provider {
        ProviderId::Openai => (
            "OAuth through Codex CLI",
            "Complete sign-in in the official Codex CLI, then select its detected credential. The source file remains owned by Codex CLI.",
            "Codex CLI",
        ),
        ProviderId::Anthropic => (
            "OAuth through Claude Code",
            "Complete sign-in in the official Claude Code CLI, then select its detected credential. The source file remains owned by Claude Code.",
            "Claude Code",
        ),
        ProviderId::Google => (
            "OAuth through Gemini CLI",
            "Complete sign-in in the official Gemini CLI, then select its detected credential. The source file remains owned by Gemini CLI.",
            "Gemini CLI",
        ),
        ProviderId::Alibaba => (
            "OAuth through Qwen Code",
            "Complete sign-in in the official Qwen Code CLI, then select its detected credential. The source file remains owned by Qwen Code.",
            "Qwen Code",
        ),
        ProviderId::Moonshot => (
            "OAuth through Kimi CLI",
            "Complete sign-in in the official Kimi CLI, then select its detected credential. The source file remains owned by Kimi CLI.",
            "Kimi CLI",
        ),
        ProviderId::Zhipu | ProviderId::Deepseek => return Vec::new(),
    };

    vec![OAuthCapability {
        provider,
        monitor_type,
        method: ConnectionMethod::OauthCli,
        label: label.into(),
        description: description.into(),
        cli_name: Some(cli_name.into()),
    }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oauth_is_capability_gated_by_provider_and_monitor_type() {
        assert_eq!(
            capabilities(ProviderId::Openai, MonitorType::Coding).len(),
            1
        );
        assert!(capabilities(ProviderId::Openai, MonitorType::Api).is_empty());
        assert!(capabilities(ProviderId::Deepseek, MonitorType::Coding).is_empty());
    }

    #[test]
    fn delegated_flows_never_claim_app_owned_oauth() {
        for provider in [
            ProviderId::Openai,
            ProviderId::Anthropic,
            ProviderId::Google,
            ProviderId::Alibaba,
            ProviderId::Moonshot,
        ] {
            for capability in capabilities(provider, MonitorType::Coding) {
                assert_eq!(capability.method, ConnectionMethod::OauthCli);
            }
        }
    }

    #[test]
    fn app_managed_oauth_stays_disabled_without_verified_registration() {
        for provider in [
            ProviderId::Openai,
            ProviderId::Anthropic,
            ProviderId::Google,
            ProviderId::Alibaba,
            ProviderId::Zhipu,
            ProviderId::Moonshot,
            ProviderId::Deepseek,
        ] {
            for monitor_type in [MonitorType::Coding, MonitorType::Api] {
                assert!(!supports_app_managed(provider, monitor_type));
                assert!(capabilities(provider, monitor_type)
                    .iter()
                    .all(|capability| capability.method != ConnectionMethod::OauthApp));
            }
        }
    }
}
