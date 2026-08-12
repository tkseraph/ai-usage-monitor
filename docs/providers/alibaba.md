# Alibaba Cloud / Qwen

## Coding Plan

- Capability: `alibaba.coding_plan.usage`
- Current status: Experimental.
- Scope: `alibaba.coding_plan.console_session`.
- Source: non-public Alibaba OneConsole quota RPC.

The user must explicitly paste a Coding Plan Console Cookie header, which is stored in Keychain/Credential Manager. The app does not scan browsers, reuse Qwen CLI OAuth, accept a DashScope API key, or issue a model request to infer quota.

Fixed international/China RPC hosts, a 1 MiB response limit, typed authentication errors, and sanitized parser fixtures are documented in [Alibaba Coding Plan console integration](../experiments/alibaba-coding-plan.md). Missing quota fields remain unknown. Promotion to Verified still requires sanitized live acceptance evidence.

Qwen CLI OAuth, DashScope API keys, Bailian workspace credentials, Alibaba Console sessions, and BSS AccessKeys remain distinct authorization domains.

## API billing

- Capability: `alibaba.bss.account_balance`
- Scope: `alibaba.bss.access_key`
- Source: Alibaba Cloud BSS `QueryAccountBalance`, version `2017-12-14`.
- Classification: official RPC API.
- Regions: Alibaba Cloud China and International endpoints.

The credential is an AccessKey ID/Secret pair restricted to read-only BSS access. A DashScope API key is rejected because it cannot read Alibaba Cloud account balance. Values remain in the currency returned by BSS.
