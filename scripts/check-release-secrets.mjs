const common = [
  'TAURI_SIGNING_PRIVATE_KEY',
  'TAURI_UPDATER_PUBLIC_KEY',
  'TAURI_UPDATER_ENDPOINT',
];
const mac = [
  'APPLE_CERTIFICATE',
  'APPLE_CERTIFICATE_PASSWORD',
  'APPLE_SIGNING_IDENTITY',
  'APPLE_ID',
  'APPLE_PASSWORD',
  'APPLE_TEAM_ID',
];
const windows = ['WINDOWS_CERTIFICATE', 'WINDOWS_CERTIFICATE_PASSWORD'];
const required = [
  ...common,
  ...(process.env.RUNNER_OS === 'macOS' ? mac : []),
  ...(process.env.RUNNER_OS === 'Windows' ? windows : []),
];
const missing = required.filter((name) => !process.env[name]);
if (missing.length) {
  console.error(`Missing release secrets for ${process.env.RUNNER_OS}: ${missing.join(', ')}`);
  process.exit(1);
}
console.log(`Release signing inputs are present for ${process.env.RUNNER_OS}.`);
