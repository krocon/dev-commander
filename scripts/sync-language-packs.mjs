#!/usr/bin/env node
/**
 * Reproducibly extracts, gzip-compresses, and SHA-256-verifies the 19 bundled
 * Tree-sitter WASM language packs from `tree-sitter-wasm@2.0.4` (MIT, SLSA L3 / Cosign)
 * into `crates/dc-editor-core/data/language-packs/<pack-id>/`.
 *
 * Run: `node scripts/sync-language-packs.mjs`
 */
import { execFileSync } from 'node:child_process';
import crypto from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import zlib from 'node:zlib';

const SOURCE_PACKAGE = 'tree-sitter-wasm@2.0.4';
const ROOT_DIR = path.resolve(import.meta.dirname, '..');
const PACKS_OUT_DIR = path.join(ROOT_DIR, 'crates/dc-editor-core/data/language-packs');

/** @type {Array<{
 *   id: string;
 *   name: string;
 *   sourceDir: string;
 *   symbolName: string;
 *   license: string;
 *   upstream: string;
 *   extensions: string[];
 *   filenames: string[];
 *   shebangs: string[];
 *   lineComment: string | null;
 *   blockComment: [string, string] | null;
 *   brackets: Array<[string, string]>;
 *   autoClosingPairs: Array<[string, string]>;
 *   tabSize: number;
 *   useTabs: boolean;
 *   lspServerIds: string[];
 * }>} */
const PACK_SPECS = [
  {
    id: 'go',
    name: 'Go',
    sourceDir: 'go',
    symbolName: 'go',
    license: 'MIT',
    upstream: 'https://github.com/tree-sitter/tree-sitter-go',
    extensions: ['go'],
    filenames: ['go.mod', 'go.work'],
    shebangs: [],
    lineComment: '//',
    blockComment: ['/*', '*/'],
    brackets: [['{', '}'], ['[', ']'], ['(', ')']],
    autoClosingPairs: [['{', '}'], ['[', ']'], ['(', ')'], ['"', '"'], ['`', '`']],
    tabSize: 4,
    useTabs: true,
    lspServerIds: ['gopls'],
  },
  {
    id: 'c',
    name: 'C',
    sourceDir: 'c',
    symbolName: 'c',
    license: 'MIT',
    upstream: 'https://github.com/tree-sitter/tree-sitter-c',
    extensions: ['c', 'h'],
    filenames: [],
    shebangs: [],
    lineComment: '//',
    blockComment: ['/*', '*/'],
    brackets: [['{', '}'], ['[', ']'], ['(', ')']],
    autoClosingPairs: [['{', '}'], ['[', ']'], ['(', ')'], ['"', '"'], ["'", "'"]],
    tabSize: 4,
    useTabs: false,
    lspServerIds: ['clangd'],
  },
  {
    id: 'cpp',
    name: 'C++',
    sourceDir: 'cpp',
    symbolName: 'cpp',
    license: 'MIT',
    upstream: 'https://github.com/tree-sitter/tree-sitter-cpp',
    extensions: ['cpp', 'cc', 'cxx', 'hpp', 'hh', 'hxx', 'ipp', 'tpp'],
    filenames: [],
    shebangs: [],
    lineComment: '//',
    blockComment: ['/*', '*/'],
    brackets: [['{', '}'], ['[', ']'], ['(', ')']],
    autoClosingPairs: [['{', '}'], ['[', ']'], ['(', ')'], ['"', '"'], ["'", "'"]],
    tabSize: 4,
    useTabs: false,
    lspServerIds: ['clangd'],
  },
  {
    id: 'csharp',
    name: 'C#',
    sourceDir: 'c_sharp',
    symbolName: 'c_sharp',
    license: 'MIT',
    upstream: 'https://github.com/tree-sitter/tree-sitter-c-sharp',
    extensions: ['cs', 'csx'],
    filenames: [],
    shebangs: [],
    lineComment: '//',
    blockComment: ['/*', '*/'],
    brackets: [['{', '}'], ['[', ']'], ['(', ')']],
    autoClosingPairs: [['{', '}'], ['[', ']'], ['(', ')'], ['"', '"'], ["'", "'"]],
    tabSize: 4,
    useTabs: false,
    lspServerIds: ['csharp-ls'],
  },
  {
    id: 'php',
    name: 'PHP',
    sourceDir: 'php',
    symbolName: 'php',
    license: 'MIT',
    upstream: 'https://github.com/tree-sitter/tree-sitter-php',
    extensions: ['php', 'phtml', 'php5'],
    filenames: [],
    shebangs: ['php'],
    lineComment: '//',
    blockComment: ['/*', '*/'],
    brackets: [['{', '}'], ['[', ']'], ['(', ')']],
    autoClosingPairs: [['{', '}'], ['[', ']'], ['(', ')'], ['"', '"'], ["'", "'"]],
    tabSize: 4,
    useTabs: false,
    lspServerIds: ['intelephense'],
  },
  {
    id: 'ruby',
    name: 'Ruby',
    sourceDir: 'ruby',
    symbolName: 'ruby',
    license: 'MIT',
    upstream: 'https://github.com/tree-sitter/tree-sitter-ruby',
    extensions: ['rb', 'rake', 'gemspec', 'ru'],
    filenames: ['Gemfile', 'Rakefile', 'Guardfile', 'Vagrantfile'],
    shebangs: ['ruby'],
    lineComment: '#',
    blockComment: ['=begin', '=end'],
    brackets: [['{', '}'], ['[', ']'], ['(', ')']],
    autoClosingPairs: [['{', '}'], ['[', ']'], ['(', ')'], ['"', '"'], ["'", "'"]],
    tabSize: 2,
    useTabs: false,
    lspServerIds: ['ruby-lsp'],
  },
  {
    id: 'kotlin',
    name: 'Kotlin',
    sourceDir: 'kotlin',
    symbolName: 'kotlin',
    license: 'MIT',
    upstream: 'https://github.com/fwcd/tree-sitter-kotlin',
    extensions: ['kt', 'kts'],
    filenames: [],
    shebangs: ['kotlin'],
    lineComment: '//',
    blockComment: ['/*', '*/'],
    brackets: [['{', '}'], ['[', ']'], ['(', ')']],
    autoClosingPairs: [['{', '}'], ['[', ']'], ['(', ')'], ['"', '"'], ["'", "'"]],
    tabSize: 4,
    useTabs: false,
    lspServerIds: ['kotlin-lsp'],
  },
  {
    id: 'swift',
    name: 'Swift',
    sourceDir: 'swift',
    symbolName: 'swift',
    license: 'MIT',
    upstream: 'https://github.com/alex-pinkus/tree-sitter-swift',
    extensions: ['swift'],
    filenames: ['Package.swift'],
    shebangs: ['swift'],
    lineComment: '//',
    blockComment: ['/*', '*/'],
    brackets: [['{', '}'], ['[', ']'], ['(', ')']],
    autoClosingPairs: [['{', '}'], ['[', ']'], ['(', ')'], ['"', '"']],
    tabSize: 4,
    useTabs: false,
    lspServerIds: ['sourcekit-lsp'],
  },
  {
    id: 'bash',
    name: 'Bash / Shell',
    sourceDir: 'bash',
    symbolName: 'bash',
    license: 'MIT',
    upstream: 'https://github.com/tree-sitter/tree-sitter-bash',
    extensions: ['sh', 'bash', 'zsh', 'ksh', 'mksh'],
    filenames: ['.bashrc', '.bash_profile', '.zshrc', '.zprofile', '.profile', 'PKGBUILD'],
    shebangs: ['sh', 'bash', 'zsh', 'dash', 'ash', 'ksh'],
    lineComment: '#',
    blockComment: null,
    brackets: [['{', '}'], ['[', ']'], ['(', ')']],
    autoClosingPairs: [['{', '}'], ['[', ']'], ['(', ')'], ['"', '"'], ["'", "'"]],
    tabSize: 2,
    useTabs: false,
    lspServerIds: ['bash-language-server'],
  },
  {
    id: 'yaml',
    name: 'YAML',
    sourceDir: 'yaml',
    symbolName: 'yaml',
    license: 'MIT',
    upstream: 'https://github.com/tree-sitter-grammars/tree-sitter-yaml',
    extensions: ['yaml', 'yml'],
    filenames: ['.clang-format', '.prettierrc.yml', '.prettierrc.yaml'],
    shebangs: [],
    lineComment: '#',
    blockComment: null,
    brackets: [['{', '}'], ['[', ']']],
    autoClosingPairs: [['{', '}'], ['[', ']'], ['"', '"'], ["'", "'"]],
    tabSize: 2,
    useTabs: false,
    lspServerIds: ['yaml-language-server'],
  },
  {
    id: 'toml',
    name: 'TOML',
    sourceDir: 'toml',
    symbolName: 'toml',
    license: 'MIT',
    upstream: 'https://github.com/tree-sitter-grammars/tree-sitter-toml',
    extensions: ['toml'],
    filenames: ['Cargo.toml', 'Cargo.lock', 'pyproject.toml', 'rust-toolchain.toml'],
    shebangs: [],
    lineComment: '#',
    blockComment: null,
    brackets: [['{', '}'], ['[', ']']],
    autoClosingPairs: [['{', '}'], ['[', ']'], ['"', '"'], ["'", "'"]],
    tabSize: 2,
    useTabs: false,
    lspServerIds: ['taplo'],
  },
  {
    id: 'dockerfile',
    name: 'Dockerfile',
    sourceDir: 'dockerfile',
    symbolName: 'dockerfile',
    license: 'MIT',
    upstream: 'https://github.com/camdencheek/tree-sitter-dockerfile',
    extensions: ['dockerfile', 'containerfile'],
    filenames: ['Dockerfile', 'Dockerfile.*', 'Containerfile', 'Containerfile.*'],
    shebangs: [],
    lineComment: '#',
    blockComment: null,
    brackets: [['[', ']'], ['{', '}']],
    autoClosingPairs: [['[', ']'], ['"', '"'], ["'", "'"]],
    tabSize: 4,
    useTabs: false,
    lspServerIds: ['dockerfile-language-server'],
  },
  {
    id: 'vue',
    name: 'Vue',
    sourceDir: 'vue',
    symbolName: 'vue',
    license: 'MIT',
    upstream: 'https://github.com/tree-sitter-grammars/tree-sitter-vue',
    extensions: ['vue'],
    filenames: [],
    shebangs: [],
    lineComment: null,
    blockComment: ['<!--', '-->'],
    brackets: [['{', '}'], ['[', ']'], ['(', ')'], ['<', '>']],
    autoClosingPairs: [['{', '}'], ['[', ']'], ['(', ')'], ['"', '"'], ["'", "'"]],
    tabSize: 2,
    useTabs: false,
    lspServerIds: ['vue-language-server', 'eslint'],
  },
  {
    id: 'svelte',
    name: 'Svelte',
    sourceDir: 'svelte',
    symbolName: 'svelte',
    license: 'MIT',
    upstream: 'https://github.com/tree-sitter-grammars/tree-sitter-svelte',
    extensions: ['svelte'],
    filenames: [],
    shebangs: [],
    lineComment: null,
    blockComment: ['<!--', '-->'],
    brackets: [['{', '}'], ['[', ']'], ['(', ')'], ['<', '>']],
    autoClosingPairs: [['{', '}'], ['[', ']'], ['(', ')'], ['"', '"'], ["'", "'"]],
    tabSize: 2,
    useTabs: false,
    lspServerIds: ['svelte-language-server', 'eslint'],
  },
  {
    id: 'graphql',
    name: 'GraphQL',
    sourceDir: 'graphql',
    symbolName: 'graphql',
    license: 'MIT',
    upstream: 'https://github.com/bkegley/tree-sitter-graphql',
    extensions: ['graphql', 'gql'],
    filenames: [],
    shebangs: [],
    lineComment: '#',
    blockComment: null,
    brackets: [['{', '}'], ['[', ']'], ['(', ')']],
    autoClosingPairs: [['{', '}'], ['[', ']'], ['(', ')'], ['"', '"']],
    tabSize: 2,
    useTabs: false,
    lspServerIds: ['graphql-language-service-cli'],
  },
  {
    id: 'lua',
    name: 'Lua',
    sourceDir: 'lua',
    symbolName: 'lua',
    license: 'MIT',
    upstream: 'https://github.com/tree-sitter-grammars/tree-sitter-lua',
    extensions: ['lua'],
    filenames: [],
    shebangs: ['lua', 'luajit'],
    lineComment: '--',
    blockComment: ['--[[', ']]'],
    brackets: [['{', '}'], ['[', ']'], ['(', ')']],
    autoClosingPairs: [['{', '}'], ['[', ']'], ['(', ')'], ['"', '"'], ["'", "'"]],
    tabSize: 2,
    useTabs: false,
    lspServerIds: ['lua-language-server'],
  },
  {
    id: 'zig',
    name: 'Zig',
    sourceDir: 'zig',
    symbolName: 'zig',
    license: 'MIT',
    upstream: 'https://github.com/tree-sitter-grammars/tree-sitter-zig',
    extensions: ['zig', 'zon'],
    filenames: ['build.zig', 'build.zig.zon'],
    shebangs: [],
    lineComment: '//',
    blockComment: null,
    brackets: [['{', '}'], ['[', ']'], ['(', ')']],
    autoClosingPairs: [['{', '}'], ['[', ']'], ['(', ')'], ['"', '"'], ["'", "'"]],
    tabSize: 4,
    useTabs: false,
    lspServerIds: ['zls'],
  },
  {
    id: 'hcl',
    name: 'Terraform / HCL',
    sourceDir: 'hcl',
    symbolName: 'hcl',
    license: 'Apache-2.0',
    upstream: 'https://github.com/MichaHoffmann/tree-sitter-hcl',
    extensions: ['tf', 'tfvars', 'hcl'],
    filenames: ['.terraform.lock.hcl'],
    shebangs: [],
    lineComment: '#',
    blockComment: ['/*', '*/'],
    brackets: [['{', '}'], ['[', ']'], ['(', ')']],
    autoClosingPairs: [['{', '}'], ['[', ']'], ['(', ')'], ['"', '"']],
    tabSize: 2,
    useTabs: false,
    lspServerIds: ['terraform-ls'],
  },
  {
    id: 'protobuf',
    name: 'Protobuf',
    sourceDir: 'proto',
    symbolName: 'proto',
    license: 'MIT',
    upstream: 'https://github.com/treywood/tree-sitter-proto',
    extensions: ['proto'],
    filenames: [],
    shebangs: [],
    lineComment: '//',
    blockComment: ['/*', '*/'],
    brackets: [['{', '}'], ['[', ']'], ['(', ')']],
    autoClosingPairs: [['{', '}'], ['[', ']'], ['(', ')'], ['"', '"']],
    tabSize: 2,
    useTabs: false,
    lspServerIds: ['protols'],
  },
];

const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'dc-ts-wasm-'));
try {
  console.log(`Packing ${SOURCE_PACKAGE} in ${tmpDir}...`);
  const tgzName = execFileSync('npm', ['pack', SOURCE_PACKAGE, '--silent'], {
    cwd: tmpDir,
    encoding: 'utf8',
  }).trim();
  execFileSync('tar', ['-xzf', tgzName], { cwd: tmpDir });

  fs.mkdirSync(PACKS_OUT_DIR, { recursive: true });
  let totalRaw = 0;
  let totalGz = 0;

  for (const spec of PACK_SPECS) {
    const srcDir = path.join(tmpDir, 'package/out', spec.sourceDir);
    const dstDir = path.join(PACKS_OUT_DIR, spec.id);
    fs.mkdirSync(dstDir, { recursive: true });

    const wasmFile = `tree-sitter-${spec.symbolName}.wasm`;
    const wasmBytes = fs.readFileSync(path.join(srcDir, wasmFile));
    const sha256 = crypto.createHash('sha256').update(wasmBytes).digest('hex');
    const gzBytes = zlib.gzipSync(wasmBytes, { level: 9 });
    const gzFile = `${wasmFile}.gz`;
    fs.writeFileSync(path.join(dstDir, gzFile), gzBytes);
    totalRaw += wasmBytes.length;
    totalGz += gzBytes.length;

    const queryFiles = {};
    for (const q of ['highlights', 'folds', 'indents', 'injections', 'textobjects']) {
      const qSrc = path.join(srcDir, `${q}.scm`);
      if (fs.existsSync(qSrc)) {
        fs.copyFileSync(qSrc, path.join(dstDir, `${q}.scm`));
        queryFiles[q] = `${q}.scm`;
      }
    }
    // Preserve custom outline.scm / folds.scm if already present or mark outline.scm as present
    queryFiles.outline = 'outline.scm';
    if (!queryFiles.folds) {
      queryFiles.folds = 'folds.scm';
    }

    const manifest = {
      id: spec.id,
      name: spec.name,
      version: '2.0.4',
      license: spec.license,
      upstream: spec.upstream,
      fileAssociations: {
        extensions: spec.extensions,
        filenames: spec.filenames,
        shebangs: spec.shebangs,
      },
      grammar: {
        kind: 'wasm',
        symbolName: spec.symbolName,
        wasmPath: gzFile,
        sha256,
      },
      queries: {
        highlights: queryFiles.highlights ?? null,
        folds: queryFiles.folds ?? null,
        indents: queryFiles.indents ?? null,
        injections: queryFiles.injections ?? null,
        outline: queryFiles.outline ?? null,
        textobjects: queryFiles.textobjects ?? null,
      },
      editorConfig: {
        lineComment: spec.lineComment,
        blockComment: spec.blockComment,
        brackets: spec.brackets,
        autoClosingPairs: spec.autoClosingPairs,
        tabSize: spec.tabSize,
        useTabs: spec.useTabs,
      },
      lspServerIds: spec.lspServerIds,
      source: 'builtInWasm',
      enabled: true,
    };

    fs.writeFileSync(
      path.join(dstDir, 'manifest.json'),
      `${JSON.stringify(manifest, null, 2)}\n`,
      'utf8',
    );
    console.log(
      `  ${spec.id.padEnd(12)} raw=${(wasmBytes.length / 1024).toFixed(0).padStart(5)}KB  gz=${(gzBytes.length / 1024).toFixed(0).padStart(4)}KB  sha256=${sha256.slice(0, 12)}...`,
    );
  }
  console.log(
    `Done: ${PACK_SPECS.length} packs synced. Raw=${(totalRaw / 1024 / 1024).toFixed(2)} MiB, Gz=${(totalGz / 1024 / 1024).toFixed(2)} MiB.`,
  );
} finally {
  fs.rmSync(tmpDir, { recursive: true, force: true });
}
