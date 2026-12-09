#!/usr/bin/env node
/**
 * Generates a Tauri v2 `latest.json` updater manifest from signed updater artifacts.
 *
 * Scans `--artifacts-dir` for Dev Commander IDE updater archives and matching `.sig` files,
 * maps them to Tauri platform keys (`darwin-aarch64`, `darwin-x86_64`, `linux-x86_64`,
 * `linux-aarch64`, `windows-x86_64`, `windows-aarch64`), and writes `latest.json`.
 *
 * Usage:
 *   node scripts/generate-updater-manifest.mjs \
 *     --version 1.0.0 \
 *     --tag v1.0.0 \
 *     --artifacts-dir dist-release \
 *     --notes-file dist-release/RELEASE_NOTES.md \
 *     --out dist-release/latest.json
 */

import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

const DEFAULT_REPO = 'krocon/dev-commander';

function inferPlatformKeys(filename) {
  const lower = filename.toLowerCase();
  // Only include Dev Commander IDE updater payloads (skip standalone apps).
  if (!lower.includes('dev-commander') && !lower.includes('dev.commander') && !lower.includes('dev commander')) {
    return [];
  }

  if (lower.endsWith('.app.tar.gz')) {
    if (lower.includes('universal')) {
      return ['darwin-aarch64', 'darwin-x86_64'];
    }
    if (lower.includes('aarch64') || lower.includes('arm64')) {
      return ['darwin-aarch64'];
    }
    if (lower.includes('x64') || lower.includes('x86_64')) {
      return ['darwin-x86_64'];
    }
    return ['darwin-aarch64', 'darwin-x86_64'];
  }

  if (lower.endsWith('.nsis.zip') || lower.endsWith('-setup.exe')) {
    if (lower.includes('arm64') || lower.includes('aarch64')) {
      return ['windows-aarch64'];
    }
    return ['windows-x86_64'];
  }

  if (lower.endsWith('.appimage.tar.gz') || lower.endsWith('.appimage')) {
    if (lower.includes('aarch64') || lower.includes('arm64')) {
      return ['linux-aarch64'];
    }
    return ['linux-x86_64'];
  }

  return [];
}

/**
 * Normalizes a release asset filename to match GitHub Releases' automatic space-to-dot
 * asset normalization (e.g. `Dev Commander_1.0.0_universal.app.tar.gz` ->
 * `Dev.Commander_1.0.0_universal.app.tar.gz`).
 * @param {string} filename
 * @returns {string}
 */
export function normalizeGitHubAssetFilename(filename) {
  return String(filename ?? '').trim().replace(/\s+/g, '.');
}

/**
 * Builds the Tauri v2 updater JSON manifest object from an artifact directory.
 */
export function buildUpdaterManifest({
  version,
  tag,
  artifactsDir,
  notes,
  repo = DEFAULT_REPO,
  pubDate = new Date().toISOString(),
}) {
  const cleanVersion = String(version ?? '').trim().replace(/^v/i, '');
  if (!cleanVersion) {
    throw new Error('Manifest version must not be empty.');
  }
  const releaseTag = String(tag ?? `v${cleanVersion}`).trim();
  const baseUrl = `https://github.com/${repo}/releases/download/${encodeURIComponent(releaseTag)}`;

  const entries = fs.existsSync(artifactsDir)
    ? fs.readdirSync(artifactsDir).sort((a, b) => a.localeCompare(b))
    : [];

  const platforms = {};
  for (const name of entries) {
    if (name.endsWith('.sig')) continue;
    const sigPath = path.join(artifactsDir, `${name}.sig`);
    if (!fs.existsSync(sigPath)) continue;

    const signature = fs.readFileSync(sigPath, 'utf8').trim();
    if (!signature) continue;

    const keys = inferPlatformKeys(name);
    if (keys.length === 0) continue;

    const normalizedName = normalizeGitHubAssetFilename(name);
    const encodedFile = encodeURIComponent(normalizedName);
    for (const key of keys) {
      platforms[key] = {
        signature,
        url: `${baseUrl}/${encodedFile}`,
      };
    }
  }

  return {
    version: cleanVersion,
    notes: String(notes ?? '').trim(),
    pub_date: pubDate,
    platforms,
  };
}

function parseCliArgs(argv) {
  const opts = {
    version: '',
    tag: '',
    artifactsDir: '',
    notesFile: '',
    out: '',
    repo: DEFAULT_REPO,
  };
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === '--version' && argv[i + 1]) opts.version = argv[++i];
    else if (arg === '--tag' && argv[i + 1]) opts.tag = argv[++i];
    else if (arg === '--artifacts-dir' && argv[i + 1]) opts.artifactsDir = path.resolve(argv[++i]);
    else if (arg === '--notes-file' && argv[i + 1]) opts.notesFile = path.resolve(argv[++i]);
    else if (arg === '--out' && argv[i + 1]) opts.out = path.resolve(argv[++i]);
    else if (arg === '--repo' && argv[i + 1]) opts.repo = argv[++i];
  }
  return opts;
}

function main() {
  const opts = parseCliArgs(process.argv.slice(2));
  if (!opts.version || !opts.artifactsDir || !opts.out) {
    console.error(
      'Usage: node scripts/generate-updater-manifest.mjs --version <ver> --tag <tag> --artifacts-dir <dir> --out <latest.json> [--notes-file <file>]',
    );
    process.exit(1);
  }
  const notes = opts.notesFile && fs.existsSync(opts.notesFile)
    ? fs.readFileSync(opts.notesFile, 'utf8')
    : `Dev Commander ${opts.tag || `v${opts.version}`}`;
  const manifest = buildUpdaterManifest({
    version: opts.version,
    tag: opts.tag || `v${opts.version}`,
    artifactsDir: opts.artifactsDir,
    notes,
    repo: opts.repo,
  });

  const platformCount = Object.keys(manifest.platforms).length;
  if (platformCount === 0) {
    console.error(
      `Updater manifest generation FAILED: 0 signed Dev Commander updater artifacts found in ${opts.artifactsDir}.`,
    );
    process.exit(1);
  }
  fs.mkdirSync(path.dirname(opts.out), { recursive: true });
  fs.writeFileSync(opts.out, `${JSON.stringify(manifest, null, 2)}\n`, 'utf8');
  console.log(
    `Generated updater manifest ${opts.out} for v${manifest.version} (${platformCount} signed platform target(s)).`,
  );
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main();
}
