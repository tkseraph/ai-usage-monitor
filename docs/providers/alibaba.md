# Alibaba Cloud / Qwen

## Coding Plan

- Capability: `alibaba.qwen.coding_usage`
- Current status: Disabled.
- Existing Qwen CLI OAuth scope: `alibaba.qwen.oauth`.

Qwen CLI OAuth, DashScope API keys, Bailian workspace credentials, Alibaba Console sessions, and BSS AccessKeys are distinct authorization domains. The current build does not issue a model request to infer quota.

A future Alibaba Coding Plan Console integration must use a separate explicit scope, manual secure credential storage, fixed host allowlists, sanitized fixtures, and an internal/non-public source label. It must not silently reuse Qwen CLI OAuth or scan all browser cookies.

## API billing

- Capability: `alibaba.bss.account_balance`
- Scope: `alibaba.bss.access_key`
- Source: Alibaba Cloud BSS `QueryAccountBalance`, version `2017-12-14`.
- Classification: official RPC API.
- Regions: Alibaba Cloud China and International endpoints.

The credential is an AccessKey ID/Secret pair restricted to read-only BSS access. A DashScope API key is rejected because it cannot read Alibaba Cloud account balance. Values remain in the currency returned by BSS.
