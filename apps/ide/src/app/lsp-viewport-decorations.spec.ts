import { TestBed } from '@angular/core/testing';
import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  EDITOR_BACKEND_API,
  EDITOR_INTELLIGENCE_PROVIDER,
  InMemoryEditorBackend,
  SuperEditorComponent,
} from '@dev-commander/super-editor';
import { LSP_BACKEND_API, LspBackendApi, LspRange } from '@dev-commander/ide-workbench/lsp-service';
import { LspEditorIntelligenceProvider } from './core/backend/lsp-intelligence.provider';

async function flushMicrotasks(rounds = 8): Promise<void> {
  for (let i = 0; i < rounds; i += 1) {
    await Promise.resolve();
  }
}

/**
 * Inlay hints and code lenses of a live language server carry document line numbers, while the
 * editor asks for them with the text of the visible window only (no full-text mirror for code
 * buffers). Both sides have to agree on which document line the first line of that text is.
 */
describe('LSP inlay hints and code lenses in a scrolled viewport', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
  });

  async function mountScrolledEditor() {
    // One hint per requested line, labelled with the document line it belongs to.
    const requestInlayHints = vi.fn(async (_uri: string, range: LspRange) =>
      Array.from({ length: range.end.line - range.start.line + 1 }, (_, i) => ({
        position: { line: range.start.line + i, column: 1 },
        label: `L${range.start.line + i}`,
        kind: 'type',
      })),
    );
    // Code lenses are not range-based: the server answers for the whole file.
    const requestCodeLens = vi.fn(async () =>
      [3, 120, 125, 300].map((line) => ({
        range: { start: { line, column: 1 }, end: { line, column: 1 } },
        title: `lens@${line}`,
        command: 'editor.peekReferences',
      })),
    );
    const lspBackend = {
      isDesktopLive: true,
      listServerStatuses: vi.fn().mockResolvedValue([]),
      getDiagnostics: vi.fn().mockResolvedValue([]),
      requestInlayHints,
      requestCodeLens,
    } as unknown as LspBackendApi;
    const backend = new InMemoryEditorBackend();
    TestBed.configureTestingModule({
      imports: [SuperEditorComponent],
      providers: [
        { provide: EDITOR_BACKEND_API, useValue: backend },
        { provide: LSP_BACKEND_API, useValue: lspBackend },
        { provide: EDITOR_INTELLIGENCE_PROVIDER, useExisting: LspEditorIntelligenceProvider },
      ],
    });

    const fixture = TestBed.createComponent(SuperEditorComponent);
    const comp = fixture.componentInstance;
    fixture.componentRef.setInput('initialBuffers', [
      {
        title: 'long.ts',
        path: '/workspace/src/long.ts',
        language: 'typeScript',
        text: Array.from({ length: 400 }, (_, i) => `const line${i + 1}: number = ${i + 1};`).join(
          '\n',
        ),
      },
    ]);
    fixture.detectChanges();
    await comp.ready;
    await flushMicrotasks();

    await comp.scrollPrimaryToLine(120);
    await flushMicrotasks();
    const frame = comp.primaryFrame()!;
    expect(frame.firstLine).toBeGreaterThan(100);
    // A code buffer has no full-text mirror: decorations are computed from the viewport.
    expect(comp.render.mirroredFullText()).toBe('');
    return { comp, frame, requestInlayHints, requestCodeLens };
  }

  it('requests inlay hints for the visible document lines and renders each hint on its own line', async () => {
    vi.useFakeTimers();
    try {
      const { comp, frame, requestInlayHints } = await mountScrolledEditor();
      const firstVisible = frame.lines[0]!.lineNumber;
      const lastVisible = frame.lines.at(-1)!.lineNumber;

      comp.activeInlayHints();
      // Quiet period of the debounced refresh after the scroll, then the cached answer.
      await vi.advanceTimersByTimeAsync(400);
      const hints = comp.activeInlayHints();

      expect(requestInlayHints.mock.calls.at(-1)?.[1]).toEqual({
        start: { line: firstVisible, column: 1 },
        end: { line: lastVisible, column: 1_000_000 },
      });
      expect(hints.length).toBe(frame.lines.length);
      for (const hint of hints) {
        expect(hint.label).toBe(`L${hint.lineNumber}`);
      }
      expect(hints[0]?.lineNumber).toBe(firstVisible);
    } finally {
      vi.useRealTimers();
    }
  });

  it('renders the code lenses of the visible document lines on their own lines', async () => {
    vi.useFakeTimers();
    try {
      const { comp, frame } = await mountScrolledEditor();
      const visible = new Set(frame.lines.map((l) => l.lineNumber));

      comp.activeCodeLenses();
      await vi.advanceTimersByTimeAsync(400);
      const lenses = comp.activeCodeLenses();

      expect(lenses.map((l) => l.label)).toEqual(
        [120, 125].filter((line) => visible.has(line)).map((line) => `lens@${line}`),
      );
      for (const lens of lenses) {
        expect(lens.label).toBe(`lens@${lens.lineNumber}`);
      }
    } finally {
      vi.useRealTimers();
    }
  });
});
