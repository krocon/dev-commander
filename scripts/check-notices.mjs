#!/usr/bin/env node
import fs from 'node:fs';
import path from 'node:path';

const rootDir = path.resolve(import.meta.dirname, '..');
const noticesPath = path.join(rootDir, 'THIRD_PARTY_NOTICES.md');

if (!fs.existsSync(noticesPath)) {
  console.error('Notices check FAILED: THIRD_PARTY_NOTICES.md is missing.');
  process.exit(1);
}

const content = fs.readFileSync(noticesPath, 'utf8');
const requiredAttributions = [
  'krocon/editlicious',
  'Angular',
  'Tauri',
  'GuiExpert',
  'ropey',
  'tree-sitter',
  'portable-pty',
  '@xterm/xterm',
  'similar',
  'rusqlite',
  'sqlx',
  'toml',
  'yaml_serde',
  'reqwest',
  'rustls',
  'tokio-rustls',
  'ring',
  'tokio-tungstenite',
  'wasmi',
  'wasmtime',
  'wit-component',
  'wit-bindgen',
  'tree-sitter-wasm',
  'lzma-rust2',
  'zip',
  'agent-client-protocol',
  'tauri-plugin-updater',
  'tauri-plugin-clipboard-manager',
  'arboard',
  'minisign-verify',
];

const missing = requiredAttributions.filter(
  (name) => !content.toLowerCase().includes(name.toLowerCase()),
);

if (missing.length > 0) {
  console.error('Notices check FAILED: missing required attributions in THIRD_PARTY_NOTICES.md:', missing);
  process.exit(1);
}

console.log(
  `Notices check PASSED: THIRD_PARTY_NOTICES.md verified (${requiredAttributions.length} core attributions present).`,
);
