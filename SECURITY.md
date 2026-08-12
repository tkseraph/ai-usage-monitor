# Security Policy

## Supported versions

Version `1.0.0` is the first stable release. Security fixes target the latest
stable release.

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
