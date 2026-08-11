# Provider data-source guide

These documents describe the reviewed data source behind every built-in capability. The native capability manifest in `src-tauri/src/capabilities.rs` remains the source of truth for whether a capability is enabled; this directory records the contract, security boundary, and release acceptance evidence for maintainers.

## Rules shared by every Provider

- Coding Plan and API billing are separate authorization domains.
- Unknown or unavailable values remain absent; they are never converted to zero.
- Stored plaintext credentials never enter the React WebView.
- Detected CLI credential files are read only after explicit user selection and are never modified or deleted.
- Manual credentials are stored in macOS Keychain or Windows Credential Manager.
- Original currencies are preserved without exchange-rate conversion.
- Private/internal endpoints are identified as such in the UI and documentation.
- No adapter may issue a model-generation request merely to infer remaining quota.
- No unsigned remote adapter code is downloaded or executed.
- Fixtures must be sanitized and must not contain tokens, cookies, account identifiers, or raw private responses.

See [acceptance-matrix.md](acceptance-matrix.md) for the current release gate.
