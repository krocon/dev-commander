import { InjectionToken } from '@angular/core';

export type ShellKind = 'shell' | 'aiAgent';

export interface ShellProfile {
  readonly id: string;
  readonly label: string;
  readonly command: string;
  readonly args: readonly string[];
  readonly kind: ShellKind;
  readonly available: boolean;
  readonly custom?: boolean;
  readonly env?: Readonly<Record<string, string>>;
}

export interface CustomProfileSpec {
  readonly id: string;
  readonly label: string;
  readonly command: string;
  readonly args: readonly string[];
  readonly kind: ShellKind;
  readonly env?: Readonly<Record<string, string>>;
}

export type AnsiColor =
  | { readonly kind: 'palette'; readonly index: number }
  | { readonly kind: 'indexed'; readonly index: number }
  | { readonly kind: 'rgb'; readonly r: number; readonly g: number; readonly b: number };

export interface AnsiSpan {
  readonly text: string;
  readonly fg?: AnsiColor;
  readonly bg?: AnsiColor;
  readonly bold?: boolean;
  readonly dim?: boolean;
  readonly italic?: boolean;
  readonly underline?: boolean;
  readonly inverse?: boolean;
  readonly strikethrough?: boolean;
}

export type DetectedLinkKind = 'file' | 'url';

export interface DetectedLink {
  readonly kind: DetectedLinkKind;
  readonly text: string;
  readonly target: string;
  readonly line?: number;
  readonly column?: number;
  readonly start: number;
  readonly end: number;
}

export type ShellSignal = 'interrupt' | 'terminate';

export interface SpawnShellRequest {
  readonly profileId?: string;
  readonly command?: string;
  readonly args?: readonly string[];
  readonly cwd?: string;
  readonly cols?: number;
  readonly rows?: number;
  readonly env?: Readonly<Record<string, string>>;
}

export interface ShellSessionInfo {
  readonly sessionId: string;
  readonly profileId: string;
  readonly command: string;
  readonly cwd: string;
  readonly cols: number;
  readonly rows: number;
  readonly pid?: number;
}

export interface ShellOutputChunk {
  readonly sessionId: string;
  readonly seq: number;
  readonly raw: string;
  readonly spans: readonly AnsiSpan[];
  readonly detectedCwd?: string;
  readonly detectedTitle?: string;
  readonly links: readonly DetectedLink[];
  readonly exited: boolean;
  readonly exitCode?: number;
}

export interface ShellFileLinkEvent {
  readonly target: string;
  readonly line?: number;
  readonly column?: number;
  readonly cwd: string;
}

export interface ShellBackendApi {
  detectProfiles(
    customProfiles?: readonly CustomProfileSpec[],
    workspaceRoot?: string,
  ): Promise<ShellProfile[]>;
  spawnSession(
    request: SpawnShellRequest,
    onChunk: (chunk: ShellOutputChunk) => void,
  ): Promise<ShellSessionInfo>;
  writeInput(sessionId: string, data: string): Promise<void>;
  resizeSession(sessionId: string, cols: number, rows: number): Promise<void>;
  sendSignal(sessionId: string, signal: ShellSignal): Promise<void>;
  closeSession(sessionId: string): Promise<number | null>;
}

export const SHELL_BACKEND_API = new InjectionToken<ShellBackendApi>('DC_SHELL_BACKEND_API', {
  providedIn: 'root',
  factory: () => new InMemoryShellBackend(),
});

/**
 * Resolves an `AnsiColor` DTO into a CSS color value synchronized with `--term-ansi-0..15`.
 */
export function ansiColorToCss(color: AnsiColor | undefined): string | null {
  if (!color) {
    return null;
  }
  if (color.kind === 'palette') {
    const clamped = Math.max(0, Math.min(15, Math.trunc(color.index)));
    return `var(--term-ansi-${clamped})`;
  }
  if (color.kind === 'rgb') {
    return `rgb(${clampByte(color.r)}, ${clampByte(color.g)}, ${clampByte(color.b)})`;
  }
  // Indexed 256-color palette
  const idx = clampByte(color.index);
  if (idx < 16) {
    return `var(--term-ansi-${idx})`;
  }
  if (idx < 232) {
    const offset = idx - 16;
    const rLevel = Math.floor(offset / 36);
    const gLevel = Math.floor((offset % 36) / 6);
    const bLevel = offset % 6;
    const scale = (level: number): number => (level === 0 ? 0 : 55 + level * 40);
    return `rgb(${scale(rLevel)}, ${scale(gLevel)}, ${scale(bLevel)})`;
  }
  const gray = 8 + (idx - 232) * 10;
  return `rgb(${gray}, ${gray}, ${gray})`;
}

function clampByte(value: number): number {
  return Math.max(0, Math.min(255, Math.trunc(value)));
}

const URL_PATTERN = /https?:\/\/[^\s"'<>`]+/g;
const FILE_LOCATION_PATTERN =
  /(?:[A-Za-z]:\\|\/|\.{1,2}\/)?[A-Za-z0-9_.\-/\\]+\.(?:rs|tsx?|jsx?|mjs|cjs|html|css|scss|json|toml|md|ya?ml|sql|py|go|sh|xml)(?::(\d+)(?::(\d+))?|\((\d+),(\d+)\))/g;

/**
 * Detects clickable URLs and `path:line:col` / `path(line,col)` file links in plain terminal text.
 */
export function detectTerminalLinks(text: string): DetectedLink[] {
  const links: DetectedLink[] = [];
  const urlRanges: { start: number; end: number }[] = [];

  for (const match of text.matchAll(URL_PATTERN)) {
    if (match.index === undefined) {
      continue;
    }
    const cleaned = match[0].replace(/[.,;:)\]}!]+$/, '');
    if (cleaned.length <= 'http://'.length) {
      continue;
    }
    const start = match.index;
    const end = start + cleaned.length;
    urlRanges.push({ start, end });
    links.push({
      kind: 'url',
      text: cleaned,
      target: cleaned,
      start,
      end,
    });
  }

  for (const match of text.matchAll(FILE_LOCATION_PATTERN)) {
    if (match.index === undefined) {
      continue;
    }
    const full = match[0];
    const start = match.index;
    const end = start + full.length;
    if (urlRanges.some((range) => start < range.end && end > range.start)) {
      continue;
    }
    const colonLine = match[1];
    const colonCol = match[2];
    const parenLine = match[3];
    const parenCol = match[4];

    const line = Number.parseInt(colonLine ?? parenLine ?? '', 10);
    if (!Number.isFinite(line) || line <= 0) {
      continue;
    }
    const parsedCol = Number.parseInt(colonCol ?? parenCol ?? '', 10);
    const column = Number.isFinite(parsedCol) && parsedCol > 0 ? parsedCol : undefined;
    const target = full.replace(/(?::\d+(?::\d+)?|\(\d+,\d+\))$/, '');

    links.push({
      kind: 'file',
      text: full,
      target,
      line,
      column,
      start,
      end,
    });
  }

  links.sort((a, b) => a.start - b.start);
  return links;
}

const DEFAULT_BROWSER_PROFILES: readonly ShellProfile[] = [
  {
    id: 'zsh',
    label: 'Zsh (Local)',
    command: '/bin/zsh',
    args: ['-l'],
    kind: 'shell',
    available: true,
  },
  {
    id: 'bash',
    label: 'Bash',
    command: '/bin/bash',
    args: ['-l'],
    kind: 'shell',
    available: true,
  },
  {
    id: 'fish',
    label: 'Fish',
    command: 'fish',
    args: ['-l'],
    kind: 'shell',
    available: false,
  },
  {
    id: 'sh',
    label: 'POSIX sh',
    command: '/bin/sh',
    args: [],
    kind: 'shell',
    available: true,
  },
  {
    id: 'claude-code',
    label: 'Claude Code',
    command: 'claude',
    args: [],
    kind: 'aiAgent',
    available: true,
  },
  {
    id: 'gemini-cli',
    label: 'Gemini CLI',
    command: 'gemini',
    args: [],
    kind: 'aiAgent',
    available: true,
  },
  {
    id: 'codex-cli',
    label: 'ChatGPT / Codex CLI',
    command: 'codex',
    args: [],
    kind: 'aiAgent',
    available: true,
  },
  {
    id: 'gh-copilot',
    label: 'GitHub Copilot CLI',
    command: 'gh',
    args: ['copilot'],
    kind: 'aiAgent',
    available: true,
  },
];

interface SimulatedSession {
  readonly id: string;
  readonly profileId: string;
  readonly command: string;
  readonly isAiAgent: boolean;
  cwd: string;
  cols: number;
  rows: number;
  seq: number;
  closed: boolean;
  pendingLine: string;
  escapeBuffer: string;
  readonly history: string[];
  historyCursor: number;
  readonly onChunk: (chunk: ShellOutputChunk) => void;
}

const BUILTIN_SIM_COMMANDS: readonly string[] = [
  'help',
  'pwd',
  'cd',
  'ls',
  'echo',
  'cargo test',
  'spinner',
  'tsc',
  'clear',
  'fail',
  'exit',
];

/**
 * Interactive ANSI/VT100 browser & unit-test fallback implementing `ShellBackendApi` without Tauri.
 */
export class InMemoryShellBackend implements ShellBackendApi {
  private readonly sessions = new Map<string, SimulatedSession>();
  private nextId = 1;

  async detectProfiles(
    customProfiles: readonly CustomProfileSpec[] = [],
    _workspaceRoot?: string,
  ): Promise<ShellProfile[]> {
    const merged: ShellProfile[] = DEFAULT_BROWSER_PROFILES.map((p) => ({ ...p }));
    for (const spec of customProfiles) {
      const id = spec.id.trim();
      const command = spec.command.trim();
      if (!id || !command) {
        continue;
      }
      const profile: ShellProfile = {
        id,
        label: spec.label.trim() || id,
        command,
        args: [...spec.args],
        kind: spec.kind,
        available: true,
        custom: true,
        env: spec.env,
      };
      const existingIdx = merged.findIndex((p) => p.id === id);
      if (existingIdx >= 0) {
        merged[existingIdx] = profile;
      } else {
        merged.push(profile);
      }
    }
    return merged;
  }

  async spawnSession(
    request: SpawnShellRequest,
    onChunk: (chunk: ShellOutputChunk) => void,
  ): Promise<ShellSessionInfo> {
    const profileId = request.profileId?.trim() || 'zsh';
    const profile = DEFAULT_BROWSER_PROFILES.find((p) => p.id === profileId);
    const command = request.command?.trim() || profile?.command || '/bin/zsh';
    const cwd = request.cwd?.trim() || '/workspace/dev-commander';
    const cols = request.cols && request.cols > 0 ? request.cols : 120;
    const rows = request.rows && request.rows > 0 ? request.rows : 32;
    const isAiAgent =
      profile?.kind === 'aiAgent' ||
      ['claude', 'gemini', 'codex', 'gh'].includes(command.toLowerCase());

    const sessionId = `sim-pty-${this.nextId++}`;
    const session: SimulatedSession = {
      id: sessionId,
      profileId,
      command,
      isAiAgent,
      cwd,
      cols,
      rows,
      seq: 0,
      closed: false,
      pendingLine: '',
      escapeBuffer: '',
      history: [],
      historyCursor: 0,
      onChunk,
    };
    this.sessions.set(sessionId, session);

    if (isAiAgent) {
      const label = profile?.label ?? command;
      this.emitSpans(
        session,
        [
          {
            text: `[${label}]`,
            fg: { kind: 'palette', index: 13 },
            bold: true,
          },
          {
            text: ` connected in ${cwd}\n`,
            fg: { kind: 'palette', index: 2 },
          },
          {
            text: `Ask a question or run a task. Docs: https://github.com/krocon/dev-commander\n`,
            dim: true,
          },
        ],
        { detectedCwd: cwd, detectedTitle: label },
      );
    } else {
      this.emitSpans(
        session,
        [
          {
            text: `Dev Commander Shell`,
            fg: { kind: 'palette', index: 4 },
            bold: true,
          },
          {
            text: ` (${profile?.label ?? command}) - ${cwd}\n`,
            dim: true,
          },
          {
            text: `Type 'help', 'pwd', 'ls', 'echo <text>', 'cargo test', 'spinner', or 'clear'.\n`,
            fg: { kind: 'palette', index: 8 },
          },
        ],
        { detectedCwd: cwd, detectedTitle: profile?.label ?? 'Local' },
      );
    }
    this.emitPrompt(session);

    return {
      sessionId,
      profileId,
      command,
      cwd,
      cols,
      rows,
      pid: 4000 + this.nextId,
    };
  }

  async writeInput(sessionId: string, data: string): Promise<void> {
    const session = this.sessions.get(sessionId);
    if (!session || session.closed || data.length === 0) {
      return;
    }

    let i = 0;
    while (i < data.length && !session.closed) {
      const ch = data[i];

      if (session.escapeBuffer.length > 0) {
        session.escapeBuffer += ch;
        if (session.escapeBuffer === '\x1b[A') {
          session.escapeBuffer = '';
          this.recallHistory(session, -1);
        } else if (session.escapeBuffer === '\x1b[B') {
          session.escapeBuffer = '';
          this.recallHistory(session, 1);
        } else if (session.escapeBuffer.length >= 3 || (ch >= '@' && ch <= '~')) {
          session.escapeBuffer = '';
        }
        i += 1;
        continue;
      }

      if (ch === '\x1b') {
        session.escapeBuffer = ch;
        i += 1;
        continue;
      }

      if (ch === '\x03') {
        // Ctrl+C
        session.pendingLine = '';
        session.historyCursor = session.history.length;
        this.emitRaw(session, '^C\r\n');
        this.emitPrompt(session);
        i += 1;
        continue;
      }

      if (ch === '\x04') {
        // Ctrl+D
        if (session.pendingLine.length === 0) {
          session.closed = true;
          this.emitSpans(session, [{ text: '\nlogout\n', dim: true }]);
          this.emitExit(session, 0);
          return;
        }
        i += 1;
        continue;
      }

      if (ch === '\x0c') {
        // Ctrl+L clear screen
        this.emitRaw(session, '\x1b[2J\x1b[H');
        this.emitPrompt(session, session.pendingLine);
        i += 1;
        continue;
      }

      if (ch === '\x7f' || ch === '\x08') {
        // Backspace
        if (session.pendingLine.length > 0) {
          session.pendingLine = session.pendingLine.slice(0, -1);
          this.emitRaw(session, '\x08 \x08');
        }
        i += 1;
        continue;
      }

      if (ch === '\t') {
        // Tab completion for built-in browser commands
        const prefix = session.pendingLine.trimStart();
        if (prefix.length > 0) {
          const match = BUILTIN_SIM_COMMANDS.find(
            (cmd) => cmd.startsWith(prefix) && cmd.length > prefix.length,
          );
          if (match) {
            const suffix = match.slice(prefix.length);
            session.pendingLine += suffix;
            this.emitRaw(session, suffix);
          }
        }
        i += 1;
        continue;
      }

      if (ch === '\r' || ch === '\n') {
        if (ch === '\r' && data[i + 1] === '\n') {
          i += 1;
        }
        const submitted = session.pendingLine.trim();
        session.pendingLine = '';
        this.emitRaw(session, '\r\n');
        if (submitted.length > 0) {
          session.history.push(submitted);
        }
        session.historyCursor = session.history.length;
        this.executeLine(session, submitted);
        if (!session.closed) {
          this.emitPrompt(session);
        }
        i += 1;
        continue;
      }

      // Printable character run (batch echo for pasted/programmatic input)
      let end = i + 1;
      while (
        end < data.length &&
        data.charCodeAt(end) >= 0x20 &&
        data[end] !== '\x7f' &&
        data[end] !== '\x1b'
      ) {
        end += 1;
      }
      const chunkText = data.slice(i, end);
      session.pendingLine += chunkText;
      this.emitRaw(session, chunkText);
      i = end;
    }
  }

  async resizeSession(sessionId: string, cols: number, rows: number): Promise<void> {
    const session = this.sessions.get(sessionId);
    if (!session || session.closed) {
      return;
    }
    session.cols = Math.max(1, Math.trunc(cols));
    session.rows = Math.max(1, Math.trunc(rows));
  }

  async sendSignal(sessionId: string, signal: ShellSignal): Promise<void> {
    const session = this.sessions.get(sessionId);
    if (!session || session.closed) {
      return;
    }
    if (signal === 'interrupt') {
      session.pendingLine = '';
      session.historyCursor = session.history.length;
      this.emitSpans(session, [{ text: '^C\n', fg: { kind: 'palette', index: 1 }, bold: true }]);
      this.emitPrompt(session);
      return;
    }
    session.closed = true;
    this.emitExit(session, 143);
  }

  async closeSession(sessionId: string): Promise<number | null> {
    const session = this.sessions.get(sessionId);
    if (!session) {
      return null;
    }
    session.closed = true;
    this.sessions.delete(sessionId);
    return 0;
  }

  private recallHistory(session: SimulatedSession, delta: -1 | 1): void {
    if (session.history.length === 0) {
      return;
    }
    const next = Math.max(0, Math.min(session.history.length, session.historyCursor + delta));
    session.historyCursor = next;
    session.pendingLine = session.history[next] ?? '';
    this.emitRaw(session, '\r\x1b[K');
    this.emitPrompt(session, session.pendingLine);
  }

  private emitPrompt(session: SimulatedSession, draft = ''): void {
    const promptPrefix = session.isAiAgent ? 'agent> ' : `${shortDirName(session.cwd)} % `;
    const colorCode = session.isAiAgent ? '1;35' : '1;36';
    const raw = `\x1b[${colorCode}m${promptPrefix}\x1b[0m${draft}`;
    session.seq += 1;
    session.onChunk({
      sessionId: session.id,
      seq: session.seq,
      raw,
      spans: [],
      links: [],
      exited: false,
    });
  }

  private emitRaw(session: SimulatedSession, raw: string): void {
    session.seq += 1;
    session.onChunk({
      sessionId: session.id,
      seq: session.seq,
      raw,
      spans: [],
      links: [],
      exited: false,
    });
  }

  private executeLine(session: SimulatedSession, line: string): void {
    if (!line) {
      return;
    }

    if (session.isAiAgent && line !== 'exit' && line !== 'clear') {
      this.emitSpans(session, [
        { text: 'agent> ', fg: { kind: 'palette', index: 13 }, bold: true },
        {
          text: `Analyzed "${line}" in ${session.cwd}. See crates/dc-shell/src/pty.rs:148:5\n`,
        },
      ]);
      return;
    }

    if (line === 'help') {
      this.emitSpans(session, [
        { text: 'Built-in browser shell commands:\n', bold: true },
        { text: '  help        ', fg: { kind: 'palette', index: 2 } },
        { text: 'Show this help\n' },
        { text: '  pwd         ', fg: { kind: 'palette', index: 2 } },
        { text: 'Print active working directory\n' },
        { text: '  cd <dir>    ', fg: { kind: 'palette', index: 2 } },
        { text: 'Change working directory (emits OSC-7 update)\n' },
        { text: '  ls          ', fg: { kind: 'palette', index: 2 } },
        { text: 'List workspace entries\n' },
        { text: '  echo <msg>  ', fg: { kind: 'palette', index: 2 } },
        { text: 'Print text\n' },
        { text: '  cargo test  ', fg: { kind: 'palette', index: 2 } },
        { text: 'Run sample Cargo/TS diagnostic output with clickable file links\n' },
        { text: '  spinner     ', fg: { kind: 'palette', index: 2 } },
        { text: 'Demonstrate carriage-return (\\r) progress overwrite\n' },
        { text: '  clear       ', fg: { kind: 'palette', index: 2 } },
        { text: 'Clear terminal scrollback\n' },
        { text: '  exit        ', fg: { kind: 'palette', index: 2 } },
        { text: 'Exit current session\n' },
      ]);
      return;
    }

    if (line === 'pwd') {
      this.emitSpans(session, [{ text: `${session.cwd}\n` }], { detectedCwd: session.cwd });
      return;
    }

    if (line.startsWith('cd ')) {
      const target = line.slice(3).trim();
      if (target === '..') {
        const idx = session.cwd.lastIndexOf('/');
        session.cwd = idx > 0 ? session.cwd.slice(0, idx) : '/';
      } else if (target.startsWith('/')) {
        session.cwd = target;
      } else if (target) {
        session.cwd = `${session.cwd.replace(/\/$/, '')}/${target}`;
      }
      this.emitSpans(
        session,
        [{ text: `cwd -> ${session.cwd}\n`, fg: { kind: 'palette', index: 6 } }],
        { detectedCwd: session.cwd },
      );
      return;
    }

    if (line === 'ls' || line.startsWith('ls ')) {
      this.emitSpans(session, [
        {
          text: 'apps/  crates/  docs/  packages/  ',
          fg: { kind: 'palette', index: 4 },
          bold: true,
        },
        { text: 'AGENTS.md  Cargo.toml  package.json\n' },
      ]);
      return;
    }

    if (line === 'spinner') {
      this.emitRaw(
        session,
        '\x1b[36mCompiling\x1b[0m [=>  ] 25%\r\x1b[36mCompiling\x1b[0m [===>] 75%\r\x1b[1;32mFinished\x1b[0m  [====] 100%\r\n',
      );
      return;
    }

    if (line === 'clear') {
      session.seq += 1;
      session.onChunk({
        sessionId: session.id,
        seq: session.seq,
        raw: '\x1b[2J\x1b[H',
        spans: [],
        links: [],
        exited: false,
      });
      return;
    }

    if (line.startsWith('echo ')) {
      this.emitSpans(session, [{ text: `${line.slice(5)}\n` }]);
      return;
    }

    if (line === 'cargo test' || line === 'tsc' || line === 'vitest' || line === 'demo-links') {
      this.emitSpans(session, [
        { text: '   Compiling ', fg: { kind: 'palette', index: 2 }, bold: true },
        { text: 'dc-shell v0.1.0\n' },
        { text: 'warning: ', fg: { kind: 'palette', index: 3 }, bold: true },
        { text: 'sample diagnostic\n' },
        { text: '  --> crates/dc-shell/src/pty.rs:42:13\n', fg: { kind: 'palette', index: 6 } },
        {
          text: 'TS2322 at packages/shell-console/src/shell-console.component.ts:24:5\n',
          fg: { kind: 'palette', index: 1 },
        },
        { text: 'Docs: https://docs.rs/portable-pty/0.9.0/portable_pty/\n', dim: true },
        { text: 'test result: ok. ', fg: { kind: 'palette', index: 10 }, bold: true },
        { text: '14 passed; 0 failed\n' },
      ]);
      return;
    }

    if (line === 'exit' || /^exit\s+\d+$/.test(line)) {
      const code = line.includes(' ') ? Number.parseInt(line.split(/\s+/)[1] ?? '0', 10) : 0;
      session.closed = true;
      this.emitSpans(session, [{ text: `Process exited with code ${code}\n`, dim: true }]);
      this.emitExit(session, Number.isFinite(code) ? code : 0);
      return;
    }

    if (line === 'false' || line === 'fail') {
      const msg = 'error: command failed with non-zero exit status (exit code 1)\n';
      const spans: AnsiSpan[] = [{ text: msg, fg: { kind: 'palette', index: 1 }, bold: true }];
      session.seq += 1;
      session.onChunk({
        sessionId: session.id,
        seq: session.seq,
        raw: spansToAnsiRaw(spans),
        spans,
        links: [],
        exited: false,
        exitCode: 1,
      });
      return;
    }

    this.emitSpans(session, [
      { text: `${line}: `, fg: { kind: 'palette', index: 3 } },
      { text: `executed in browser simulation (type 'help' for built-ins)\n`, dim: true },
    ]);
  }

  private emitSpans(
    session: SimulatedSession,
    spans: readonly AnsiSpan[],
    extra?: { detectedCwd?: string; detectedTitle?: string },
  ): void {
    const plain = spans.map((s) => s.text).join('');
    session.seq += 1;
    session.onChunk({
      sessionId: session.id,
      seq: session.seq,
      raw: spansToAnsiRaw(spans),
      spans,
      detectedCwd: extra?.detectedCwd,
      detectedTitle: extra?.detectedTitle,
      links: detectTerminalLinks(plain),
      exited: false,
    });
  }

  private emitExit(session: SimulatedSession, exitCode: number): void {
    session.seq += 1;
    session.onChunk({
      sessionId: session.id,
      seq: session.seq,
      raw: '',
      spans: [],
      links: [],
      exited: true,
      exitCode,
    });
  }
}

function spansToAnsiRaw(spans: readonly AnsiSpan[]): string {
  let out = '';
  for (const span of spans) {
    const codes: string[] = [];
    if (span.bold) {
      codes.push('1');
    }
    if (span.dim) {
      codes.push('2');
    }
    if (span.italic) {
      codes.push('3');
    }
    if (span.underline) {
      codes.push('4');
    }
    if (span.inverse) {
      codes.push('7');
    }
    if (span.strikethrough) {
      codes.push('9');
    }
    if (span.fg) {
      codes.push(ansiColorToSgr(span.fg, false));
    }
    if (span.bg) {
      codes.push(ansiColorToSgr(span.bg, true));
    }
    const textCrLf = span.text.replace(/\r?\n/g, '\r\n');
    if (codes.length > 0) {
      out += `\x1b[${codes.join(';')}m${textCrLf}\x1b[0m`;
    } else {
      out += textCrLf;
    }
  }
  return out;
}

function ansiColorToSgr(color: AnsiColor, isBg: boolean): string {
  if (color.kind === 'palette') {
    const idx = Math.max(0, Math.min(15, Math.trunc(color.index)));
    if (idx < 8) {
      return String((isBg ? 40 : 30) + idx);
    }
    return String((isBg ? 100 : 90) + (idx - 8));
  }
  if (color.kind === 'indexed') {
    return `${isBg ? 48 : 38};5;${clampByte(color.index)}`;
  }
  return `${isBg ? 48 : 38};2;${clampByte(color.r)};${clampByte(color.g)};${clampByte(color.b)}`;
}

function shortDirName(path: string): string {
  const clean = path.replace(/\/+$/, '');
  const idx = clean.lastIndexOf('/');
  return idx >= 0 ? clean.slice(idx + 1) || '/' : clean;
}
