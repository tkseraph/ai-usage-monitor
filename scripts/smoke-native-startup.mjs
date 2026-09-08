import { spawn } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';

const executable = process.argv[2] ?? (process.platform === 'win32'
  ? 'src-tauri/target/release/ai-usage-monitor.exe'
  : 'src-tauri/target/release/bundle/macos/AI Usage Monitor.app/Contents/MacOS/ai-usage-monitor');
const startupMs = Number(process.env.NATIVE_SMOKE_MS ?? 8_000);

if (!Number.isFinite(startupMs) || startupMs < 1_000 || startupMs > 30_000) {
  console.error('NATIVE_SMOKE_MS must be between 1000 and 30000 milliseconds.');
  process.exit(1);
}
if (!fs.existsSync(executable) || !fs.statSync(executable).isFile()) {
  console.error(`Native smoke-test executable not found: ${executable}`);
  process.exit(1);
}

const child = spawn(path.resolve(executable), [], {
  env: { ...process.env, RUST_BACKTRACE: '1' },
  stdio: ['ignore', 'pipe', 'pipe'],
  windowsHide: true,
});
let stdout = '';
let stderr = '';
let completed = false;
const appendCapped = (current, chunk) => `${current}${chunk}`.slice(-65_536);
child.stdout.on('data', (chunk) => { stdout = appendCapped(stdout, chunk); });
child.stderr.on('data', (chunk) => { stderr = appendCapped(stderr, chunk); });

let timer;
const finish = (code, signal) => {
  if (completed) return;
  completed = true;
  clearTimeout(timer);
  // Any exit before the timer fires is a failure, including signal exits
  // (Node reports code=null for SIGTERM/SIGSEGV/etc.).
  console.error(`Native app exited before the ${startupMs}ms startup budget (code ${code}, signal ${signal ?? 'none'}).`);
  if (stdout) console.error(`stdout:\n${stdout}`);
  if (stderr) console.error(`stderr:\n${stderr}`);
  process.exit(1);
};
child.once('exit', finish);
child.once('error', (error) => {
  console.error(`Could not start native app: ${error.message}`);
  process.exit(1);
});

timer = setTimeout(() => {
  if (completed) return;
  completed = true;
  child.removeListener('exit', finish);
  if (process.platform === 'win32') {
    const killer = spawn('taskkill', ['/PID', String(child.pid), '/T', '/F'], { stdio: 'ignore', windowsHide: true });
    killer.once('exit', (code) => { if (code !== 0) process.exitCode = 1; });
    killer.once('error', (error) => {
      console.error(`Native app passed startup, but cleanup failed: ${error.message}`);
      process.exitCode = 1;
    });
  } else {
    child.kill('SIGTERM');
  }
  console.log(`Native app remained running for ${startupMs}ms: ${executable}`);
}, startupMs);
