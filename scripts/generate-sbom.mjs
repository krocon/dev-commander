#!/usr/bin/env node
/**
 * Generates a deterministic CycloneDX 1.5 JSON SBOM from Cargo.lock and pnpm-lock.yaml.
 *
 * Pure Node ESM, zero external dependencies.
 *
 * Usage:
 *   node scripts/generate-sbom.mjs [--out dist-release/dev-commander-1.0.0-sbom.cdx.json]
 */

import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

/**
 * Parses Cargo.lock `[[package]]` entries into CycloneDX components.
 * @param {string} cargoLockContent
 */
export function parseCargoLockComponents(cargoLockContent) {
  const blocks = cargoLockContent.replace(/\r\n/g, '\n').split(/\n\[\[package\]\]\n/);
  const components = [];
  const seen = new Set();

  for (let i = 1; i < blocks.length; i += 1) {
    const block = blocks[i];
    const nameMatch = /^name\s*=\s*"([^"]+)"/m.exec(block);
    const versionMatch = /^version\s*=\s*"([^"]+)"/m.exec(block);
    const sourceMatch = /^source\s*=\s*"([^"]+)"/m.exec(block);
    const checksumMatch = /^checksum\s*=\s*"([^"]+)"/m.exec(block);
    if (!nameMatch || !versionMatch) continue;
    // Skip local workspace crates (no external registry source)
    if (!sourceMatch) continue;

    const name = nameMatch[1];
    const version = versionMatch[1];
    const purl = `pkg:cargo/${encodeURIComponent(name)}@${encodeURIComponent(version)}`;
    if (seen.has(purl)) continue;
    seen.add(purl);

    const comp = {
      type: 'library',
      name,
      version,
      purl,
      scope: 'required',
    };
    if (checksumMatch) {
      comp.hashes = [{ alg: 'SHA-256', content: checksumMatch[1] }];
    }
    components.push(comp);
  }

  return components.sort((a, b) => a.purl.localeCompare(b.purl));
}

/**
 * Parses pnpm-lock.yaml `packages:` keys into CycloneDX npm components.
 * @param {string} pnpmLockContent
 */
export function parsePnpmLockComponents(pnpmLockContent) {
  const lines = pnpmLockContent.replace(/\r\n/g, '\n').split('\n');
  const components = [];
  const seen = new Set();
  let inPackages = false;

  for (const line of lines) {
    if (/^packages:\s*$/.test(line)) {
      inPackages = true;
      continue;
    }
    if (inPackages && /^[a-zA-Z0-9_-]+:\s*/.test(line)) {
      inPackages = false;
      continue;
    }
    if (!inPackages) continue;

    // Top-level package entry under `packages:` is indented by 2 spaces:
    //   '@angular/core@22.0.0': or   typescript@6.0.2:
    const m = /^  '?(@?[^@':\s][^@':]*?)@([^(':\s]+)(?:\([^']*\))?'?:\s*$/.exec(line);
    if (!m) continue;
    const rawName = m[1];
    const version = m[2];
    const purl = rawName.startsWith('@')
      ? `pkg:npm/${rawName.replace(/^@/, '%40')}@${encodeURIComponent(version)}`
      : `pkg:npm/${encodeURIComponent(rawName)}@${encodeURIComponent(version)}`;
    if (seen.has(purl)) continue;
    seen.add(purl);

    components.push({
      type: 'library',
      name: rawName,
      version,
      purl,
      scope: 'required',
    });
  }

  return components.sort((a, b) => a.purl.localeCompare(b.purl));
}

/**
 * Generates a CycloneDX 1.5 JSON SBOM object for the Dev Commander monorepo.
 */
export function generateCycloneDxSbom(repoRoot, timestamp = new Date().toISOString()) {
  const pkg = JSON.parse(fs.readFileSync(path.join(repoRoot, 'package.json'), 'utf8'));
  const cargoLockPath = path.join(repoRoot, 'Cargo.lock');
  const pnpmLockPath = path.join(repoRoot, 'pnpm-lock.yaml');

  const cargoComponents = fs.existsSync(cargoLockPath)
    ? parseCargoLockComponents(fs.readFileSync(cargoLockPath, 'utf8'))
    : [];
  const npmComponents = fs.existsSync(pnpmLockPath)
    ? parsePnpmLockComponents(fs.readFileSync(pnpmLockPath, 'utf8'))
    : [];

  return {
    bomFormat: 'CycloneDX',
    specVersion: '1.5',
    version: 1,
    metadata: {
      timestamp,
      component: {
        type: 'application',
        name: 'dev-commander',
        version: pkg.version,
        licenses: [{ license: { id: pkg.license || 'MIT' } }],
        purl: `pkg:github/krocon/dev-commander@${encodeURIComponent(pkg.version)}`,
      },
      tools: [
        {
          vendor: 'Dev Commander',
          name: 'generate-sbom.mjs',
          version: pkg.version,
        },
      ],
    },
    components: [...cargoComponents, ...npmComponents],
  };
}

function main() {
  const repoRoot = path.resolve(import.meta.dirname, '..');
  const pkg = JSON.parse(fs.readFileSync(path.join(repoRoot, 'package.json'), 'utf8'));
  let outPath = path.join(repoRoot, `dev-commander-${pkg.version}-sbom.cdx.json`);
  const argv = process.argv.slice(2);
  for (let i = 0; i < argv.length; i += 1) {
    if (argv[i] === '--out' && argv[i + 1]) {
      outPath = path.resolve(argv[++i]);
    }
  }

  const sbom = generateCycloneDxSbom(repoRoot);
  fs.mkdirSync(path.dirname(outPath), { recursive: true });
  fs.writeFileSync(outPath, `${JSON.stringify(sbom, null, 2)}\n`, 'utf8');
  console.log(
    `Generated CycloneDX 1.5 SBOM -> ${outPath} (${sbom.components.length} external components).`,
  );
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main();
}
