# AI Usage Monitor

A local-first macOS and Windows desktop application for monitoring AI coding
subscription usage and API account billing. Built with Tauri 2, React,
TypeScript, Rust, and SQLite.

## Product boundary

- Monitors aggregate Coding Plan usage windows and API balance/spend.
- Stores data locally; there is no account server or cross-device sync.
- Never captures prompts, model responses, or per-request payloads.
- Never asks for a Provider account password.
- Manual secrets are stored in macOS Keychain or Windows Credential Manager.
- Selected CLI credential files remain read-only references and are never
  modified or deleted.
- Unknown or unavailable Provider values are never converted to zero.
- Browser mode is explicitly demo-only and does not perform real OAuth or
  Provider requests.

See [the product specification](docs/product-spec.md) and
[architecture decisions](docs/adr/) for the full contract.

## Capability status

A capability is enabled only when the application has a meaningful read-only
metric and a credential scope that matches it. Provider membership alone is not
enough.

| Provider | Coding Plan | API billing / balance |
| --- | --- | --- |
| OpenAI | Codex usage — verified | Organization costs — verified; requires an owner-created `sk-admin-…` key |
| Alibaba Cloud | Alibaba Coding Plan Console — experimental; requires an explicitly pasted Console Cookie stored in the OS credential vault, with no browser scanning or Qwen OAuth reuse | Alibaba Cloud BSS account balance — verified; requires a read-only RAM AccessKey pair, not a DashScope API key |
| Zhipu AI | GLM Coding Plan — verified | Target retained, but disabled until the account-balance response contract is validated with a sanitized fixture |
| Moonshot AI | Kimi Coding — verified | Moonshot API balance — verified |
| DeepSeek | No distinct queryable Coding Plan | DeepSeek API balance — verified |
| Google | Gemini CLI / Code Assist quota — verified; reads only an unexpired CLI access token and never uses its refresh token | Target retained, but disabled: Gemini API keys cannot query current usage; Cloud Quotas requires separate Google Cloud OAuth/project authorization |
| Anthropic | Claude Code usage — verified | Organization cost report — verified |

Disabled targets are intentional. The application does not issue model
generation requests merely to infer quota, copy official CLI OAuth identities,
or fabricate support from undocumented fields.

## Development

Requirements:

- Node.js 20+
- Rust stable
- Tauri platform prerequisites for macOS or Windows

Install dependencies:

```bash
npm ci
```

Run the browser demo:

```bash
npm run dev
```

Run the desktop application:

```bash
npm run tauri dev
```

Run all local checks:

```bash
npm run check:versions
```

```bash
npm test
```

```bash
npm run build
```

```bash
cd src-tauri && cargo fmt --all -- --check
```

```bash
cd src-tauri && cargo clippy --all-targets -- -D warnings
```

```bash
cd src-tauri && cargo test --lib
```

## Releases and updates

CI validates the frontend and Rust code on macOS and Windows and uploads
unsigned installation-test bundles. Version tags such as `v0.1.0-rc.1` invoke
the separate release workflow, which builds signed installers and signed
updater artifacts from repository secrets.

The desktop updater:

- checks only when enabled by the user;
- displays version and release notes;
- downloads and installs only after explicit approval;
- verifies artifacts against the embedded updater public key;
- never loads remote adapter scripts.

See [Release & Signing](docs/release.md) for key generation, code signing,
notarization, and RC verification.

## Privacy and security

- [Privacy](PRIVACY.md)
- [Security policy](SECURITY.md)
- [Changelog](CHANGELOG.md)

No telemetry or crash reporting is sent by default. A manually exported
diagnostic bundle is redacted and excludes account names, credentials, usage
values, Provider responses, and local credential paths.
