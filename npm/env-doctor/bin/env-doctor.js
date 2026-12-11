#!/usr/bin/env node
'use strict';

const { spawnSync } = require('node:child_process');

const PACKAGES = {
  'linux-x64': 'env-doctor-linux-x64',
  'darwin-x64': 'env-doctor-darwin-x64',
  'darwin-arm64': 'env-doctor-darwin-arm64',
  'win32-x64': 'env-doctor-win32-x64',
};

function fail(message) {
  process.stderr.write(`envdoctor: ${message}\n`);
  process.exit(2);
}

const platform = `${process.platform}-${process.arch}`;
const pkg = PACKAGES[platform];

if (!pkg) {
  fail(
    `no prebuilt binary for ${platform}.\n` +
      `Build from source instead:\n` +
      `  cargo install envdoctor\n` +
      `https://github.com/YasserDalali/envdoctor`
  );
}

const exe = process.platform === 'win32' ? 'envdoctor.exe' : 'envdoctor';

let binary;
try {
  binary = require.resolve(`${pkg}/bin/${exe}`);
} catch {
  fail(
    `the binary package ${pkg} is not installed.\n` +
      `Reinstall it with:\n` +
      `  npm install -g env-doctor\n` +
      `If you use --ignore-scripts or --no-optional, drop them for this package.`
  );
}

const result = spawnSync(binary, process.argv.slice(2), { stdio: 'inherit' });

if (result.error) {
  fail(result.error.message);
}

if (result.signal) {
  process.kill(process.pid, result.signal);
}

process.exit(result.status === null ? 1 : result.status);
