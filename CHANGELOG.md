# Changelog

All notable changes to this project will be documented in this file.

## [Unreleased]

### Fixed

- Hide archived monitors in History and prefer Weekly for the default window.
- Serialize authorization changes, connection removal, and monitor lifecycle
  operations with Provider refreshes; recheck eligibility after queue waits.
- Release refresh claims on cancellation and commit monitor values and history
  snapshots atomically. Reauthorization keeps old values explicitly stale.
- Give Codex/Claude windows stable Provider-field IDs; reject mismatched model
  scopes and positional ID reuse. Unattributed legacy primary values have a
  separate history option and are never labeled as Weekly.
- Retain historical-only windows, show free-tier usage and actual budgets, and
  render/export original snapshot currencies without mixing monetary series.
- Keep monitor selection visible at narrow desktop widths. Preserve interior
  missing/failure samples as gaps on a real timestamp axis.
- Fail native startup checks on signal exits as well as early numeric exits.
- Report unsigned/unconfigured updater channels as unavailable, not check errors.

### Changed

- Load history only when its page is open, using selected-monitor keyset pages
  of 500 rows and 7/30/90/365-day or all-history filters. CSV exports explicitly
  cover the loaded selection, with currency/window columns and formula escaping.
- Schema 11 adds a monitor/time/ID history index without rewriting snapshot values.
- Add native rollback/pagination tests, history interaction and stale-response
  tests, and synthetic native-startup regression checks.

## [1.0.0] - 2026-08-12

### Added

- Capability Manifest and fine-grained Authorization Connection scopes.
- Provider-wide cooldowns, typed refresh failure categories, and structured
  refresh-all results.
- Full usage-window history snapshots and metric-aware CSV export.
- Sanitized adapter parser fixtures and frontend component tests.
- Windows final-handle path validation for selected credential files.
- macOS/Windows CI matrix and tag-only signed release workflow.
- User-controlled signed update checking, release notes, download progress, and
  explicit installation confirmation.
- Operating-system notification permission flow and test notification.
- Alibaba Cloud BSS account balance adapter using read-only RAM AccessKey
  credentials.
- Re-verified Gemini Code Assist quota adapter that never uses CLI refresh
  tokens or an embedded OAuth client identity.
- Sleep/wake catch-up staggering without replaying missed refresh intervals.
- Codex reset-credit final-hour emphasis: only the soonest valid future credit
  turns red when fewer than 60 minutes remain.
- DeepSeek paid and granted balance breakdown, preserving unknown components
  without replacing the Provider-reported total.
- Provider data-source guides and a capability acceptance matrix covering
  authorization scope, source stability, and release evidence.
- Test-only Codex app-server JSON-RPC probe with fixed arguments, bounded
  process/output handling, and credential-file mutation detection.
- Sanitized Alibaba Coding Plan Console RPC parser and manual-Cookie request
  contract used by the explicitly experimental capability.
- Ordered same-Connection source pipeline with persisted redacted attempt
  diagnostics; no cross-account or cross-Connection fallback.
- Experimental Alibaba Coding Plan Console capability with an independent scope,
  manual Keychain/Credential Manager session storage, fixed HTTPS hosts, and a
  one-MiB response limit.
- Optional estimated usage-pace indicator that appears only with an exact reset,
  explicit window duration, current utilization, and a healthy snapshot.
- User preference to hide estimated pace without changing Provider values,
  notifications, history, or refresh behavior.
- Safe empty updater defaults for development and unsigned bundles, with
  configuration and cross-platform startup checks that reserve signed endpoints
  and keys for release CI.

### Changed

- Application locking is explicitly deferred and no longer appears as a
  disabled security control.
- Provider targets without a verified read-only metric remain visible in the
  capability contract but disabled rather than returning placeholders.

### Security

- Credentials remain out of SQLite, WebView state, backups, diagnostics, and
  logs.
- CLI credential references are revalidated after opening, including
  `GetFinalPathNameByHandleW` containment checks on Windows.
