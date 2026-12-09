#!/usr/bin/env node
/**
 * Extracts release notes for a single target version from CHANGELOG.md.
 *
 * Usage:
 *   node scripts/extract-release-notes.mjs --version 1.0.0 [--changelog CHANGELOG.md] [--out release-notes.md]
 *
 * Exits with code 1 if the requested version heading (`## [1.0.0]` or `## 1.0.0`) is missing
 * or its body is empty. Never falls back to dumping the entire CHANGELOG.md.
 */

import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

function escapeRegex(value) {
  return value.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

/**
 * Extracts ONLY the markdown section for `version` (with or without leading `v`).
 * @param {string} changelogContent
 * @param {string} rawVersion
 * @returns {string}
 */
export function extractReleaseNotesForVersion(changelogContent, rawVersion) {
  const normalized = String(rawVersion ?? '').trim().replace(/^v/i, '');
  if (!normalized) {
    throw new Error('Target version must not be empty.');
  }

  const lines = changelogContent.replace(/\r\n/g, '\n').split('\n');
  const headingPattern = new RegExp(
    `^##\\s+\\[?v?${escapeRegex(normalized)}\\]?(?:\\s+-\\s+.*|\\s*)$`,
  );

  let startIndex = -1;
  for (let i = 0; i < lines.length; i += 1) {
    if (headingPattern.test(lines[i].trim())) {
      startIndex = i;
      break;
    }
  }

  if (startIndex === -1) {
    throw new Error(`Version "${normalized}" was not found in CHANGELOG.md.`);
  }

  let endIndex = lines.length;
  for (let i = startIndex + 1; i < lines.length; i += 1) {
    if (/^##\s+/.test(lines[i].trim())) {
      endIndex = i;
      break;
    }
  }

  const sectionLines = lines.slice(startIndex, endIndex);
  const bodyLines = sectionLines.slice(1).join('\n').trim();
  if (!bodyLines) {
    throw new Error(`Release notes section for version "${normalized}" is empty.`);
  }

  return `${sectionLines.join('\n').trim()}\n`;
}

function parseCliArgs(argv) {
  let version = '';
  let changelogPath = path.resolve(import.meta.dirname, '..', 'CHANGELOG.md');
  let outPath = '';

  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === '--version' && argv[i + 1]) {
      version = argv[++i];
    } else if (arg === '--changelog' && argv[i + 1]) {
      changelogPath = path.resolve(argv[++i]);
    } else if (arg === '--out' && argv[i + 1]) {
      outPath = path.resolve(argv[++i]);
    }
  }

  if (!version) {
    const rootPkg = JSON.parse(
      fs.readFileSync(path.resolve(import.meta.dirname, '..', 'package.json'), 'utf8'),
    );
    version = rootPkg.version;
  }

  return { version, changelogPath, outPath };
}

function main() {
  const { version, changelogPath, outPath } = parseCliArgs(process.argv.slice(2));
  const changelogContent = fs.readFileSync(changelogPath, 'utf8');
  const extracted = extractReleaseNotesForVersion(changelogContent, version);

  if (outPath) {
    fs.mkdirSync(path.dirname(outPath), { recursive: true });
    fs.writeFileSync(outPath, extracted, 'utf8');
    console.log(
      `Extracted release notes for v${version.replace(/^v/i, '')} -> ${outPath} (${extracted.length} bytes).`,
    );
  } else {
    process.stdout.write(extracted);
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main();
}
