import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

/**
 * System clipboard access from the E2E process with the platform's own tools (macOS
 * `pbcopy`/`pbpaste`, Windows PowerShell `Set-Clipboard`/`Get-Clipboard -Raw`, Linux `wl-copy` /
 * `wl-paste` on Wayland or `xclip` on X11). `null` when no tool exists (e.g. Linux without
 * xclip); callers must then annotate the skipped step instead of skipping silently.
 */
export interface SystemClipboardTool {
  readonly name: string;
  read(): string;
  /** Writes `text` exactly (CRLF preserved); an empty string empties the clipboard. */
  write(text: string): void;
}

function onPath(cmd: string): boolean {
  try {
    execFileSync('which', [cmd], { stdio: 'ignore' });
    return true;
  } catch {
    return false;
  }
}

/** pbcopy/pbpaste pick the text encoding from the locale; without one they use MacRoman. */
const UTF8_ENV = { ...process.env, LANG: 'en_US.UTF-8', LC_CTYPE: 'en_US.UTF-8' };

const run = (cmd: string, args: string[], input?: string): string =>
  execFileSync(cmd, args, {
    env: UTF8_ENV,
    encoding: 'utf8',
    timeout: 10_000,
    input,
    stdio: [input === undefined ? 'ignore' : 'pipe', 'pipe', 'ignore'],
  });

/** Writers fork a selection owner on X11/Wayland: never wait on its stdout. */
const feed = (cmd: string, args: string[], input: string): void => {
  execFileSync(cmd, args, {
    env: UTF8_ENV,
    timeout: 10_000,
    input,
    stdio: ['pipe', 'ignore', 'ignore'],
  });
};

function powershell(script: string): string {
  return run('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', script]);
}

export function systemClipboardTool(): SystemClipboardTool | null {
  if (process.platform === 'darwin') {
    return {
      name: 'pbcopy/pbpaste',
      read: () => run('pbpaste', []),
      write: (text) => {
        feed('pbcopy', [], text);
      },
    };
  }
  if (process.platform === 'win32') {
    return {
      name: 'PowerShell Set-Clipboard/Get-Clipboard',
      read: () =>
        powershell('$t = Get-Clipboard -Raw; if ($null -ne $t) { [Console]::Out.Write($t) }'),
      write: (text) => {
        if (text.length === 0) {
          powershell('Set-Clipboard -Value $null');
          return;
        }
        // Through a UTF-8 file so line endings and non-ASCII text arrive unchanged.
        const file = path.join(fs.mkdtempSync(path.join(os.tmpdir(), 'dc-clip-')), 'clip.txt');
        fs.writeFileSync(file, text, 'utf8');
        try {
          powershell(
            `Set-Clipboard -Value ([IO.File]::ReadAllText('${file.replace(/'/g, "''")}', [Text.Encoding]::UTF8))`,
          );
        } finally {
          fs.rmSync(path.dirname(file), { recursive: true, force: true });
        }
      },
    };
  }
  if (process.env['WAYLAND_DISPLAY'] && onPath('wl-copy') && onPath('wl-paste')) {
    return {
      name: 'wl-copy/wl-paste',
      read: () => {
        try {
          return run('wl-paste', ['--no-newline']);
        } catch {
          return '';
        }
      },
      write: (text) => {
        if (text.length === 0) feed('wl-copy', ['--clear'], '');
        else feed('wl-copy', [], text);
      },
    };
  }
  if (process.env['DISPLAY'] && onPath('xclip')) {
    return {
      name: 'xclip',
      read: () => {
        try {
          return run('xclip', ['-selection', 'clipboard', '-o']);
        } catch {
          return '';
        }
      },
      write: (text) => {
        feed('xclip', ['-selection', 'clipboard', '-i'], text);
      },
    };
  }
  return null;
}
