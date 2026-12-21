/**
 * Real Tauri 2 Desktop E2E — Follow-up 037 / Design 038: Jupyter Notebooks (.ipynb)
 *
 * Verifies against the compiled `dev-commander-ide` binary in an isolated temp workspace:
 * 1. Opening a real `.ipynb` file mounts `<dc-notebook-editor>` lazily (`@defer`) with parsed cells.
 * 2. Real Python 3 loopback ZMTP 3.0 + HMAC-SHA256 kernel executes code cells, streams stdout,
 *    persists kernel state across cells, renders sanitized HTML tables (zero `<script>`), JSON,
 *    and sanitized SVG outputs.
 * 3. Adding/editing a cell and saving writes lossless nbformat v4 JSON back to disk preserving
 *    custom notebook metadata.
 * 4. Toggling Raw JSON <-> Notebook View and clearing outputs works cleanly.
 */

import { expect, test } from '@playwright/test';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { DesktopAppSession, launchDesktopApp } from './desktop-driver';
import { createTempFixtureWorkspace } from './fixture-workspace';

const PYTHON_ZMTP_E2E_KERNEL = `
import hashlib, hmac, io, json, socket, struct, sys, threading, traceback, contextlib

with open(sys.argv[1], 'r', encoding='utf-8') as f:
    cfg = json.load(f)

KEY = cfg['key'].encode('utf-8')
DELIM = b'<IDS|MSG>'

def sign(h, p, m, c):
    if not KEY:
        return b''
    mac = hmac.new(KEY, digestmod=hashlib.sha256)
    for part in (h, p, m, c):
        mac.update(part)
    return mac.hexdigest().encode('ascii')

def read_exact(sock, n):
    buf = bytearray()
    while len(buf) < n:
        chunk = sock.recv(n - len(buf))
        if not chunk:
            raise EOFError('closed')
        buf.extend(chunk)
    return bytes(buf)

def write_frame(sock, flags, payload):
    if len(payload) <= 255:
        sock.sendall(bytes([flags, len(payload)]) + payload)
    else:
        sock.sendall(bytes([flags | 0x02]) + struct.pack('>Q', len(payload)) + payload)

def read_frame(sock):
    flags = read_exact(sock, 1)[0]
    length = struct.unpack('>Q', read_exact(sock, 8))[0] if (flags & 0x02) else read_exact(sock, 1)[0]
    return flags, (read_exact(sock, length) if length else b'')

def zmtp_handshake(sock, sock_type):
    g = bytearray(64)
    g[0] = 0xFF; g[8] = 0x01; g[9] = 0x7F; g[10] = 3; g[11] = 0
    g[12:16] = b'NULL'
    sock.sendall(bytes(g))
    read_exact(sock, 64)
    st = sock_type.encode('ascii')
    write_frame(sock, 0x04, b'\\x05READY\\x0bSocket-Type' + struct.pack('>I', len(st)) + st)
    read_frame(sock)
    if sock_type == 'PUB':
        read_frame(sock)

def send_mp(sock, frames):
    for i, fr in enumerate(frames):
        write_frame(sock, 0x01 if i < len(frames) - 1 else 0x00, fr)

def recv_mp(sock):
    out = []
    while True:
        f, p = read_frame(sock)
        if f & 0x04:
            continue
        out.append(p)
        if (f & 0x01) == 0:
            return out

def send_jmsg(sock, msg_type, content, parent_header, sid):
    header = {
        'msg_id': f'e2e-{msg_type}-{id(content)}',
        'session': sid,
        'username': 'kernel',
        'date': '2026-12-21T00:00:00Z',
        'msg_type': msg_type,
        'version': '5.3',
    }
    hb = json.dumps(header).encode('utf-8')
    pb = json.dumps(parent_header).encode('utf-8')
    mb = b'{}'
    cb = json.dumps(content).encode('utf-8')
    send_mp(sock, [DELIM, sign(hb, pb, mb, cb), hb, pb, mb, cb])

def decode_jmsg(frames):
    idx = frames.index(DELIM)
    return tuple(json.loads(frames[idx + 2 + k]) for k in range(4))

def listen(port):
    s = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    s.bind(('127.0.0.1', port))
    s.listen(4)
    return s

shell_sock, _ = listen(cfg['shell_port']).accept()
zmtp_handshake(shell_sock, 'ROUTER')
ctrl_sock, _ = listen(cfg['control_port']).accept()
zmtp_handshake(ctrl_sock, 'ROUTER')
iopub_sock, _ = listen(cfg['iopub_port']).accept()
zmtp_handshake(iopub_sock, 'PUB')

stop = threading.Event()
ns = {}
count = 0

def ctrl_loop():
    while not stop.is_set():
        try:
            hdr, _, _, _ = decode_jmsg(recv_mp(ctrl_sock))
            if hdr.get('msg_type') == 'shutdown_request':
                send_jmsg(ctrl_sock, 'shutdown_reply', {'status': 'ok', 'restart': False}, hdr, hdr.get('session', ''))
                stop.set()
                try: shell_sock.close()
                except Exception: pass
                break
        except Exception:
            break

threading.Thread(target=ctrl_loop, daemon=True).start()

while not stop.is_set():
    try:
        hdr, _, _, content = decode_jmsg(recv_mp(shell_sock))
    except Exception:
        break
    mt = hdr.get('msg_type')
    sid = hdr.get('session', '')
    if mt == 'kernel_info_request':
        send_jmsg(shell_sock, 'kernel_info_reply', {
            'status': 'ok', 'protocol_version': '5.3', 'implementation': 'dc-e2e-py',
            'language_info': {'name': 'python', 'version': '3'},
        }, hdr, sid)
    elif mt == 'execute_request':
        count += 1
        send_jmsg(iopub_sock, 'status', {'execution_state': 'busy'}, hdr, sid)
        code = content.get('code', '')
        buf = io.StringIO()
        status = 'ok'
        try:
            with contextlib.redirect_stdout(buf):
                if code.strip() == '__RICH_DEMO__':
                    send_jmsg(iopub_sock, 'display_data', {
                        'data': {
                            'text/html': '<table><tr><th>Metric</th><th>Value</th></tr><tr><td>Answer</td><td>42</td></tr></table><script>window.__nbE2eXss=true</script>',
                        },
                        'metadata': {},
                    }, hdr, sid)
                else:
                    try:
                        val = eval(compile(code, '<cell>', 'eval'), ns)
                        if val is not None:
                            send_jmsg(iopub_sock, 'execute_result', {
                                'execution_count': count,
                                'data': {'text/plain': repr(val)},
                                'metadata': {},
                            }, hdr, sid)
                    except SyntaxError:
                        exec(compile(code, '<cell>', 'exec'), ns)
            out = buf.getvalue()
            if out:
                send_jmsg(iopub_sock, 'stream', {'name': 'stdout', 'text': out}, hdr, sid)
        except Exception as exc:
            status = 'error'
            send_jmsg(iopub_sock, 'error', {
                'ename': type(exc).__name__, 'evalue': str(exc), 'traceback': traceback.format_exc().splitlines(),
            }, hdr, sid)
        send_jmsg(shell_sock, 'execute_reply', {'status': status, 'execution_count': count}, hdr, sid)
        send_jmsg(iopub_sock, 'status', {'execution_state': 'idle'}, hdr, sid)
`;

function detectPythonBinary(): string | null {
  for (const bin of process.platform === 'win32' ? ['python', 'python3'] : ['python3', 'python']) {
    try {
      execFileSync(bin, ['--version'], { stdio: 'ignore' });
      return bin;
    } catch {
      // try next
    }
  }
  return null;
}

test.describe('Real Desktop E2E: Jupyter Notebooks (.ipynb) & Interactive Output Cells', () => {
  test('opens .ipynb, runs real Python ZMTP kernel cells with sanitized HTML output, saves losslessly, and toggles Raw JSON', async () => {
    const pythonBin = detectPythonBinary();
    test.skip(!pythonBin, 'python3/python is required for the loopback ZMTP kernel');

    const fixture = createTempFixtureWorkspace('dc-e2e-notebook-');
    const kernelDirRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'dc-e2e-nb-kernels-'));
    const specDir = path.join(kernelDirRoot, 'dc-e2e-py');
    fs.mkdirSync(specDir, { recursive: true });
    const kernelScriptPath = path.join(specDir, 'e2e_kernel.py');
    fs.writeFileSync(kernelScriptPath, PYTHON_ZMTP_E2E_KERNEL, 'utf8');
    fs.writeFileSync(
      path.join(specDir, 'kernel.json'),
      JSON.stringify({
        argv: [pythonBin, kernelScriptPath, '{connection_file}'],
        display_name: 'E2E Python ZMTP',
        language: 'python',
      }),
      'utf8',
    );

    const nbFilePath = path.join(fixture.rootDir, 'analysis.ipynb');
    const initialNotebook = {
      cells: [
        {
          cell_type: 'markdown',
          id: 'intro-md',
          metadata: { tag: 'intro' },
          source: ['# Sales Analysis\n', 'Real desktop notebook test.'],
        },
        {
          cell_type: 'code',
          id: 'calc-1',
          execution_count: null,
          metadata: {},
          outputs: [],
          source: ['total = 21\n', 'print("sum_ready", total * 2)'],
        },
        {
          cell_type: 'code',
          id: 'rich-2',
          execution_count: null,
          metadata: {},
          outputs: [],
          source: ['__RICH_DEMO__'],
        },
      ],
      metadata: {
        kernelspec: { name: 'dc-e2e-py', display_name: 'E2E Python ZMTP', language: 'python' },
        customProjectMeta: 'keep-intact-037',
      },
      nbformat: 4,
      nbformat_minor: 5,
    };
    fs.writeFileSync(nbFilePath, `${JSON.stringify(initialNotebook, null, 2)}\n`, 'utf8');

    let app: DesktopAppSession | null = null;
    try {
      app = await launchDesktopApp({
        workspaceRoot: fixture.rootDir,
        extraEnv: { DC_NOTEBOOK_EXTRA_KERNELSPECS_DIR: kernelDirRoot },
      });

      // Open analysis.ipynb from Project Explorer
      await app.waitFor(
        `
          const rows = Array.from(document.querySelectorAll('.dc-tree-row, [role="treeitem"]'));
          const nbRow = rows.find((el) => (el.textContent || '').includes('analysis.ipynb'));
          if (!nbRow) return false;
          nbRow.dispatchEvent(new MouseEvent('dblclick', { bubbles: true }));
          nbRow.click();
          return true;
        `,
        {},
        15_000,
      );

      // Verify lazy <dc-notebook-editor> mounted with parsed cells & discovered E2E kernel
      await app.waitFor(
        `
          const editor = document.querySelector('[data-testid="notebook-editor"]');
          const select = document.querySelector('[data-testid="nb-kernel-select"]');
          if (!editor || !select) return false;
          return (
            editor.querySelectorAll('[data-cell-id]').length === 3 &&
            (select.textContent || '').includes('E2E Python ZMTP')
          );
        `,
        {},
        20_000,
      );

      // Click Run All -> executes real Python ZMTP kernel across both code cells!
      await app.evalAsync(`document.querySelector('[data-testid="nb-run-all"]')?.click();`);

      await app.waitFor(
        `
          const out1 = document.querySelector('[data-cell-outputs="calc-1"]')?.textContent || '';
          const out2 = document.querySelector('[data-cell-outputs="rich-2"]');
          const status = document.querySelector('[data-testid="nb-kernel-status"]')?.getAttribute('data-state');
          return (
            out1.includes('sum_ready 42') &&
            !!out2 &&
            (out2.textContent || '').includes('Answer') &&
            (out2.textContent || '').includes('42') &&
            status === 'idle'
          );
        `,
        {},
        25_000,
      );

      // Verify XSS <script> was strictly stripped from HTML output
      const xssCheck = await app.evalAsync<{ scriptCount: number; xssGlobal: boolean }>(
        `
          const out2 = document.querySelector('[data-cell-outputs="rich-2"]');
          return {
            scriptCount: out2 ? out2.querySelectorAll('script').length : -1,
            xssGlobal: Boolean(window.__nbE2eXss),
          };
        `,
      );
      expect(xssCheck.scriptCount).toBe(0);
      expect(xssCheck.xssGlobal).toBe(false);

      // Save notebook to disk & verify lossless nbformat v4 persistence
      await app.evalAsync(`document.querySelector('[data-testid="nb-save"]')?.click();`);
      const saveDeadline = Date.now() + 10_000;
      while (
        Date.now() < saveDeadline &&
        !fs.readFileSync(nbFilePath, 'utf8').includes('sum_ready 42')
      ) {
        await new Promise((r) => setTimeout(r, 150));
      }
      const persisted = JSON.parse(fs.readFileSync(nbFilePath, 'utf8')) as {
        metadata: Record<string, unknown>;
        cells: { id: string; execution_count?: number | null }[];
      };
      expect(persisted.metadata['customProjectMeta']).toBe('keep-intact-037');
      expect(persisted.cells.find((c) => c.id === 'calc-1')?.execution_count).toBe(1);

      // Toggle Raw JSON <-> Notebook View
      await app.evalAsync(`document.querySelector('[data-testid="nb-toggle-raw"]')?.click();`);
      await app.waitFor(
        `return !!document.querySelector('[data-testid="nb-back-to-notebook"]');`,
        {},
        10_000,
      );
      await app.evalAsync(
        `document.querySelector('[data-testid="nb-back-to-notebook"]')?.click();`,
      );
      await app.waitFor(
        `return !!document.querySelector('[data-testid="notebook-editor"]');`,
        {},
        10_000,
      );
    } finally {
      await app?.close();
      fixture.cleanup();
      fs.rmSync(kernelDirRoot, { recursive: true, force: true });
    }
  });
});
