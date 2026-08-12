# AI Usage Monitor — Product Specification

**Status:** Accepted — implementation in progress

## 1. Product boundary

AI Usage Monitor is a single-user, local-first desktop application for macOS and Windows. It monitors two distinct kinds of provider state:

1. Coding Plan subscription allowances.
2. API billing balances, billing-period spend, or free-tier quota.

It is not an API proxy and never captures individual prompts, model responses, or per-request payloads. The first version has no cloud account, server backend, or cross-device sync.

## 2. Supported providers

The first release targets built-in adapters for:

- OpenAI — Codex/eligible coding entitlement and OpenAI API billing.
- Alibaba Cloud — Qwen coding entitlement and Model Studio/DashScope API billing.
- Zhipu AI — GLM Coding Plan and BigModel API billing.
- Moonshot AI — queryable Kimi coding entitlement and Moonshot API billing.
- DeepSeek — API billing; a Coding Plan monitor appears only if a distinct queryable coding subscription exists.
- Google — Gemini CLI/Code Assist quota and Gemini/Google AI API billing or quota.
- Anthropic — Claude Code entitlement and Anthropic API billing/usage.

A capability is declared supported only when its adapter can authenticate and retrieve at least one meaningful current metric from a safe source. A provider without an applicable or queryable Coding Plan is not given an empty placeholder card. API accounts without a prepaid balance show their real postpaid spend, budget/credit information, or free-tier quota instead of a fabricated zero balance.

Adapters prefer documented official APIs. When none exists, they may use user-authorized local CLI credentials, browser sessions, or read-only internal endpoints. Non-public sources are labeled in the UI. Adapters are built in and updated only through signed application releases; the first version does not execute third-party plugins. OpenAI organization cost monitoring requires an organization-owner Admin API key (`sk-admin-…`); ordinary project keys (`sk-proj-…`) remain valid for model calls but are rejected before storage for this Monitor because they cannot read organization costs.

## 3. Domain and account model

The canonical language is defined in [CONTEXT.md](../CONTEXT.md).

- A Provider is the top-level grouping.
- A Provider Account is a user-named logical identity under one Provider.
- A Monitor is one independently refreshable card on exactly one page.
- A Provider Account may own separate Coding Plan and API Billing Account Monitors.
- An Authorization Connection is a reusable Provider authorization or approved credential source with an independent lifecycle.
- A Connection is not a monitoring target: the product does not collect Connection health rates, latency, cooldown history, or operational timelines. Only the minimum authorization state needed for reuse, reauthorization, scheduling eligibility, and safe removal is exposed; retrieval health remains Monitor-scoped.
- One compatible Authorization Connection may serve multiple Monitors; a Monitor references one Connection at a time.
- A Credential is secret material consumed by a Connection and is not itself an account, Monitor, or Connection.
- An OAuth Authorization Session is short-lived in-memory flow state and is never persisted as an account or exposed as token material to the webview.
- Multiple API keys that address one billing scope do not create duplicate balance cards.

## 4. Navigation and visual direction

The desktop UI uses a collapsible left navigation rail with these primary destinations:

1. Coding Plan
2. API Balance
3. History
4. Accounts & Credentials
5. Settings

Coding Plan and API Balance are fully separate pages. Each page supports Provider grouping/filtering, search, status filtering, card display, and an explicit page-scoped refresh-all action.

The visual direction is compact and information-dense, inspired by the supplied credential-card reference without copying its layout, colors, typography, or decoration. The core palette uses neutral deep-gray surfaces with deep indigo `#6366F1` and warm purple `#A78BFA` accents in both light and dark themes. Provider identity colors remain restrained secondary accents and do not reintroduce the former teal-green visual system. Low-saturation green is reserved for successful/healthy status indicators; warnings and errors retain distinct amber and red semantics. The application supports light, dark, and system themes. It supports Simplified Chinese and English, follows the operating system by default, and allows manual overrides.

The per-card scheduled-refresh switch is deliberately compact and secondary to usage information.

## 5. Coding Plan page

Each Coding Plan card shows available values such as:

- Provider and product.
- User-defined account name and provider-reported identity when available.
- Plan tier.
- Retrieval health and data-source type.
- Zero or more provider-defined Usage Windows.
- Remaining amount or percentage as the primary direction, with used amount as secondary context.
- Exact or estimated reset time.
- Last successful refresh and stale state.
- Compact actions for manual refresh, scheduled-refresh inclusion, settings, and archive.

Usage is represented by flexible Usage Windows rather than mandatory five-hour and weekly fields. Five-hour and weekly windows are prioritized when provided. Unknown values are labeled unknown or provider-not-supplied and are never represented as zero.

## 6. API Balance page

Each API card prioritizes the Provider's real monetary balance when one exists and otherwise reflects the account's Billing Mode:

- Prepaid: balance, grant breakdown, and expiry when available.
- Postpaid: current billing-period spend, budget, credit limit, or equivalent values when available.
- Free tier: requests, tokens, or other quota windows.
- Unknown: only the Provider's actual returned billing fields.

Cards also show currency/unit, last successful refresh, stale/error state, and optional provider fields such as today's spend, current-month spend, or grant expiry. Original currencies and non-currency credit units are preserved. Only equal currencies may be subtotaled; the first release performs no exchange-rate conversion.

## 7. Refresh behavior

- Scheduled refresh has a global master switch.
- Each Monitor has a compact participation switch.
- Both must be enabled for scheduled refresh.
- Manual refresh remains available when scheduled refresh is disabled.
- The global interval defaults to 30 minutes and cannot be set below 30 minutes. Longer presets are available.
- Each page has an explicit refresh-all action covering every active Monitor on that page regardless of current filters.
- Every card has an individual refresh action.
- Refresh-all is a queued operation, not an uncontrolled simultaneous burst.
- Default scheduling uses one in-flight request per Provider and a small global concurrency limit, with adapter-specific overrides when safe.
- Jitter, exponential backoff, Provider cooldowns, and `Retry-After` are honored. Repeated manual clicks cannot bypass an active Provider cooldown.
- On wake, one staggered catch-up refresh runs only when data is older than the selected interval; missed intervals are not replayed.

## 8. Time and failure semantics

Reset instants are stored internally in UTC. Cards show operating-system local time and relative time; details preserve the Provider's source timezone. Provider estimates remain labeled estimates.

A failed retrieval never overwrites the last successful value with zero. The card keeps the last successful Snapshot and shows:

- Stale status.
- Last successful time.
- Latest failure category and safe message.
- Consecutive failure count.
- Next eligible retry time.
- Manual retry action when not blocked by cooldown.

Authentication failures, permission failures, rate limits, network failures, provider outages, unsupported responses, and parser incompatibilities remain distinguishable.

## 9. History and notifications

Each successful or failed refresh may create a local Snapshot containing aggregate monitor values and retrieval status. Snapshots do not contain request prompts or model responses.

- Default retention is one year.
- Global options include 30, 90, 180, and 365 days or indefinite retention.
- Users can clear history without deleting accounts.
- History pages provide balance/remaining-quota trends and status-event timelines.
- Users can export selected aggregate history as CSV; exported files never contain credentials.
- The first release provides no cost prediction or cross-currency aggregate.

Local system notifications support default rules with per-Monitor overrides:

- Coding Plan remaining 20% and 10% thresholds.
- User-configured API balance threshold in the account's original currency/unit.
- Three consecutive retrieval failures.
- Credential expiry or authorization failure.

Notifications are transition-based and deduplicated. They reset after recovery. The first release sends no email, SMS, or webhook notifications.

## 10. Authorization Connections, credentials, and onboarding

Account creation is a guided flow:

1. Choose Provider.
2. Choose Coding Plan or API Billing Monitor.
3. Reuse an active compatible Authorization Connection or create a new Connection through local detection, manual secret entry, or an available OAuth path.
4. Validate the Connection and discover identity/billing scope when possible.
5. Choose a display name and optional alert overrides.
6. Create the Monitor, link it to the Connection, and run its first retrieval.

The application never asks for a Provider account password, embeds Provider sign-in pages in the webview, or bypasses CAPTCHA, MFA, TLS, bot controls, or other verification and security controls.

OAuth uses a hybrid ownership policy:

- **App-owned OAuth** is enabled only for a Provider registration or public native/device client explicitly permitted for this application. Authorization-code exchange, PKCE verifiers, device codes, access tokens, refresh tokens, refresh/rotation, and secure persistence remain in the native Rust backend and never enter the webview.
- **Delegated CLI OAuth** can start a built-in, fixed official-CLI login command when that command has been reviewed for non-interactive browser or device authorization. The official CLI—not this application—generates the authorization link, owns the OAuth client identity and callback/exchange, and creates the resulting credential file. Native code may recognize an allowlisted HTTPS authorization URL in transient CLI output and open it in the system browser; the raw URL and CLI output are not sent to the webview or written to logs. After the CLI exits successfully, the application performs metadata-only detection at allowlisted standard locations and still requires explicit file selection before any credential is read. The selected source remains a read-only reference and is never modified.
- **Third-party local OAuth sources** remain detected local Connections rather than delegated official-CLI OAuth. For Codex multi-account monitoring, the application may enumerate regular, non-symlink `codex-*.json` files in CLIProxyAPI's standard `~/.cli-proxy-api` auth directory using filename and filesystem metadata only. It reads a file only after explicit selection, rereads that exact file for each refresh, never uses its refresh token directly, and never writes, rotates, deletes, uploads, backs up, or claims ownership of the source credential. Token refresh remains owned by CLIProxyAPI.
- Delegated launch is currently enabled for the fixed `codex login --device-auth`, `claude auth login --claudeai`, and `kimi login` flows. Gemini CLI remains supported through its own interactive terminal sign-in followed by explicit rescan; the application does not execute its interactive shell session or arbitrary user-provided commands. Alibaba Coding Plan uses a separate manually supplied Console-session scope, so Qwen Code OAuth is not offered for that Capability.
- The application does not copy OAuth client IDs or secrets from reference projects, reuse an official CLI client identity without permission, or impersonate Codex, Claude Code, Gemini CLI, Qwen Code, Kimi CLI, or another official client.
- Direct app-owned Provider OAuth remains unavailable until a verified registration or explicit Provider permission exists. The native backend includes provider-neutral PKCE S256, loopback callback, RFC 8628-style polling, cancellation, expiry, session-state, and versioned token-bundle foundations with mock-backed tests, but the app-owned capability registry intentionally contains no Provider entries. Current delegated coding capabilities are gated by Provider/product and include official CLI paths for OpenAI/Codex, Anthropic/Claude Code, Google/Gemini, and Moonshot/Kimi. OAuth is not advertised for incompatible combinations such as Alibaba Coding Plan Console sessions, DeepSeek, Zhipu, or API Monitors without a verified compatible flow.

Connection and credential rules:

- Detected CLI credentials normally remain references to their source files so token rotation continues to work.
- Manually entered credentials and future app-owned OAuth token bundles are stored in macOS Keychain or Windows Credential Manager under Connection-owned keys.
- A detected secret is copied into application-owned secure storage only when stable referencing is unavailable and the user explicitly confirms.
- Approved CLI and third-party local references must resolve to regular, non-symlink files at allowlisted locations, are read only after explicit selection, and are never modified. Dynamic multi-file discovery is restricted to documented filename patterns inside an approved directory and does not parse credential contents during scanning.
- The UI identifies the Connection method and safe source metadata without exposing plaintext secret material.
- Stored plaintext credentials are owned by the native backend and are not sent to the webview.
- A Connection that requires reauthorization is skipped by the scheduler, while linked Monitors retain their last successful Snapshots as stale data.
- Reauthorizing a shared Connection affects every linked Monitor; a user may instead switch only one Monitor to another compatible active Connection.

## 11. Monitor and Connection lifecycle

Disabling scheduled refresh only removes a Monitor from background scheduling; manual refresh remains available while its Authorization Connection is active.

Archiving a Monitor removes it from active pages and all refresh operations while retaining configuration, its Connection link, and history. Archived Monitors can be restored.

Permanent Monitor deletion is available only from archive management with a second confirmation. It deletes the Monitor's application-owned configuration, history, and alert rules, but preserves its Authorization Connection and never deletes or edits source CLI credentials.

Authorization Connections have a separate lifecycle:

- Deleting a Monitor never automatically removes or mutates its Connection.
- A Connection can be removed locally only when no Monitor references it.
- Removing an app-owned Connection deletes its corresponding Keychain/Credential Manager secret with rollback protection if database deletion fails.
- Removing a CLI-backed Connection deletes only the application's local reference and never edits or deletes the source file.
- Local removal does not claim remote OAuth revocation unless a verified Provider revocation endpoint was actually called.

## 12. Local data, backup, and privacy

SQLite stores non-secret configuration, Authorization Connection metadata, Monitor-to-Connection relationships, Snapshots, and operational state. The first version is local-only and single-user.

Backup schema 3 exports non-secret Connection structure, shared Monitor-to-Connection relationships, account/monitor settings, alert settings, and history. It never includes credential values, credential paths, secure-store keys, OAuth authorization codes, state, PKCE verifiers, device/user codes, access or refresh tokens, scopes that may identify a user, raw OAuth errors, retry metadata, or Provider request/response bodies. Versions 1 and 2 remain importable. Import remaps Connection IDs, preserves compatible shared relationships from version 3, and marks every imported Connection as requiring reauthorization.

Optional application locking with Touch ID, Windows Hello, or operating-system authentication is deferred until a later release. The first release does not expose a disabled or misleading lock control. When implemented, a locked window will hide sensitive content while tray refresh may continue.

Telemetry and crash reporting are off by default. Users may explicitly enable minimal anonymous diagnostics or manually export a previewable, redacted diagnostic bundle. Diagnostics exclude account names, email addresses, balances, usage values, credentials, cookies, provider request/response bodies, prompts, and model responses.

## 13. Runtime, distribution, and updates

The application uses:

- Tauri 2
- React and TypeScript
- Rust native backend
- SQLite
- macOS Keychain and Windows Credential Manager

Closing the main window may leave the application in the system tray. Explicit Quit stops all refreshes. Launch-at-login is optional and off by default; when enabled, the app may start directly in the tray.

The initial release is distributed as directly downloadable, code-signed macOS and Windows installers rather than through an app store. The app automatically checks for digitally signed updates, shows release notes, and installs only after user approval. Automatic update checks can be disabled. No remote unsigned adapter scripts are executed.

## 14. Release acceptance

The first releasable version must demonstrate:

- Separate, functional Coding Plan and API pages.
- Multiple Provider Accounts and Monitors under the same Provider.
- Individual and page-wide manual refresh.
- Global and per-Monitor scheduled-refresh controls with a 30-minute minimum.
- Secure local detection/manual entry and reusable Authorization Connection management on both supported operating systems.
- Provider/product-gated delegated official-CLI OAuth onboarding with authorization-link launch for reviewed Codex CLI, Claude Code, and Kimi CLI commands; interactive Gemini/Qwen sign-in remains CLI-owned and is followed by metadata-only rescan. Neither path collects passwords, reuses an unauthorized client identity, mutates a source file, exposes raw CLI output/authorization URLs to the webview, or performs real OAuth activity in browser demo mode.
- Monitor deletion and Connection removal as distinct guarded operations, including shared-Connection reauthorization/switch behavior.
- Real adapter output for each declared Provider capability; no sample data presented as live data.
- Dynamic Usage Windows and truthful prepaid/postpaid/free-tier API presentation.
- Stale-data behavior, backoff, and typed failure states.
- Local history, configurable retention, CSV export, and local notifications.
- Archive/permanent-delete lifecycle, credential-safe backup, theme/language settings, tray operation, optional login launch, and opt-in diagnostics. Application locking is explicitly deferred and is not exposed as a non-functional control.
- Signed update and installer paths suitable for production distribution.
