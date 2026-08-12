# Release & Signing

The repository separates continuous integration from production releases:

- `.github/workflows/ci.yml` runs on pull requests, `main`, and manual dispatch.
  It tests on macOS/Windows and uploads unsigned bundles for installation tests.
  It never creates a GitHub Release.
- `.github/workflows/release.yml` runs only for a semantic version tag (for
  example `v0.1.0-rc.1` or `v0.1.0`) or manual dispatch. It requires every
  signing input, produces signed installers and updater artifacts, and attaches
  them to a draft GitHub Release.

No certificate or private key is committed to the repository.

## One-time repository setup

### 1. GitHub remote and Actions

Create the GitHub repository, configure it as this checkout's remote, and push
`main`. The first CI run must be green on both `macos-latest` and
`windows-latest` before creating a release tag.

Recommended branch protection for `main`:

- require the frontend job;
- require both Rust matrix jobs;
- require both unsigned bundle jobs;
- require pull requests and disallow force pushes.

### 2. Updater signing key

Generate the updater key pair once on a trusted machine:

```bash
npx tauri signer generate -w ~/.tauri/ai-usage-monitor.key
```

Store these repository secrets:

- `TAURI_SIGNING_PRIVATE_KEY` — contents of the generated private key file;
- `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` — its password, if one was set;
- `TAURI_UPDATER_PUBLIC_KEY` — the printed public key;
- `TAURI_UPDATER_ENDPOINT` — the HTTPS endpoint template embedded in release
  builds, normally
  `https://github.com/<owner>/<repo>/releases/latest/download/latest.json` for
  the stable channel. GitHub's `releases/latest` endpoint excludes prereleases;
  RC-to-RC testing therefore needs a separate HTTPS channel manifest (for
  example a GitHub Pages `updates/rc/latest.json`) supplied through the same
  secret.

The release workflow creates an ignored temporary
`src-tauri/tauri.release.conf.json` that enables updater artifacts and embeds
the public key and endpoint. Local/dev builds have no production endpoint.

The private key must remain only on the trusted machine and in the CI secret
store. The public key can verify signatures but cannot create them.

### 3. Apple signing and notarization

Store these repository secrets:

- `APPLE_CERTIFICATE` — base64-encoded `.p12` containing a Developer ID
  Application certificate;
- `APPLE_CERTIFICATE_PASSWORD` — `.p12` export password;
- `APPLE_SIGNING_IDENTITY` — for example
  `Developer ID Application: Your Name (TEAMID)`;
- `APPLE_ID` — Apple ID used for notarization;
- `APPLE_PASSWORD` — app-specific password;
- `APPLE_TEAM_ID` — 10-character team ID.

The release job fails rather than silently publishing an unsigned macOS build
when a required secret is absent.

### 4. Windows signing

Export the Windows code-signing certificate as a password-protected PFX and
store:

- `WINDOWS_CERTIFICATE` — base64-encoded PFX bytes;
- `WINDOWS_CERTIFICATE_PASSWORD` — PFX password.

The Windows job imports the certificate into `Cert:\CurrentUser\My`, captures
its thumbprint without printing secret material, configures SHA-256 signing and
a timestamp server, removes the temporary PFX, and then runs the Tauri bundler.
The job fails if the certificate is absent or cannot be imported.

A cloud HSM/Key Vault signing flow can replace this later; do not commit a PFX.

## Release candidate procedure

1. Update the version in all three files:
   - `package.json`;
   - `src-tauri/Cargo.toml`;
   - `src-tauri/tauri.conf.json`.
2. Update `CHANGELOG.md`.
3. Run the complete local check suite.
4. Push the version commit and wait for CI to pass.
5. Create and push a matching tag, for example `v0.1.0-rc.1`.
6. Review the draft GitHub Release and its macOS/Windows artifacts.
7. Install on clean machines and complete `docs/release-checklist.md`.
8. Publish the draft only after installation, signature, notarization, and
   updater-chain checks pass.

`scripts/check-versions.mjs` fails CI if the three application versions differ
or if a release tag does not match the configured version.

## Updater acceptance test

Never test the updater with unsigned artifacts.

1. Publish `v0.1.0-rc.1` and install its signed package on clean macOS and
   Windows systems.
2. Publish `v0.1.0-rc.2` using the same updater signing key.
3. In `rc.1`, leave automatic checks enabled or use **Check for updates**.
4. Confirm the UI shows the new version and release notes but does not download
   until approved.
5. Approve installation and verify the signed package installs.
6. Restart and confirm the version changed to `rc.2` and local data remains.
7. Replace an updater artifact/signature in a private test release and confirm
   installation is rejected. Do not weaken TLS or signature verification.

## Unsigned public releases

When platform signing certificates are unavailable, a maintainer may explicitly
publish a clearly labeled unsigned release through
`.github/workflows/unsigned-release.yml`. This is a separate manual distribution
channel and does not weaken or replace the signed release workflow.

Unsigned public releases:

- use an existing version tag whose version has already passed ordinary CI;
- build on GitHub-hosted macOS and Windows runners and run the native startup
  smoke test before publication;
- verify that macOS has no Developer ID identity and Windows installers report
  `NotSigned`, then add `UNSIGNED` to every installer filename;
- publish SHA-256 checksums for download-integrity checking;
- display a bilingual warning that Gatekeeper or SmartScreen may block the
  installer or identify an unknown publisher;
- never include updater `.sig` files or `latest.json`, and are never used as an
  automatic-update channel;
- never advise disabling or weakening Gatekeeper, XProtect, SmartScreen, TLS, or
  other operating-system protections.

SHA-256 checksums prove only that a downloaded file matches the GitHub Release
asset. They do not establish publisher identity and do not replace Developer ID,
Apple notarization, Windows Authenticode, or a Tauri updater signature.

## Unsigned CI artifacts

The CI workflow's bundle artifacts are intentionally unsigned. They are for
build validation and controlled installation tests only; they must not be
published as production downloads or used to test updater installation.
