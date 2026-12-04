#!/usr/bin/env node
import fs from 'node:fs';
import path from 'node:path';

const rootDir = path.resolve(import.meta.dirname, '..');
const rootPkg = JSON.parse(fs.readFileSync(path.join(rootDir, 'package.json'), 'utf8'));
const expectedVersion = rootPkg.version;

const cargoToml = fs.readFileSync(path.join(rootDir, 'Cargo.toml'), 'utf8');
const cargoMatch = cargoToml.match(/\[workspace\.package\][\s\S]*?version\s*=\s*"([^"]+)"/);
const errors = [];

if (!cargoMatch || cargoMatch[1] !== expectedVersion) {
  errors.push(
    `Cargo.toml [workspace.package] version (${cargoMatch?.[1] ?? 'missing'}) != root package.json (${expectedVersion})`,
  );
}

for (const group of ['packages', 'apps']) {
  const groupDir = path.join(rootDir, group);
  for (const entry of fs.readdirSync(groupDir, { withFileTypes: true })) {
    if (!entry.isDirectory()) continue;
    const pkgPath = path.join(groupDir, entry.name, 'package.json');
    if (fs.existsSync(pkgPath)) {
      const pkg = JSON.parse(fs.readFileSync(pkgPath, 'utf8'));
      if (pkg.version !== expectedVersion) {
        errors.push(`${group}/${entry.name}/package.json version (${pkg.version}) != ${expectedVersion}`);
      }
    }
    const tauriConfPath = path.join(groupDir, entry.name, 'src-tauri', 'tauri.conf.json');
    if (fs.existsSync(tauriConfPath)) {
      const conf = JSON.parse(fs.readFileSync(tauriConfPath, 'utf8'));
      if (conf.version !== expectedVersion) {
        errors.push(
          `${group}/${entry.name}/src-tauri/tauri.conf.json version (${conf.version}) != ${expectedVersion}`,
        );
      }
    }
  }
}

if (errors.length > 0) {
  console.error('Version check FAILED:\n - ' + errors.join('\n - '));
  process.exit(1);
}

console.log(`Version check PASSED: all workspace manifests synchronized at v${expectedVersion}.`);
