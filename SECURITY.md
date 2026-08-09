# Security Policy

## Supported versions

Until the first stable release, only the latest release candidate is supported.
After `v0.1.0`, security fixes will target the latest stable release.

## Reporting a vulnerability

Do not include API keys, OAuth tokens, credential files, Provider responses,
account names, balances, or usage values in a public issue.

When the repository is hosted on GitHub, use a private Security Advisory under
**Security → Advisories → Report a vulnerability**. Include:

- affected version and operating system;
- reproducible steps using synthetic credentials/data;
- the expected security boundary;
- impact and any known mitigations.

## Security boundaries

Reports are especially useful for:

- plaintext credentials reaching the WebView, logs, backups, or diagnostics;
- modification or deletion of a source CLI credential;
- path traversal, symlink/reparse-point, SQL injection, or command injection;
- bypassing Authorization Connection scope checks;
- OAuth callback/state/PKCE/cancellation races;
- unsigned or incorrectly verified updates;
- cooldown bypass causing unsafe Provider request bursts.

The project will not accept fixes that disable Gatekeeper, XProtect,
SmartScreen, TLS verification, CAPTCHA, MFA, or Provider security controls.
