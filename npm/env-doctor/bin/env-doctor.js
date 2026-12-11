#!/usr/bin/env node
'use strict';

const path = require('node:path');
const fs = require('node:fs');
const { spawnSync } = require('node:child_process');

const BINARIES = {
  'linux-x64': 'envdoctor-linux-x64',
  'darwin-x64': 'envdoctor-darwin-x64',
  'darwin-arm64': 'envdoctor-darwin-arm64',
  'win32-x64': 'envdoctor-win32-x64.exe',
};

function fail(message) {
  process.stderr.write(`envdoctor: ${message}\n`);
  process.exit(2);
}

const platform = `${process.platform}-${process.arch}`;
const name = BINARIES[platform];

if (!name) {
  fail(
    `no prebuilt binary for ${platform}.\n` +
      `Build from source instead:\n` +
      `  cargo install envdoctor\n` +
      `https://github.com/YasserDalali/envdoctor`
  );
}

const binary = path.join(__dirname, name);

if (!fs.existsSync(binary)) {
  fail(`the ${platform} binary is missing from this install. Reinstall with:\n  npm install -g env-doctor`);
}

if (process.platform !== 'win32') {
  try {
    fs.accessSync(binary, fs.constants.X_OK);
  } catch {
    try {
      fs.chmodSync(binary, 0o755);
    } catch {
      fail(`cannot make ${name} executable. Reinstall with:\n  npm install -g env-doctor`);
    }
  }
}

const result = spawnSync(binary, process.argv.slice(2), { stdio: 'inherit' });

if (result.error) {
  fail(result.error.message);
}

if (result.signal) {
  process.kill(process.pid, result.signal);
}

process.exit(result.status === null ? 1 : result.status);
