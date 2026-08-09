# Privacy

AI Usage Monitor is a single-user, local-first desktop application.

## Data stored locally

The application stores the following non-secret information in a local SQLite
database:

- Provider, Monitor, and Authorization Connection metadata;
- user-defined account labels;
- aggregate usage windows, balance/spend snapshots, and retrieval status;
- refresh, retention, notification, language, and theme settings;
- local alert deduplication and Provider cooldown state.

Manual API credentials are stored by the operating system credential vault
(macOS Keychain or Windows Credential Manager), not in SQLite. Approved CLI
credentials remain references to files selected by the user.

## Data the application does not collect

The application does not collect or upload:

- Provider account passwords;
- prompts, model responses, or request bodies;
- OAuth authorization codes, PKCE verifiers, device codes, access tokens, or
  refresh tokens through the WebView;
- Provider cookies or raw Provider responses;
- cross-device identity or analytics identifiers.

There is no application cloud account, synchronization backend, email alert,
SMS alert, or webhook service in the first release.

## Provider requests

The native Rust backend makes read-only requests to the enabled Provider
sources selected by the user. Internal/non-public read-only sources are labeled
in the UI. The application does not send generation requests to estimate quota.

## Backups and diagnostics

Backups exclude credential values, credential paths, secure-store keys, OAuth
session material, raw Provider responses, and retry metadata. Imported accounts
must be reauthorized.

Diagnostics are not uploaded automatically. A diagnostic bundle is created
only after the user manually exports it and excludes account names, email
addresses, balances, usage values, credentials, Provider responses, and local
credential paths.

## Updates

The app may check the configured HTTPS update endpoint when automatic update
checks are enabled. Installation always requires user approval, and downloaded
artifacts must pass the embedded digital-signature check.
