import type {
  NotebookDocument as RawNotebookDocument,
  NotebookExecutionResult as RawNotebookExecutionResult,
  NotebookKernelSpec as RawNotebookKernelSpec,
  NotebookSaveResult as RawNotebookSaveResult,
  NotebookSessionInfo as RawNotebookSessionInfo,
  NotebookStreamEvent as RawNotebookStreamEvent,
} from '@dev-commander/tauri-adapters/ipc-types';
import {
  NotebookBackendApi,
  NotebookDocumentDto,
  NotebookExecutionResultDto,
  NotebookKernelSpecDto,
  NotebookSaveResultDto,
  NotebookSessionInfoDto,
  NotebookStreamEventDto,
} from '@dev-commander/super-editor/notebook-token';
import { createIpcChannel, invokeCommand } from '../ipc';

export class TauriNotebookBackend implements NotebookBackendApi {
  readonly isBrowserFake = false;

  async loadNotebook(path: string): Promise<NotebookDocumentDto> {
    return (await invokeCommand<RawNotebookDocument>('notebook_load', {
      path,
    })) as unknown as NotebookDocumentDto;
  }

  async saveNotebook(
    path: string,
    document: NotebookDocumentDto,
    expectedRevision?: string | null,
  ): Promise<NotebookSaveResultDto> {
    return (await invokeCommand<RawNotebookSaveResult>('notebook_save', {
      path,
      document,
      expectedRevision: expectedRevision ?? null,
    })) as unknown as NotebookSaveResultDto;
  }

  async discoverKernels(workspaceRoot?: string | null): Promise<readonly NotebookKernelSpecDto[]> {
    return (await invokeCommand<RawNotebookKernelSpec[]>('notebook_discover_kernels', {
      workspaceRoot: workspaceRoot ?? null,
    })) as unknown as NotebookKernelSpecDto[];
  }

  async startKernel(
    workspaceRoot: string,
    kernelId: string,
    notebookPath: string,
  ): Promise<NotebookSessionInfoDto> {
    return (await invokeCommand<RawNotebookSessionInfo>('notebook_start_kernel', {
      workspaceRoot,
      kernelId,
      notebookPath,
    })) as unknown as NotebookSessionInfoDto;
  }

  async executeCell(
    sessionId: string,
    cellId: string,
    code: string,
    onEvent: (event: NotebookStreamEventDto) => void,
  ): Promise<NotebookExecutionResultDto> {
    const channel = await createIpcChannel<RawNotebookStreamEvent>((ev) => {
      onEvent(ev as unknown as NotebookStreamEventDto);
    });
    return (await invokeCommand<RawNotebookExecutionResult>('notebook_execute_cell', {
      sessionId,
      cellId,
      code,
      onEvent: channel,
    })) as unknown as NotebookExecutionResultDto;
  }

  async interruptKernel(sessionId: string): Promise<boolean> {
    return invokeCommand<boolean>('notebook_interrupt_kernel', { sessionId });
  }

  async restartKernel(sessionId: string): Promise<NotebookSessionInfoDto> {
    return (await invokeCommand<RawNotebookSessionInfo>('notebook_restart_kernel', {
      sessionId,
    })) as unknown as NotebookSessionInfoDto;
  }

  async shutdownKernel(sessionId: string): Promise<boolean> {
    return invokeCommand<boolean>('notebook_shutdown_kernel', { sessionId });
  }

  async getSessionStatus(sessionId: string): Promise<NotebookSessionInfoDto | null> {
    return (await invokeCommand<RawNotebookSessionInfo | null>('notebook_session_status', {
      sessionId,
    })) as unknown as NotebookSessionInfoDto | null;
  }
}
