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

test('extractReleaseNotesForVersion succeeds against real repository CHANGELOG.md for 1.0.0', () => {
  const repoRoot = path.resolve(import.meta.dirname, '..');
  const changelog = fs.readFileSync(path.join(repoRoot, 'CHANGELOG.md'), 'utf8');
  const notes = extractReleaseNotesForVersion(changelog, '1.0.0');
  assert.match(notes, /^## \[1\.0\.0\]/);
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
  const sbom = generateCycloneDxSbom(repoRoot, '2026-12-09T16:00:00Z');
  assert.equal(sbom.bomFormat, 'CycloneDX');
  assert.equal(sbom.specVersion, '1.5');
  assert.equal(sbom.metadata.component.version, '1.0.0');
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
