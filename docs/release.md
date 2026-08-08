# Release & Signing

This document describes how to produce a signed, notarized, auto-updatable
release of AI Usage Monitor. The CI workflow (`.github/workflows/ci.yml`) is
already wired to consume the secrets below; nothing secret is committed to the
repository.

## What is already wired

- **CI matrix** — `frontend` (typecheck + `npm test` + build) and `rust`
  (`cargo fmt --check`, `clippy -D warnings`, `cargo test --lib`) run on every
  push/PR. The `rust` job runs on both `macos-latest` and `windows-latest`.
- **Bundle job** — `tauri-apps/tauri-action` builds the macOS and Windows
  bundles and drafts a GitHub release. It reads the signing secrets listed
  below; when they are absent the build still succeeds but is unsigned.
- **Updater plugin** — `tauri-plugin-updater` is registered in
  `src-tauri/src/lib.rs`, the JS side is `@tauri-apps/plugin-updater`, and the
  `updater:default` permission is granted in
  `src-tauri/capabilities/default.json`.

## What you must provide (one-time setup)

### 1. Updater signing key

The updater signs release artifacts so the app can verify an update before
installing it. Generate a key pair once:

```bash
npx tauri signer generate -w ~/.tauri/ai-usage-monitor.key
```

This prints a **public key**. Put the public key into
`src-tauri/tauri.conf.json` and enable updater artifacts:

```jsonc
"bundle": {
  "createUpdaterArtifacts": true,
  // ...existing keys
},
"plugins": {
  "updater": {
    "pubkey": "<contents of the printed public key>",
    "endpoints": [
      "https://github.com/<owner>/<repo>/releases/latest/download/latest.json"
    ]
  }
}
```

Then store the **private key** as repository secrets (never commit it):

- `TAURI_SIGNING_PRIVATE_KEY` — contents of `~/.tauri/ai-usage-monitor.key`
- `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` — the password you set during generation

> The private key stays on your machine and in your CI secret store. The public
> key is safe to commit — it can only verify signatures, not create them.

### 2. Apple signing & notarization (macOS)

Provide these repository secrets:

- `APPLE_CERTIFICATE` — base64-encoded `.p12` of your *Developer ID Application*
  certificate (`base64 -i cert.p12 | pbcopy`)
- `APPLE_CERTIFICATE_PASSWORD` — the `.p12` export password
- `APPLE_SIGNING_IDENTITY` — e.g. `Developer ID Application: Your Name (TEAMID)`
- `APPLE_ID` — Apple ID used for notarization
- `APPLE_PASSWORD` — an app-specific password for that Apple ID
- `APPLE_TEAM_ID` — your 10-character team ID

### 3. Windows signing

`tauri-action` signs the Windows installer when a certificate is available via
the standard `WINDOWS_CERTIFICATE` / `WINDOWS_CERTIFICATE_PASSWORD` mechanism
(or a cloud HSM thumbprint). Add the appropriate secrets for your provider. If
none are set, the Windows bundle is produced unsigned.

## Cutting a release

1. Bump `version` in `src-tauri/tauri.conf.json` (and `package.json`).
2. Push a commit to `main`. The `build` job drafts a release named
   `AI Usage Monitor v<version>` with the signed bundles attached.
3. Review the draft release in GitHub and publish it. The updater endpoint
   (`latest.json`) is produced automatically once
   `createUpdaterArtifacts` is enabled.

## Verifying the pipeline without secrets

To confirm the unsigned pipeline end-to-end, run the `build` job with no
signing secrets set. The bundles are produced and attached to a draft release;
they simply lack signatures and will not be served to the updater until a valid
`pubkey` + `latest.json` exist.
