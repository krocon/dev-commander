import { Injectable, InjectionToken } from '@angular/core';

export type NotebookCellType = 'code' | 'markdown' | 'raw';
export type NotebookOutputKind = 'stream' | 'executeResult' | 'displayData' | 'error';
export type NotebookKernelSource =
  'jupyterKernelspec' | 'workspaceVenv' | 'systemPython' | 'customExtraDir';
export type NotebookExecutionState = 'starting' | 'idle' | 'busy' | 'disconnected' | 'error';

export interface NotebookOutputDto {
  readonly kind: NotebookOutputKind;
  readonly name?: string | null;
  readonly text?: string | null;
  readonly data: Record<string, unknown>;
  readonly metadata: Record<string, unknown>;
  readonly executionCount?: number | null;
  readonly ename?: string | null;
  readonly evalue?: string | null;
  readonly traceback: readonly string[];
}

export interface NotebookCellDto {
  readonly id: string;
  readonly cellType: NotebookCellType;
  readonly source: string;
  readonly executionCount?: number | null;
  readonly outputs: readonly NotebookOutputDto[];
  readonly metadata: Record<string, unknown>;
  readonly attachments?: Record<string, unknown> | null;
  readonly extra: Record<string, unknown>;
}

export interface NotebookDocumentDto {
  readonly path: string;
  readonly nbformat: number;
  readonly nbformatMinor: number;
  readonly revision: string;
  readonly cells: readonly NotebookCellDto[];
  readonly metadata: Record<string, unknown>;
  readonly extra: Record<string, unknown>;
  readonly kernelspecName?: string | null;
  readonly language?: string | null;
}

export interface NotebookSaveResultDto {
  readonly path: string;
  readonly revision: string;
  readonly bytesWritten: number;
}

export interface NotebookKernelSpecDto {
  readonly id: string;
  readonly name: string;
  readonly displayName: string;
  readonly language: string;
  readonly argv: readonly string[];
  readonly env: Record<string, string>;
  readonly specDir: string;
  readonly source: NotebookKernelSource;
  readonly workspaceLocal: boolean;
}

export interface NotebookSessionInfoDto {
  readonly sessionId: string;
  readonly kernelId: string;
  readonly kernelName: string;
  readonly displayName: string;
  readonly language: string;
  readonly notebookPath: string;
  readonly workspaceRoot: string;
  readonly state: NotebookExecutionState;
  readonly executionCount: number;
}

export interface NotebookExecutionResultDto {
  readonly sessionId: string;
  readonly cellId: string;
  readonly status: string;
  readonly executionCount?: number | null;
  readonly outputs: readonly NotebookOutputDto[];
  readonly durationMs: number;
}

export type NotebookStreamEventDto =
  | {
      readonly kind: 'statusChanged';
      readonly sessionId: string;
      readonly cellId: string;
      readonly state: NotebookExecutionState;
    }
  | {
      readonly kind: 'outputAppended';
      readonly sessionId: string;
      readonly cellId: string;
      readonly output: NotebookOutputDto;
    }
  | {
      readonly kind: 'clearOutput';
      readonly sessionId: string;
      readonly cellId: string;
      readonly wait: boolean;
    }
  | {
      readonly kind: 'executionFinished';
      readonly sessionId: string;
      readonly cellId: string;
      readonly status: string;
      readonly executionCount?: number | null;
      readonly durationMs: number;
    }
  | {
      readonly kind: 'kernelError';
      readonly sessionId: string;
      readonly cellId: string;
      readonly message: string;
    };

export interface NotebookBackendApi {
  readonly isBrowserFake: boolean;
  loadNotebook(path: string): Promise<NotebookDocumentDto>;
  saveNotebook(
    path: string,
    document: NotebookDocumentDto,
    expectedRevision?: string | null,
  ): Promise<NotebookSaveResultDto>;
  discoverKernels(workspaceRoot?: string | null): Promise<readonly NotebookKernelSpecDto[]>;
  startKernel(
    workspaceRoot: string,
    kernelId: string,
    notebookPath: string,
  ): Promise<NotebookSessionInfoDto>;
  executeCell(
    sessionId: string,
    cellId: string,
    code: string,
    onEvent: (event: NotebookStreamEventDto) => void,
  ): Promise<NotebookExecutionResultDto>;
  interruptKernel(sessionId: string): Promise<boolean>;
  restartKernel(sessionId: string): Promise<NotebookSessionInfoDto>;
  shutdownKernel(sessionId: string): Promise<boolean>;
  getSessionStatus(sessionId: string): Promise<NotebookSessionInfoDto | null>;
}

export const NOTEBOOK_BACKEND_API = new InjectionToken<NotebookBackendApi>('NOTEBOOK_BACKEND_API');

/** Lightweight eager bridge so IDE action handlers stay registered while the notebook UI is `@defer`-lazy. */
@Injectable({ providedIn: 'root' })
export class NotebookActionBridgeService {
  private activeDelegate: ((actionId: string) => void) | null = null;

  registerDelegate(delegate: (actionId: string) => void): () => void {
    this.activeDelegate = delegate;
    return () => {
      if (this.activeDelegate === delegate) {
        this.activeDelegate = null;
      }
    };
  }

  dispatch(actionId: string): boolean {
    if (!this.activeDelegate) return false;
    this.activeDelegate(actionId);
    return true;
  }
}
