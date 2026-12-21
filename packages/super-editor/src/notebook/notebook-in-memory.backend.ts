import {
  NotebookBackendApi,
  NotebookCellDto,
  NotebookCellType,
  NotebookDocumentDto,
  NotebookExecutionResultDto,
  NotebookKernelSpecDto,
  NotebookOutputDto,
  NotebookSaveResultDto,
  NotebookSessionInfoDto,
  NotebookStreamEventDto,
} from './notebook.models';

function joinMultiline(val: unknown): string {
  if (typeof val === 'string') return val;
  if (Array.isArray(val)) {
    return val.filter((x): x is string => typeof x === 'string').join('');
  }
  return '';
}

function splitMultiline(text: string): string[] {
  if (!text) return [];
  const lines = text.split('\n');
  return lines
    .map((line, idx) => (idx < lines.length - 1 ? `${line}\n` : line))
    .filter((chunk, idx, arr) => chunk.length > 0 || idx < arr.length - 1);
}

function asRecord(val: unknown): Record<string, unknown> {
  return val !== null && typeof val === 'object' && !Array.isArray(val)
    ? { ...(val as Record<string, unknown>) }
    : {};
}

function parseOutputRaw(raw: unknown): NotebookOutputDto | null {
  const obj = asRecord(raw);
  const ty = obj['output_type'];
  if (ty === 'stream') {
    return {
      kind: 'stream',
      name: typeof obj['name'] === 'string' ? obj['name'] : 'stdout',
      text: joinMultiline(obj['text']),
      data: {},
      metadata: {},
      traceback: [],
    };
  }
  if (ty === 'execute_result' || ty === 'display_data') {
    const rawData = asRecord(obj['data']);
    const data: Record<string, unknown> = {};
    for (const [mime, val] of Object.entries(rawData)) {
      data[mime] =
        (mime.startsWith('text/') || mime === 'image/svg+xml') && Array.isArray(val)
          ? joinMultiline(val)
          : val;
    }
    return {
      kind: ty === 'execute_result' ? 'executeResult' : 'displayData',
      data,
      metadata: asRecord(obj['metadata']),
      executionCount: typeof obj['execution_count'] === 'number' ? obj['execution_count'] : null,
      traceback: [],
    };
  }
  if (ty === 'error') {
    const tb = Array.isArray(obj['traceback'])
      ? obj['traceback'].filter((l): l is string => typeof l === 'string')
      : [];
    return {
      kind: 'error',
      data: {},
      metadata: {},
      ename: typeof obj['ename'] === 'string' ? obj['ename'] : 'Error',
      evalue: typeof obj['evalue'] === 'string' ? obj['evalue'] : '',
      traceback: tb,
    };
  }
  return null;
}

/** Lossless client-side nbformat v4 parser (used for Browser fallback and instant raw-JSON sync). */
export function parseNotebookJson(path: string, rawText: string): NotebookDocumentDto {
  const trimmed = rawText.trim();
  const parsed: unknown =
    trimmed.length === 0
      ? { cells: [], metadata: {}, nbformat: 4, nbformat_minor: 5 }
      : JSON.parse(trimmed);
  if (parsed === null || typeof parsed !== 'object' || Array.isArray(parsed)) {
    throw new Error('Notebook root JSON value must be an object');
  }
  const root = { ...(parsed as Record<string, unknown>) };
  const nbformat = typeof root['nbformat'] === 'number' ? root['nbformat'] : 4;
  if (nbformat !== 4) {
    throw new Error(`Unsupported nbformat version ${nbformat}; only nbformat v4 is supported`);
  }
  const nbformatMinor = typeof root['nbformat_minor'] === 'number' ? root['nbformat_minor'] : 5;
  const metadata = asRecord(root['metadata']);
  const rawCells = Array.isArray(root['cells']) ? root['cells'] : [];

  const usedIds = new Set<string>();
  const cells: NotebookCellDto[] = rawCells.map((entry, idx) => {
    const obj = asRecord(entry);
    const rawType = obj['cell_type'];
    const cellType: NotebookCellType =
      rawType === 'markdown' ? 'markdown' : rawType === 'raw' ? 'raw' : 'code';
    const rawId = typeof obj['id'] === 'string' ? obj['id'].trim() : '';
    let id = rawId && !usedIds.has(rawId) ? rawId : '';
    if (!id) {
      let n = idx + 1;
      while (usedIds.has(`cell-${n}`)) n += 1;
      id = `cell-${n}`;
    }
    usedIds.add(id);

    const outputs = Array.isArray(obj['outputs'])
      ? obj['outputs'].map(parseOutputRaw).filter((o): o is NotebookOutputDto => o !== null)
      : [];

    const extra: Record<string, unknown> = {};
    for (const [k, v] of Object.entries(obj)) {
      if (
        ![
          'cell_type',
          'id',
          'source',
          'execution_count',
          'outputs',
          'metadata',
          'attachments',
        ].includes(k)
      ) {
        extra[k] = v;
      }
    }

    return {
      id,
      cellType,
      source: joinMultiline(obj['source']),
      executionCount: typeof obj['execution_count'] === 'number' ? obj['execution_count'] : null,
      outputs,
      metadata: asRecord(obj['metadata']),
      attachments:
        obj['attachments'] && typeof obj['attachments'] === 'object'
          ? asRecord(obj['attachments'])
          : null,
      extra,
    };
  });

  const extra: Record<string, unknown> = {};
  for (const [k, v] of Object.entries(root)) {
    if (!['cells', 'metadata', 'nbformat', 'nbformat_minor'].includes(k)) {
      extra[k] = v;
    }
  }

  const ks = asRecord(metadata['kernelspec']);
  const li = asRecord(metadata['language_info']);
  const kernelspecName = typeof ks['name'] === 'string' ? ks['name'] : null;
  const language =
    typeof li['name'] === 'string'
      ? li['name']
      : typeof ks['language'] === 'string'
        ? ks['language']
        : null;

  return {
    path,
    nbformat,
    nbformatMinor,
    revision: `client-${rawText.length}`,
    cells,
    metadata,
    extra,
    kernelspecName,
    language,
  };
}

/** Lossless client-side nbformat v4 serializer matching `crates/dc-notebook/src/nbformat.rs`. */
export function serializeNotebookJson(doc: NotebookDocumentDto): string {
  const cells = doc.cells.map((cell) => {
    const out: Record<string, unknown> = {
      cell_type: cell.cellType,
      id: cell.id,
      metadata: cell.metadata,
    };
    if (cell.cellType === 'code') {
      out['execution_count'] = cell.executionCount ?? null;
      out['outputs'] = cell.outputs.map((o) => {
        if (o.kind === 'stream') {
          return {
            output_type: 'stream',
            name: o.name ?? 'stdout',
            text: splitMultiline(o.text ?? ''),
          };
        }
        if (o.kind === 'error') {
          return {
            output_type: 'error',
            ename: o.ename ?? 'Error',
            evalue: o.evalue ?? '',
            traceback: [...o.traceback],
          };
        }
        const data: Record<string, unknown> = {};
        for (const [mime, val] of Object.entries(o.data)) {
          data[mime] =
            (mime.startsWith('text/') || mime === 'image/svg+xml') && typeof val === 'string'
              ? splitMultiline(val)
              : val;
        }
        const res: Record<string, unknown> = {
          output_type: o.kind === 'executeResult' ? 'execute_result' : 'display_data',
          data,
          metadata: o.metadata,
        };
        if (o.kind === 'executeResult') {
          res['execution_count'] = o.executionCount ?? null;
        }
        return res;
      });
    }
    if (cell.attachments) {
      out['attachments'] = cell.attachments;
    }
    out['source'] = splitMultiline(cell.source);
    for (const [k, v] of Object.entries(cell.extra)) {
      if (!(k in out)) out[k] = v;
    }
    return out;
  });

  const root: Record<string, unknown> = {
    cells,
    metadata: doc.metadata,
    nbformat: Math.max(4, doc.nbformat),
    nbformat_minor: Math.max(5, doc.nbformatMinor),
  };
  for (const [k, v] of Object.entries(doc.extra)) {
    if (!(k in root)) root[k] = v;
  }
  return `${JSON.stringify(root, null, 2)}\n`;
}

/** Browser/unit-test fallback: lossless `.ipynb` editing without simulated kernel execution. */
export class InMemoryNotebookBackend implements NotebookBackendApi {
  readonly isBrowserFake = true;
  private readonly docs = new Map<string, string>();

  async loadNotebook(path: string): Promise<NotebookDocumentDto> {
    const raw =
      this.docs.get(path) ??
      JSON.stringify({ cells: [], metadata: {}, nbformat: 4, nbformat_minor: 5 }, null, 2);
    return parseNotebookJson(path, raw);
  }

  async saveNotebook(path: string, document: NotebookDocumentDto): Promise<NotebookSaveResultDto> {
    const serialized = serializeNotebookJson(document);
    this.docs.set(path, serialized);
    return {
      path,
      revision: `mem-${Date.now()}`,
      bytesWritten: serialized.length,
    };
  }

  async discoverKernels(): Promise<readonly NotebookKernelSpecDto[]> {
    return [];
  }

  async startKernel(): Promise<NotebookSessionInfoDto> {
    throw new Error('Jupyter kernel execution requires the Dev Commander Desktop runtime.');
  }

  async executeCell(
    _sessionId: string,
    _cellId: string,
    _code: string,
    _onEvent: (event: NotebookStreamEventDto) => void,
  ): Promise<NotebookExecutionResultDto> {
    throw new Error('Jupyter kernel execution requires the Dev Commander Desktop runtime.');
  }

  async interruptKernel(): Promise<boolean> {
    return false;
  }

  async restartKernel(): Promise<NotebookSessionInfoDto> {
    throw new Error('Jupyter kernel execution requires the Dev Commander Desktop runtime.');
  }

  async shutdownKernel(): Promise<boolean> {
    return false;
  }

  async getSessionStatus(): Promise<NotebookSessionInfoDto | null> {
    return null;
  }
}
