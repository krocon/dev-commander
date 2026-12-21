import { ComponentRef } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import {
  NOTEBOOK_BACKEND_API,
  NotebookBackendApi,
  NotebookDocumentDto,
  NotebookEditorComponent,
  NotebookExecutionResultDto,
  NotebookKernelSpecDto,
  NotebookOutputDto,
  NotebookOutputRendererComponent,
  NotebookSessionInfoDto,
  NotebookStreamEventDto,
  buildSafeRasterDataUri,
  parseAnsiSegments,
  parseNotebookJson,
  serializeNotebookJson,
} from '@dev-commander/super-editor/notebook';

const SAMPLE_NOTEBOOK_JSON = JSON.stringify(
  {
    cells: [
      {
        cell_type: 'markdown',
        id: 'md-1',
        metadata: { keepTag: 'yes' },
        source: ['# Notebook Title\n', 'Intro paragraph'],
      },
      {
        cell_type: 'code',
        id: 'code-1',
        execution_count: null,
        metadata: {},
        outputs: [],
        source: ['x = 21\n', 'x * 2'],
      },
    ],
    metadata: {
      kernelspec: { name: 'python3', display_name: 'Python 3', language: 'python' },
      customMeta: { preserved: true },
    },
    extraRootField: 'stay-intact',
    nbformat: 4,
    nbformat_minor: 5,
  },
  null,
  2,
);

function createFakeDesktopNotebookBackend(
  overrides?: Partial<NotebookBackendApi>,
): NotebookBackendApi {
  const kernel: NotebookKernelSpecDto = {
    id: 'extra:python3',
    name: 'python3',
    displayName: 'Python 3 (Test)',
    language: 'python',
    argv: ['python3', '-m', 'ipykernel_launcher', '-f', '{connection_file}'],
    env: {},
    specDir: '/tmp/kernels/python3',
    source: 'customExtraDir',
    workspaceLocal: false,
  };
  let savedDoc: NotebookDocumentDto | null = null;
  let execCount = 0;

  return {
    isBrowserFake: false,
    loadNotebook: async (path) => savedDoc ?? parseNotebookJson(path, SAMPLE_NOTEBOOK_JSON),
    saveNotebook: async (path, doc) => {
      savedDoc = doc;
      return {
        path,
        revision: `rev-${Date.now()}`,
        bytesWritten: serializeNotebookJson(doc).length,
      };
    },
    discoverKernels: async () => [kernel],
    startKernel: async (
      workspaceRoot,
      kernelId,
      notebookPath,
    ): Promise<NotebookSessionInfoDto> => ({
      sessionId: 'nb-sess-test-1',
      kernelId,
      kernelName: 'python3',
      displayName: 'Python 3 (Test)',
      language: 'python',
      notebookPath,
      workspaceRoot,
      state: 'idle',
      executionCount: 0,
    }),
    executeCell: async (
      sessionId,
      cellId,
      code,
      onEvent: (ev: NotebookStreamEventDto) => void,
    ): Promise<NotebookExecutionResultDto> => {
      execCount += 1;
      onEvent({ kind: 'statusChanged', sessionId, cellId, state: 'busy' });
      const output: NotebookOutputDto = {
        kind: 'executeResult',
        executionCount: execCount,
        data: { 'text/plain': `ran:${code.trim()}` },
        metadata: {},
        traceback: [],
      };
      onEvent({ kind: 'outputAppended', sessionId, cellId, output });
      onEvent({
        kind: 'executionFinished',
        sessionId,
        cellId,
        status: 'ok',
        executionCount: execCount,
        durationMs: 12,
      });
      return {
        sessionId,
        cellId,
        status: 'ok',
        executionCount: execCount,
        outputs: [output],
        durationMs: 12,
      };
    },
    interruptKernel: async () => true,
    restartKernel: async (sessionId) => ({
      sessionId,
      kernelId: kernel.id,
      kernelName: kernel.name,
      displayName: kernel.displayName,
      language: kernel.language,
      notebookPath: '/tmp/demo.ipynb',
      workspaceRoot: '/tmp',
      state: 'idle',
      executionCount: 0,
    }),
    shutdownKernel: async () => true,
    getSessionStatus: async () => null,
    ...overrides,
  };
}

async function flushMicrotasks(): Promise<void> {
  await new Promise((resolve) => setTimeout(resolve, 0));
}

describe('Jupyter Notebook Editor & Safe Output Renderer (Follow-up 037)', () => {
  beforeEach(() => {
    TestBed.resetTestingModule();
  });

  it('parses and serializes nbformat v4 losslessly including custom metadata and root fields', () => {
    const parsed = parseNotebookJson('/tmp/demo.ipynb', SAMPLE_NOTEBOOK_JSON);
    expect(parsed.cells.length).toBe(2);
    expect(parsed.cells[0]?.cellType).toBe('markdown');
    expect(parsed.cells[0]?.metadata['keepTag']).toBe('yes');
    expect(parsed.extra['extraRootField']).toBe('stay-intact');

    const serialized = serializeNotebookJson(parsed);
    const reparsed = parseNotebookJson('/tmp/demo.ipynb', serialized);
    expect(reparsed.cells).toEqual(parsed.cells);
    expect(reparsed.metadata).toEqual(parsed.metadata);
    expect(reparsed.extra).toEqual(parsed.extra);
  });

  it('supports cell CRUD (add, move, split, toggle type, delete), execution via Shift+Enter, and save', async () => {
    const backend = createFakeDesktopNotebookBackend();
    const saveSpy = vi.spyOn(backend, 'saveNotebook');

    TestBed.configureTestingModule({
      providers: [{ provide: NOTEBOOK_BACKEND_API, useValue: backend }],
    });
    await TestBed.compileComponents();
    const fixture = TestBed.createComponent(NotebookEditorComponent);
    const ref: ComponentRef<NotebookEditorComponent> = fixture.componentRef;
    ref.setInput('filePath', '/tmp/demo.ipynb');
    ref.setInput('workspaceRoot', '/tmp');
    ref.setInput('workspaceTrusted', true);
    ref.setInput('rawSource', SAMPLE_NOTEBOOK_JSON);
    fixture.detectChanges();
    await flushMicrotasks();
    fixture.detectChanges();

    const cmp = fixture.componentInstance;
    expect(cmp.cells().length).toBe(2);
    expect(cmp.kernels().length).toBe(1);

    // Run code cell 1
    const ok = await cmp.runCell('code-1', false);
    fixture.detectChanges();
    expect(ok).toBe(true);
    expect(cmp.cells()[1]?.executionCount).toBe(1);
    expect(cmp.cells()[1]?.outputs[0]?.data['text/plain']).toBe('ran:x = 21\nx * 2');

    // Insert a code cell below and move it up
    cmp.selectCell('code-1');
    cmp.insertCellBelow('code');
    expect(cmp.cells().length).toBe(3);
    const addedId = cmp.cells()[2]!.id;
    cmp.moveCell(new Event('click'), 2, -1);
    expect(cmp.cells()[1]?.id).toBe(addedId);

    // Toggle type code -> markdown -> raw -> code
    cmp.cycleCellType(new Event('click'), addedId);
    expect(cmp.cells()[1]?.cellType).toBe('markdown');
    cmp.cycleCellType(new Event('click'), addedId);
    expect(cmp.cells()[1]?.cellType).toBe('raw');
    cmp.cycleCellType(new Event('click'), addedId);
    expect(cmp.cells()[1]?.cellType).toBe('code');

    // Split cell
    cmp.splitCell(new Event('click'), 'code-1');
    expect(cmp.cells().length).toBe(4);

    // Delete added cell
    cmp.deleteCell(new Event('click'), addedId);
    expect(cmp.cells().length).toBe(3);

    // Save notebook
    expect(await cmp.saveNotebook()).toBe(true);
    expect(saveSpy).toHaveBeenCalledTimes(1);
    expect(cmp.dirty()).toBe(false);
  });

  it('enforces Restricted Mode in the UI by blocking kernel execution and showing warning banner', async () => {
    const backend = createFakeDesktopNotebookBackend();
    const startSpy = vi.spyOn(backend, 'startKernel');

    TestBed.configureTestingModule({
      providers: [{ provide: NOTEBOOK_BACKEND_API, useValue: backend }],
    });
    await TestBed.compileComponents();
    const fixture = TestBed.createComponent(NotebookEditorComponent);
    fixture.componentRef.setInput('filePath', '/tmp/demo.ipynb');
    fixture.componentRef.setInput('workspaceRoot', '/tmp');
    fixture.componentRef.setInput('workspaceTrusted', false);
    fixture.componentRef.setInput('rawSource', SAMPLE_NOTEBOOK_JSON);
    fixture.detectChanges();
    await flushMicrotasks();
    fixture.detectChanges();

    const host = fixture.nativeElement as HTMLElement;
    expect(host.querySelector('[data-testid="nb-restricted-banner"]')).not.toBeNull();
    const runAllBtn = host.querySelector('[data-testid="nb-run-all"]') as HTMLButtonElement | null;
    expect(runAllBtn?.disabled).toBe(true);

    expect(await fixture.componentInstance.runCell('code-1', false)).toBe(false);
    expect(startSpy).not.toHaveBeenCalled();
  });

  it('sanitizes untrusted HTML, SVG, JavaScript, ANSI, and raster image outputs without XSS', () => {
    // 1. ANSI SGR parsing
    const segs = parseAnsiSegments('\u001b[31;1mBoom\u001b[0m plain');
    expect(segs).toEqual([
      { text: 'Boom', tone: 'danger', bold: true, italic: false, underline: false },
      { text: ' plain', tone: 'default', bold: false, italic: false, underline: false },
    ]);

    // 2. Base64 raster validator
    expect(buildSafeRasterDataUri('image/png', 'iVBORw0KGgo=').ok).toBe(true);
    expect(buildSafeRasterDataUri('image/png', 'javascript:alert(1)').ok).toBe(false);

    // 3. HTML output strips <script> and onerror while keeping safe table
    const htmlFixture = TestBed.createComponent(NotebookOutputRendererComponent);
    htmlFixture.componentRef.setInput('output', {
      kind: 'displayData',
      data: {
        'text/html':
          '<table><tr><th>Col</th></tr><tr><td>SafeVal</td></tr></table><script>window.__nbXss=1</script><img src="x" onerror="window.__nbXss=2">',
      },
      metadata: {},
      traceback: [],
    } satisfies NotebookOutputDto);
    htmlFixture.detectChanges();
    const htmlEl = htmlFixture.nativeElement as HTMLElement;
    expect(htmlEl.querySelector('script')).toBeNull();
    expect(htmlEl.querySelector('table')?.textContent).toContain('SafeVal');
    const img = htmlEl.querySelector('img');
    expect(img?.getAttribute('onerror')).toBeNull();

    // 4. SVG output strips <script> while mounting safe <svg><circle>
    const svgFixture = TestBed.createComponent(NotebookOutputRendererComponent);
    svgFixture.componentRef.setInput('output', {
      kind: 'displayData',
      data: {
        'image/svg+xml':
          '<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16"><script>alert(1)</script><circle cx="8" cy="8" r="6"/></svg>',
      },
      metadata: {},
      traceback: [],
    } satisfies NotebookOutputDto);
    svgFixture.detectChanges();
    const svgEl = svgFixture.nativeElement as HTMLElement;
    expect(svgEl.querySelector('svg')).not.toBeNull();
    expect(svgEl.querySelector('circle')).not.toBeNull();
    expect(svgEl.querySelector('script')).toBeNull();

    // 5. Untrusted JS output is blocked honestly
    const jsFixture = TestBed.createComponent(NotebookOutputRendererComponent);
    jsFixture.componentRef.setInput('output', {
      kind: 'displayData',
      data: { 'application/javascript': 'alert("pwned")' },
      metadata: {},
      traceback: [],
    } satisfies NotebookOutputDto);
    jsFixture.detectChanges();
    expect((jsFixture.nativeElement as HTMLElement).textContent).toContain('blocked');
  });
});
