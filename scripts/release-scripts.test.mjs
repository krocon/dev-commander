import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';
import { extractReleaseNotesForVersion } from './extract-release-notes.mjs';
import {
  buildUpdaterManifest,
  normalizeGitHubAssetFilename,
} from './generate-updater-manifest.mjs';
import { generateCycloneDxSbom } from './generate-sbom.mjs';
import { validateUpdaterPubkeyPair } from './check-updater-pubkey.mjs';

test('extractReleaseNotesForVersion extracts ONLY the requested version from CHANGELOG.md', () => {
  const sampleChangelog = [
    '# Changelog',
    '',
    '## [1.1.0] - 2026-12-15',
    '',
    '- Added signed auto-updater',
    '- Added scrubbed crash reports',
    '',
    '## [1.0.0] - 2026-12-07',
    '',
    '- Initial 1.0 release',
  ].join('\n');

  const v110 = extractReleaseNotesForVersion(sampleChangelog, 'v1.1.0');
  assert.match(v110, /## \[1\.1\.0\] - 2026-12-15/);
  assert.match(v110, /Added signed auto-updater/);
  assert.doesNotMatch(v110, /Initial 1\.0 release/);
  assert.doesNotMatch(v110, /# Changelog/);

  const v100 = extractReleaseNotesForVersion(sampleChangelog, '1.0.0');
  assert.match(v100, /Initial 1\.0 release/);
  assert.doesNotMatch(v100, /Added signed auto-updater/);

  assert.throws(
    () => extractReleaseNotesForVersion(sampleChangelog, '9.9.9'),
    /not found in CHANGELOG\.md/i,
  );
});

test('extractReleaseNotesForVersion succeeds against real repository CHANGELOG.md for workspace version', () => {
  const repoRoot = path.resolve(import.meta.dirname, '..');
  const rootPkg = JSON.parse(fs.readFileSync(path.join(repoRoot, 'package.json'), 'utf8'));
  const changelog = fs.readFileSync(path.join(repoRoot, 'CHANGELOG.md'), 'utf8');
  const notes = extractReleaseNotesForVersion(changelog, rootPkg.version);
  const escaped = rootPkg.version.replaceAll('.', '\\.');
  assert.match(notes, new RegExp(`^## \\[${escaped}\\]`));
  assert.doesNotMatch(notes, /^# Changelog/m);
});

test('buildUpdaterManifest generates Tauri v2 latest.json for all signed platforms', () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'dc-manifest-test-'));
  try {
    const artifacts = [
      'Dev.Commander_1.0.0_universal.app.tar.gz',
      'Dev.Commander_1.0.0_x64-setup.exe',
      'Dev.Commander_1.0.0_arm64-setup.exe',
      'Dev.Commander_1.0.0_amd64.AppImage',
      'Dev.Commander_1.0.0_aarch64.AppImage',
      'Super-Editor_1.0.0_universal.app.tar.gz',
    ];
    for (const file of artifacts) {
      fs.writeFileSync(path.join(dir, file), 'binary');
      fs.writeFileSync(path.join(dir, `${file}.sig`), `SIG_${file}`);
    }

    const manifest = buildUpdaterManifest({
      version: '1.0.0',
      tag: 'v1.0.0',
      artifactsDir: dir,
      notes: '## [1.0.0]\n- Release notes',
      pubDate: '2026-12-09T16:00:00Z',
    });

    assert.equal(manifest.version, '1.0.0');
    assert.deepEqual(Object.keys(manifest.platforms).sort(), [
      'darwin-aarch64',
      'darwin-x86_64',
      'linux-aarch64',
      'linux-x86_64',
      'windows-aarch64',
      'windows-x86_64',
    ]);
    assert.equal(
      manifest.platforms['darwin-aarch64'].signature,
      'SIG_Dev.Commander_1.0.0_universal.app.tar.gz',
    );
    assert.match(
      manifest.platforms['linux-aarch64'].url,
      /^https:\/\/github\.com\/krocon\/dev-commander\/releases\/download\/v1\.0\.0\//,
    );
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('generateCycloneDxSbom produces valid CycloneDX 1.5 JSON for Cargo.lock and pnpm-lock.yaml', () => {
  const repoRoot = path.resolve(import.meta.dirname, '..');
  const rootPkg = JSON.parse(fs.readFileSync(path.join(repoRoot, 'package.json'), 'utf8'));
  const sbom = generateCycloneDxSbom(repoRoot, '2026-12-09T16:00:00Z');
  assert.equal(sbom.bomFormat, 'CycloneDX');
  assert.equal(sbom.specVersion, '1.5');
  assert.equal(sbom.metadata.component.version, rootPkg.version);
  assert.ok(sbom.components.some((c) => c.purl.startsWith('pkg:cargo/')));
  assert.ok(sbom.components.some((c) => c.purl.startsWith('pkg:npm/')));
});

test('buildUpdaterManifest normalizes spaces to dots for GitHub Release URLs (never %20)', () => {
  assert.equal(
    normalizeGitHubAssetFilename('Dev Commander_1.0.0_universal.app.tar.gz'),
    'Dev.Commander_1.0.0_universal.app.tar.gz',
  );

  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'dc-manifest-spaces-'));
  try {
    const spaced = 'Dev Commander.app.tar.gz';
    fs.writeFileSync(path.join(dir, spaced), 'binary');
    fs.writeFileSync(path.join(dir, `${spaced}.sig`), 'SIG_SPACED');

    const manifest = buildUpdaterManifest({
      version: '1.0.0',
      tag: 'v1.0.0',
      artifactsDir: dir,
      notes: 'notes',
      pubDate: '2026-12-09T16:00:00Z',
    });

    const darwinUrl = manifest.platforms['darwin-aarch64'].url;
    assert.ok(darwinUrl.endsWith('/Dev.Commander.app.tar.gz'), `unexpected url: ${darwinUrl}`);
    assert.ok(!darwinUrl.includes('%20'), `url must not contain %20: ${darwinUrl}`);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test('generate-updater-manifest CLI fails closed (exit != 0) when platformCount === 0', () => {
  const emptyDir = fs.mkdtempSync(path.join(os.tmpdir(), 'dc-manifest-empty-'));
  const outFile = path.join(emptyDir, 'latest.json');
  try {
    const scriptPath = path.resolve(import.meta.dirname, 'generate-updater-manifest.mjs');
    const res = spawnSync(
      process.execPath,
      [
        scriptPath,
        '--version',
        '1.0.0',
        '--tag',
        'v1.0.0',
        '--artifacts-dir',
        emptyDir,
        '--out',
        outFile,
      ],
      { encoding: 'utf8' },
    );
    assert.notEqual(res.status, 0, 'CLI must exit non-zero when 0 signed platforms are present');
    assert.match(res.stderr, /0 signed Dev Commander updater artifacts/i);
    assert.equal(fs.existsSync(outFile), false);
  } finally {
    fs.rmSync(emptyDir, { recursive: true, force: true });
  }
});

test('check-updater-pubkey CLI fails closed against a tree carrying the placeholder key EFCDAB8967452301', () => {
  // Build a minimal fixture tree with the former repository placeholder key ID in both files.
  const keyBox = Buffer.alloc(42);
  keyBox[0] = 0x45; // 'E'
  keyBox[1] = 0x64; // 'd'
  Buffer.from('0123456789abcdef', 'hex').copy(keyBox, 2); // keyId little-endian -> EFCDAB8967452301
  Buffer.alloc(32, 0x42).copy(keyBox, 10);
  const rawMinisign = `untrusted comment: minisign public key EFCDAB8967452301\n${keyBox.toString('base64')}\n`;
  const placeholderPubkey = Buffer.from(rawMinisign, 'utf8').toString('base64');

  const fixtureRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'dc-updater-pubkey-'));
  try {
    const tauriConfDir = path.join(fixtureRoot, 'apps/ide/src-tauri');
    const dcCoreSrcDir = path.join(fixtureRoot, 'crates/dc-core/src');
    fs.mkdirSync(tauriConfDir, { recursive: true });
    fs.mkdirSync(dcCoreSrcDir, { recursive: true });
    fs.writeFileSync(
      path.join(tauriConfDir, 'tauri.conf.json'),
      JSON.stringify({ plugins: { updater: { pubkey: placeholderPubkey } } }),
    );
    fs.writeFileSync(
      path.join(dcCoreSrcDir, 'updater.rs'),
      `pub const DEFAULT_UPDATER_PUBKEY: &str = "${placeholderPubkey}";\n`,
    );

    const scriptPath = path.resolve(import.meta.dirname, 'check-updater-pubkey.mjs');
    const res = spawnSync(process.execPath, [scriptPath, fixtureRoot], { encoding: 'utf8' });
    assert.notEqual(
      res.status,
      0,
      'check-updater-pubkey.mjs MUST fail closed (exit != 0) when the placeholder key is present',
    );
    assert.match(res.stderr, /EFCDAB8967452301|placeholder/i);
  } finally {
    fs.rmSync(fixtureRoot, { recursive: true, force: true });
  }
});

test('check-updater-pubkey CLI passes against the repository production updater public key', () => {
  const repoRoot = path.resolve(import.meta.dirname, '..');
  const scriptPath = path.resolve(import.meta.dirname, 'check-updater-pubkey.mjs');
  const res = spawnSync(process.execPath, [scriptPath, repoRoot], { encoding: 'utf8' });
  assert.equal(res.status, 0, `check-updater-pubkey.mjs must pass for the repository key: ${res.stderr}`);
  assert.match(res.stdout, /Updater public key check PASSED/);
});

test('validateUpdaterPubkeyPair accepts a genuine non-placeholder Ed25519 Minisign key and rejects mismatches', () => {
  // Construct a valid 42-byte Ed25519 Minisign public key box with a real non-placeholder key ID.
  const keyBox = Buffer.alloc(42);
  keyBox[0] = 0x45; // 'E'
  keyBox[1] = 0x64; // 'd'
  Buffer.from('1122334455667788', 'hex').copy(keyBox, 2); // keyId little-endian -> 8877665544332211
  Buffer.alloc(32, 0x42).copy(keyBox, 10);
  const rawMinisign = `untrusted comment: minisign public key 8877665544332211\n${keyBox.toString('base64')}\n`;
  const tauriEncoded = Buffer.from(rawMinisign, 'utf8').toString('base64');

  const parsed = validateUpdaterPubkeyPair(tauriEncoded, tauriEncoded);
  assert.equal(parsed.keyIdHex, '8877665544332211');

  assert.throws(
    () => validateUpdaterPubkeyPair(tauriEncoded, 'different-key'),
    /mismatch/i,
  );
});

test('release.yml configures symmetric Windows Authenticode signing, verification, and always() PFX cleanup for x64 and arm64', () => {
  const repoRoot = path.resolve(import.meta.dirname, '..');
  const workflowPath = path.join(repoRoot, '.github', 'workflows', 'release.yml');
  const workflow = fs.readFileSync(workflowPath, 'utf8');

  // 1. Both Windows x64 and Windows ARM64 targets must be present in the release matrix.
  assert.match(workflow, /os:\s*windows-latest[\s\S]*?target:\s*x86_64-pc-windows-msvc[\s\S]*?cli_platform:\s*windows-x64/);
  assert.match(workflow, /os:\s*windows-11-arm[\s\S]*?target:\s*aarch64-pc-windows-msvc[\s\S]*?cli_platform:\s*windows-arm64/);

  // 2. Signing preparation applies to all Windows runners (covering both x64 and arm64),
  // signs inner dc.exe + wires Tauri signCommand for inner binaries & installers with SHA-256 + RFC 3161 TSA.
  assert.match(workflow, /name:\s*Prepare Windows Authenticode signing & sign dc\.exe \(optional\)/);
  assert.match(workflow, /if:\s*runner\.os == 'Windows' && inputs\.dry_run != true/);
  assert.match(workflow, /WINDOWS_CERTIFICATE:\s*\$\{\{\s*secrets\.WINDOWS_CERTIFICATE\s*\}\}/);
  assert.match(workflow, /WINDOWS_CERTIFICATE_PASSWORD:\s*\$\{\{\s*secrets\.WINDOWS_CERTIFICATE_PASSWORD\s*\}\}/);
  assert.match(workflow, /\/fd SHA256 \/tr http:\/\/timestamp\.digicert\.com \/td SHA256/);
  assert.match(workflow, /\/fd SHA256 \/tr http:\/\/timestamp\.sectigo\.com \/td SHA256/);
  assert.match(workflow, /signCommand\s*=/);
  assert.match(workflow, /WINDOWS_SIGNING_ENABLED=false/);
  assert.match(workflow, /Status:\s*\*\*Unsigned\*\*/);

  // 3. Post-sign verification validates inner binaries + MSI/NSIS installers via Get-AuthenticodeSignature & signtool verify.
  assert.match(workflow, /name:\s*Verify Windows Authenticode signatures \(or report unsigned build\)/);
  assert.match(workflow, /Get-AuthenticodeSignature\s+-FilePath/);
  assert.match(workflow, /\$sig\.Status\s+-ne\s+'Valid'/);
  assert.match(workflow, /\$null\s+-eq\s+\$sig\.TimeStamperCertificate/);
  assert.match(workflow, /verify \/pa \/v/);
  assert.match(workflow, /sha256/i);
  assert.match(workflow, /dev-commander-ide\.exe/);
  assert.match(workflow, /dc\.exe/);

  // 4. Temporary PFX and helper scripts MUST be removed in an `if: always()` step on Windows.
  assert.match(
    workflow,
    /name:\s*Clean up temporary Windows Authenticode signing files[\s\S]*?if:\s*always\(\)\s*&&\s*runner\.os == 'Windows'[\s\S]*?dev-commander-win-cert\.pfx[\s\S]*?Remove-Item/,
  );

  // 5. Production signing guide exists and documents both Windows targets and verification commands.
  const signingDocPath = path.join(repoRoot, 'docs', 'windows-signing.md');
  assert.equal(fs.existsSync(signingDocPath), true, 'docs/windows-signing.md must exist');
  const signingDoc = fs.readFileSync(signingDocPath, 'utf8');
  assert.match(signingDoc, /windows-latest/);
  assert.match(signingDoc, /windows-11-arm/);
  assert.match(signingDoc, /Get-AuthenticodeSignature/);
  assert.match(signingDoc, /signtool verify \/pa \/v/);
  assert.match(signingDoc, /WINDOWS_CERTIFICATE/);
  assert.match(signingDoc, /http:\/\/timestamp\.digicert\.com/);
});
