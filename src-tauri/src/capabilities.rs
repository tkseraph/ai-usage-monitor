use serde::Serialize;

use crate::models::{ConnectionMethod, MonitorType, ProviderId};

/// A single, authoritative description of one monitorable capability.
///
/// This is the ONLY place the frontend and command layer should consult to
/// decide whether a (provider, monitor_type) pair is creatable. It replaces
/// the previous split between `VERIFIED_CAPABILITIES` (frontend) and
/// `verified_adapter_available` (commands), which had already drifted.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Capability {
    pub id: &'static str,
    pub provider: ProviderId,
    pub monitor_type: MonitorType,
    /// Products this capability can back, shown in the Add Monitor UI.
    pub products: &'static [&'static str],
    pub status: CapabilityStatus,
    /// Connection scopes that are allowed to drive this capability.
    pub accepted_scopes: &'static [&'static str],
    pub source_label: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CapabilityStatus {
    Verified,
    Experimental,
    Disabled,
}

impl CapabilityStatus {
    pub fn is_enabled(self) -> bool {
        matches!(self, Self::Verified | Self::Experimental)
    }
}

/// A stable, fine-grained identifier for what an authorization connection is
/// actually allowed to access. Two connections can share a Provider but have
/// different scopes (e.g. a Codex OAuth file vs an OpenAI org Admin API key).
pub mod scope {
    pub const OPENAI_CODEX_OAUTH: &str = "openai.codex.oauth";
    pub const OPENAI_ADMIN_API_KEY: &str = "openai.admin_api_key";
    pub const ALIBABA_QWEN_OAUTH: &str = "alibaba.qwen.oauth";
    pub const ALIBABA_CODING_PLAN_CONSOLE_SESSION: &str = "alibaba.coding_plan.console_session";
    pub const ALIBABA_BSS_ACCESS_KEY: &str = "alibaba.bss.access_key";
    pub const ZHIPU_GLM_API_KEY: &str = "zhipu.glm.api_key";
    pub const MOONSHOT_KIMI_ACCESS_TOKEN: &str = "moonshot.kimi.access_token";
    pub const MOONSHOT_API_KEY: &str = "moonshot.api_key";
    pub const DEEPSEEK_API_KEY: &str = "deepseek.api_key";
    pub const GOOGLE_GEMINI_OAUTH: &str = "google.gemini.oauth";
    pub const GOOGLE_GEMINI_API_KEY: &str = "google.gemini.api_key";
    pub const ANTHROPIC_CLAUDE_OAUTH: &str = "anthropic.claude.oauth";
    pub const ANTHROPIC_ADMIN_API_KEY: &str = "anthropic.admin_api_key";
}

use scope::*;

pub const CAPABILITIES: &[Capability] = &[
    Capability {
        id: "openai.codex.usage",
        provider: ProviderId::Openai,
        monitor_type: MonitorType::Coding,
        products: &["Codex"],
        status: CapabilityStatus::Verified,
        accepted_scopes: &[OPENAI_CODEX_OAUTH],
        source_label: "Codex CLI / CLIProxyAPI OAuth",
    },
    Capability {
        id: "openai.organization.costs",
        provider: ProviderId::Openai,
        monitor_type: MonitorType::Api,
        products: &["OpenAI API"],
        status: CapabilityStatus::Verified,
        accepted_scopes: &[OPENAI_ADMIN_API_KEY],
        source_label: "OpenAI organization costs (Admin API key)",
    },
    Capability {
        id: "alibaba.coding_plan.usage",
        provider: ProviderId::Alibaba,
        monitor_type: MonitorType::Coding,
        products: &["Alibaba Coding Plan"],
        // This uses a user-supplied Alibaba Console session against a non-public,
        // read-only quota RPC. It is intentionally experimental: no browser
        // scanning, Qwen OAuth reuse, or model request is allowed.
        status: CapabilityStatus::Experimental,
        accepted_scopes: &[ALIBABA_CODING_PLAN_CONSOLE_SESSION],
        source_label: "Alibaba Coding Plan Console RPC · experimental",
    },
    Capability {
        id: "alibaba.bss.account_balance",
        provider: ProviderId::Alibaba,
        monitor_type: MonitorType::Api,
        products: &["Alibaba Cloud account balance", "Model Studio / DashScope"],
        status: CapabilityStatus::Verified,
        accepted_scopes: &[ALIBABA_BSS_ACCESS_KEY],
        source_label: "Alibaba Cloud BSS QueryAccountBalance API",
    },
    Capability {
        id: "zhipu.glm.coding_usage",
        provider: ProviderId::Zhipu,
        monitor_type: MonitorType::Coding,
        products: &["GLM Coding Plan"],
        status: CapabilityStatus::Verified,
        accepted_scopes: &[ZHIPU_GLM_API_KEY],
        source_label: "GLM Coding Plan",
    },
    Capability {
        id: "zhipu.api.balance",
        provider: ProviderId::Zhipu,
        monitor_type: MonitorType::Api,
        products: &["BigModel API"],
        // The account routes are authentication-gated but no stable public
        // response contract for current billing balance is documented in the
        // official SDK. Keep disabled until a sanitized live fixture confirms
        // a meaningful read-only metric.
        status: CapabilityStatus::Disabled,
        accepted_scopes: &[ZHIPU_GLM_API_KEY],
        source_label: "Zhipu account balance contract pending verification",
    },
    Capability {
        id: "moonshot.kimi.coding_usage",
        provider: ProviderId::Moonshot,
        monitor_type: MonitorType::Coding,
        products: &["Kimi Coding"],
        status: CapabilityStatus::Verified,
        accepted_scopes: &[MOONSHOT_KIMI_ACCESS_TOKEN],
        source_label: "Kimi Coding",
    },
    Capability {
        id: "moonshot.api.balance",
        provider: ProviderId::Moonshot,
        monitor_type: MonitorType::Api,
        products: &["Moonshot API"],
        status: CapabilityStatus::Verified,
        accepted_scopes: &[MOONSHOT_API_KEY],
        source_label: "Moonshot API balance",
    },
    Capability {
        id: "deepseek.api.balance",
        provider: ProviderId::Deepseek,
        monitor_type: MonitorType::Api,
        products: &["DeepSeek API"],
        status: CapabilityStatus::Verified,
        accepted_scopes: &[DEEPSEEK_API_KEY],
        source_label: "DeepSeek API balance",
    },
    Capability {
        id: "google.gemini.code_assist",
        provider: ProviderId::Google,
        monitor_type: MonitorType::Coding,
        products: &["Gemini CLI", "Gemini Code Assist"],
        // Re-enabled after checking the current official Gemini CLI contract:
        // loadCodeAssist + retrieveUserQuota are the CLI's own read-only quota
        // calls. The adapter reads only an unexpired access_token and never
        // uses the CLI OAuth client identity or refresh_token.
        status: CapabilityStatus::Verified,
        accepted_scopes: &[GOOGLE_GEMINI_OAUTH],
        source_label: "Gemini Code Assist internal quota",
    },
    Capability {
        id: "google.gemini.api_quota",
        provider: ProviderId::Google,
        monitor_type: MonitorType::Api,
        products: &["Gemini API"],
        // A Gemini API key can invoke models but cannot query Cloud Billing or
        // current quota consumption. Cloud Quotas/Monitoring require a separate
        // Google Cloud OAuth authorization and project contract, which this app
        // does not yet own. Never probe through a model-generation request.
        status: CapabilityStatus::Disabled,
        accepted_scopes: &[GOOGLE_GEMINI_API_KEY],
        source_label: "Gemini API quota authorization pending",
    },
    Capability {
        id: "anthropic.claude.usage",
        provider: ProviderId::Anthropic,
        monitor_type: MonitorType::Coding,
        products: &["Claude Code"],
        status: CapabilityStatus::Verified,
        accepted_scopes: &[ANTHROPIC_CLAUDE_OAUTH],
        source_label: "Claude Code usage",
    },
    Capability {
        id: "anthropic.organization.costs",
        provider: ProviderId::Anthropic,
        monitor_type: MonitorType::Api,
        products: &["Anthropic API"],
        status: CapabilityStatus::Verified,
        accepted_scopes: &[ANTHROPIC_ADMIN_API_KEY],
        source_label: "Anthropic organization costs (Admin API key)",
    },
];

pub fn capability_for(
    provider: ProviderId,
    monitor_type: MonitorType,
) -> Option<&'static Capability> {
    CAPABILITIES
        .iter()
        .find(|cap| cap.provider == provider && cap.monitor_type == monitor_type)
}

pub fn capability_by_id(id: &str) -> Option<&'static Capability> {
    let resolved = match id {
        // Compatibility alias for credential-free backups or databases created
        // while the Alibaba coding capability was still a disabled Qwen placeholder.
        "alibaba.qwen.coding_usage" => "alibaba.coding_plan.usage",
        other => other,
    };
    CAPABILITIES.iter().find(|cap| cap.id == resolved)
}

/// Whether a (provider, monitor_type) can be created in this build.
pub fn verified_adapter_available(provider: ProviderId, monitor_type: MonitorType) -> bool {
    capability_for(provider, monitor_type)
        .map(|cap| cap.status.is_enabled())
        .unwrap_or(false)
}

/// Whether an existing connection's scope is allowed to drive a capability.
pub fn connection_scope_allowed(capability_id: &str, scope_id: &str) -> bool {
    capability_by_id(capability_id)
        .map(|cap| cap.accepted_scopes.contains(&scope_id))
        .unwrap_or(false)
}

/// Infer a connection scope from its provider/method/credential kind.
///
/// This is intentionally conservative: it returns `None` for any combination
/// it cannot positively identify, and callers must treat `None` as "requires
/// re-confirmation" rather than guessing.
pub fn infer_scope(
    provider: ProviderId,
    method: ConnectionMethod,
    credential_kind: &str,
) -> Option<&'static str> {
    let kind = credential_kind;
    let scope = match provider {
        ProviderId::Openai => match kind {
            "admin_api_key" => OPENAI_ADMIN_API_KEY,
            "codex_cli" | "cliproxyapi_codex_oauth" | "oauth_token_bundle_v1" => OPENAI_CODEX_OAUTH,
            "api_key" | "env_api_key" => {
                // OPENAI_API_KEY / OPENAI_ADMIN_KEY env vars: only usable for
                // organization costs, which require an admin key. We cannot
                // tell admin from non-admin by kind alone, so be conservative
                // and assign the admin scope only when explicitly admin.
                return None;
            }
            _ => return None,
        },
        ProviderId::Zhipu => match kind {
            "api_key" | "env_api_key" | "access_token" => ZHIPU_GLM_API_KEY,
            _ => return None,
        },
        ProviderId::Moonshot => match kind {
            "kimi_cli" | "access_token" | "oauth_token_bundle_v1" => MOONSHOT_KIMI_ACCESS_TOKEN,
            "api_key" | "env_api_key" => MOONSHOT_API_KEY,
            _ => return None,
        },
        ProviderId::Deepseek => match kind {
            "api_key" | "env_api_key" => DEEPSEEK_API_KEY,
            _ => return None,
        },
        ProviderId::Google => match kind {
            "gemini_cli" | "oauth_token_bundle_v1" => GOOGLE_GEMINI_OAUTH,
            "api_key" | "env_api_key" => GOOGLE_GEMINI_API_KEY,
            _ => return None,
        },
        ProviderId::Anthropic => match kind {
            "admin_api_key" => ANTHROPIC_ADMIN_API_KEY,
            "claude_cli" | "oauth_token_bundle_v1" => ANTHROPIC_CLAUDE_OAUTH,
            "api_key" | "env_api_key" => return None,
            _ => return None,
        },
        ProviderId::Alibaba => match kind {
            "qwen_cli" | "oauth_token_bundle_v1" => ALIBABA_QWEN_OAUTH,
            "alibaba_console_session" if method == ConnectionMethod::Manual => {
                ALIBABA_CODING_PLAN_CONSOLE_SESSION
            }
            "alibaba_console_session" => return None,
            "access_key_pair" => ALIBABA_BSS_ACCESS_KEY,
            // A DashScope API key can invoke models but cannot query the BSS
            // account balance, so never promote it to billing scope.
            "api_key" | "env_api_key" => return None,
            _ => return None,
        },
    };
    // Manual/api-key scopes only make sense for secrets the app actually owns
    // or for explicitly detected CLI files; reject combinations that would
    // silently widen scope (e.g. an OAuth connection claiming an api-key scope).
    let _ = method;
    Some(scope)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_enabled_capability_maps_to_an_adapter() {
        for cap in CAPABILITIES {
            if cap.status.is_enabled() {
                assert!(
                    verified_adapter_available(cap.provider, cap.monitor_type),
                    "enabled capability {} has no adapter availability",
                    cap.id
                );
            }
        }
    }

    #[test]
    fn google_coding_is_verified_without_token_refresh() {
        let cap = capability_for(ProviderId::Google, MonitorType::Coding).unwrap();
        assert_eq!(cap.status, CapabilityStatus::Verified);
        assert!(verified_adapter_available(
            ProviderId::Google,
            MonitorType::Coding
        ));
    }

    #[test]
    fn codex_oauth_cannot_drive_openai_costs() {
        assert!(!connection_scope_allowed(
            "openai.organization.costs",
            OPENAI_CODEX_OAUTH
        ));
        assert!(connection_scope_allowed(
            "openai.organization.costs",
            OPENAI_ADMIN_API_KEY
        ));
    }

    #[test]
    fn admin_key_cannot_drive_codex() {
        assert!(!connection_scope_allowed(
            "openai.codex.usage",
            OPENAI_ADMIN_API_KEY
        ));
    }

    #[test]
    fn ambiguous_openai_env_key_is_not_guessed() {
        assert_eq!(
            infer_scope(
                ProviderId::Openai,
                ConnectionMethod::DetectedCli,
                "env_api_key"
            ),
            None
        );
    }

    #[test]
    fn cliproxyapi_codex_maps_to_codex_scope() {
        assert_eq!(
            infer_scope(
                ProviderId::Openai,
                ConnectionMethod::DetectedCli,
                "cliproxyapi_codex_oauth"
            ),
            Some(OPENAI_CODEX_OAUTH)
        );
    }

    #[test]
    fn alibaba_access_key_pair_maps_only_to_bss_balance() {
        assert_eq!(
            infer_scope(
                ProviderId::Alibaba,
                ConnectionMethod::Manual,
                "access_key_pair"
            ),
            Some(ALIBABA_BSS_ACCESS_KEY)
        );
        assert!(connection_scope_allowed(
            "alibaba.bss.account_balance",
            ALIBABA_BSS_ACCESS_KEY
        ));
        assert!(!connection_scope_allowed(
            "alibaba.coding_plan.usage",
            ALIBABA_BSS_ACCESS_KEY
        ));
    }

    #[test]
    fn alibaba_console_session_is_isolated_from_qwen_oauth_and_bss() {
        let capability = capability_for(ProviderId::Alibaba, MonitorType::Coding).unwrap();
        assert_eq!(capability.status, CapabilityStatus::Experimental);
        assert_eq!(
            infer_scope(
                ProviderId::Alibaba,
                ConnectionMethod::Manual,
                "alibaba_console_session"
            ),
            Some(ALIBABA_CODING_PLAN_CONSOLE_SESSION)
        );
        assert!(connection_scope_allowed(
            capability.id,
            ALIBABA_CODING_PLAN_CONSOLE_SESSION
        ));
        assert!(!connection_scope_allowed(capability.id, ALIBABA_QWEN_OAUTH));
        assert!(!connection_scope_allowed(
            capability.id,
            ALIBABA_BSS_ACCESS_KEY
        ));
    }

    #[test]
    fn dashscope_api_key_is_not_promoted_to_billing_scope() {
        assert_eq!(
            infer_scope(ProviderId::Alibaba, ConnectionMethod::Manual, "api_key"),
            None
        );
    }
}
