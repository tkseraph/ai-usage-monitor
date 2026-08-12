# Ordered source strategies and redacted attempts

## Scope

A refresh may now evaluate multiple reviewed source strategies in a fixed order while resolving the credential only once from one Authorization Connection. The pipeline never falls back to a different Connection or account.

Each strategy declares:

- A stable `strategy_id` fixed in source code.
- A coarse source `kind`.
- Availability for the selected Monitor and resolved credential.
- Whether a typed failure permits trying the next strategy.

## Attempt diagnostics

The latest refresh stores only:

- Strategy ID.
- Source kind.
- Status: unavailable, succeeded, or failed.
- Optional machine-readable failure category.

It never stores or serializes:

- URL or filesystem path.
- Account identity or credential fingerprint.
- Raw Provider/process error.
- Request or response body.
- Token, Cookie, authorization URL, or CLI output.

The redacted attempt list is shown on Monitor cards and included in manually exported diagnostics. It is not written to usage history snapshots because it describes the fetch path rather than the Provider metric.

## Current strategy use

The infrastructure is active for all adapters. Most current Capabilities still have one production strategy, so their attempt list contains one entry. Codex `app-server` remains test-only because its isolated live initialization did not succeed; it is not silently added as a fallback. Future multi-source strategies must prove account matching and define typed fallback rules before registration.
