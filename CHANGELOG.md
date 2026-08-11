# Changelog

All notable changes to this project will be documented in this file.

## [Unreleased]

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
