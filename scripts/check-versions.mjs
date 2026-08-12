import fs from 'node:fs';

const packageJson = JSON.parse(fs.readFileSync('package.json', 'utf8'));
const tauriConfig = JSON.parse(fs.readFileSync('src-tauri/tauri.conf.json', 'utf8'));
const cargoToml = fs.readFileSync('src-tauri/Cargo.toml', 'utf8');

function fail(message, details) {
  console.error(message, details ?? '');
  process.exit(1);
}

const updater = tauriConfig.plugins?.updater;
if (!updater || typeof updater !== 'object' || Array.isArray(updater)) {
  fail('src-tauri/tauri.conf.json must define plugins.updater as an object.');
}
if (updater.pubkey !== '' || !Array.isArray(updater.endpoints) || updater.endpoints.length !== 0) {
  fail('The default updater config must use an empty pubkey and no endpoints; release CI injects signed values.');
}
const forbiddenUpdaterOptions = [
  'dangerousInsecureTransportProtocol',
  'dangerousAcceptInvalidCerts',
  'dangerousAcceptInvalidHostnames',
];
const enabledDangerousOption = forbiddenUpdaterOptions.find((key) => updater[key] === true);
if (enabledDangerousOption) {
  fail(`The default updater config must not enable ${enabledDangerousOption}.`);
}

const cargoVersion = cargoToml.match(/^version\s*=\s*"([^"]+)"/m)?.[1];
const versions = {
  'package.json': packageJson.version,
  'src-tauri/tauri.conf.json': tauriConfig.version,
  'src-tauri/Cargo.toml': cargoVersion,
};

const unique = new Set(Object.values(versions));
if (unique.size !== 1 || unique.has(undefined)) {
  fail('Application versions do not match:', versions);
}

const version = packageJson.version;
if (process.env.GITHUB_REF_TYPE === 'tag') {
  const expectedTag = `v${version}`;
  if (process.env.GITHUB_REF_NAME !== expectedTag) {
    fail(`Release tag ${process.env.GITHUB_REF_NAME} does not match ${expectedTag}`);
  }
}

console.log(`Application version ${version} is consistent.`);
