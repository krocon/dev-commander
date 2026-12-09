#!/usr/bin/env node
/**
 * Fail-closed verifier for Dev Commander's Tauri Auto-Updater Minisign public key.
 * Ensures `apps/ide/src-tauri/tauri.conf.json` (`plugins.updater.pubkey`) and
 * `crates/dc-core/src/updater.rs` (`DEFAULT_UPDATER_PUBKEY`) are non-empty,
 * identical, valid Ed25519 Minisign public keys, and NOT the repository placeholder key.
 */
import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

const PLACEHOLDER_KEY_ID_HEX = 'EFCDAB8967452301';

export function extractRustDefaultPubkey(rustSource) {
  const match = rustSource.match(/pub\s+const\s+DEFAULT_UPDATER_PUBKEY\s*:\s*&str\s*=\s*"([^"]*)"/);
  if (!match) {
    throw new Error('Could not find pub const DEFAULT_UPDATER_PUBKEY in crates/dc-core/src/updater.rs');
  }
  return match[1].trim();
}

export function decodeUpdaterPubkey(rawPubkey) {
  const trimmed = String(rawPubkey ?? '').trim();
  if (!trimmed) {
    throw new Error('Updater public key is empty.');
  }

  // Tauri stores the 2-line Minisign public key file Base64-encoded.
  const decodedText = trimmed.includes('untrusted comment:')
    ? trimmed
    : Buffer.from(trimmed, 'base64').toString('utf8');

  const lines = decodedText
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter((line) => line.length > 0);

  if (lines.length !== 2 || !lines[0].toLowerCase().startsWith('untrusted comment:')) {
    throw new Error(
      'Updater public key must decode to a 2-line Minisign public key ("untrusted comment: ..." + base64 key line).',
    );
  }

  const keyBox = Buffer.from(lines[1], 'base64');
  if (keyBox.length !== 42 || keyBox[0] !== 0x45 || keyBox[1] !== 0x64) {
    throw new Error(
      `Updater public key line is not a valid 42-byte Ed25519 Minisign box (got ${keyBox.length} bytes).`,
    );
  }

  // Minisign displays the 8-byte key ID in reverse byte order (little-endian hex).
  const keyIdHex = Buffer.from(keyBox.subarray(2, 10)).reverse().toString('hex').toUpperCase();
  return {
    comment: lines[0],
    keyLine: lines[1],
    keyIdHex,
    decodedText,
  };
}

export function validateUpdaterPubkeyPair(tauriPubkey, rustPubkey) {
  const normalizedTauri = String(tauriPubkey ?? '').trim();
  const normalizedRust = String(rustPubkey ?? '').trim();

  if (!normalizedTauri || !normalizedRust) {
    throw new Error('Both plugins.updater.pubkey and DEFAULT_UPDATER_PUBKEY must be non-empty.');
  }

  if (normalizedTauri !== normalizedRust) {
    throw new Error(
      'Updater public key mismatch between apps/ide/src-tauri/tauri.conf.json (plugins.updater.pubkey) and crates/dc-core/src/updater.rs (DEFAULT_UPDATER_PUBKEY).',
    );
  }

  const parsed = decodeUpdaterPubkey(normalizedTauri);
  const lowerText = `${parsed.decodedText}\n${normalizedTauri}`.toLowerCase();

  if (
    parsed.keyIdHex === PLACEHOLDER_KEY_ID_HEX ||
    lowerText.includes(PLACEHOLDER_KEY_ID_HEX.toLowerCase()) ||
    lowerText.includes('placeholder')
  ) {
    throw new Error(
      `Refusing release with placeholder updater public key (keyId=${parsed.keyIdHex}). Replace plugins.updater.pubkey and DEFAULT_UPDATER_PUBKEY with the owner's production Minisign public key first.`,
    );
  }

  return parsed;
}

export function checkRepositoryUpdaterPubkey(repoRoot) {
  const tauriConfPath = path.join(repoRoot, 'apps/ide/src-tauri/tauri.conf.json');
  const updaterRsPath = path.join(repoRoot, 'crates/dc-core/src/updater.rs');

  const tauriConf = JSON.parse(fs.readFileSync(tauriConfPath, 'utf8'));
  const tauriPubkey = tauriConf?.plugins?.updater?.pubkey ?? '';
  const rustSource = fs.readFileSync(updaterRsPath, 'utf8');
  const rustPubkey = extractRustDefaultPubkey(rustSource);

  return validateUpdaterPubkeyPair(tauriPubkey, rustPubkey);
}

const isCli =
  process.argv[1] && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href;

if (isCli) {
  const repoRoot = process.argv[2] ? path.resolve(process.argv[2]) : path.resolve(import.meta.dirname, '..');
  try {
    const parsed = checkRepositoryUpdaterPubkey(repoRoot);
    console.log(`Updater public key check PASSED (keyId=${parsed.keyIdHex}).`);
  } catch (err) {
    console.error(`::error::${err instanceof Error ? err.message : String(err)}`);
    process.exit(1);
  }
}
