import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdtempSync, writeFileSync, chmodSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { spawnSync } from 'node:child_process';

for (const [name, body, expected] of [
  ['early zero exit', 'exit 0', 1],
  ['early failure', 'exit 3', 1],
  ['signal exit', 'kill -TERM $$', 1],
  ['survives startup', 'exec sleep 5', 0],
]) {
  test(name, { skip: process.platform === 'win32' }, () => {
    const dir = mkdtempSync(join(tmpdir(), 'usage-smoke-test-'));
    try {
      const executable = join(dir, 'synthetic-app');
      writeFileSync(executable, `#!/bin/sh\n${body}\n`);
      chmodSync(executable, 0o700);
      const result = spawnSync(process.execPath, [resolve('scripts/smoke-native-startup.mjs'), executable], {
        env: { ...process.env, NATIVE_SMOKE_MS: '1000' }, encoding: 'utf8', timeout: 10000,
      });
      assert.equal(result.status, expected, result.stderr);
    } finally { rmSync(dir, { recursive: true, force: true }); }
  });
}
