import type {
  ListeningPortInfo as RustListeningPortInfo,
  ProfileStoreState as RustProfileStoreState,
  SafeMovePreview as RustSafeMovePreview,
  ScratchFileEntry as RustScratchFileEntry,
  TodoEntry as RustTodoEntry,
  WorkspaceSsrMatch as RustWorkspaceSsrMatch,
  WorkspaceTask as RustWorkspaceTask,
} from '@dev-commander/tauri-adapters/ipc-types';
import {
  BackendProfileStoreState,
  IdeProfileItem,
  LayoutPresetItem,
  ListeningPortItem,
  ProductivityBackendApi,
  SafeDeleteCheckResult,
  SafeMovePreview,
  ScratchFileEntry,
  ScratchLanguage,
  SsrMatchEntry,
  TimelineEntry,
  TodoItem,
  TodoTag,
  WorkbenchServicesBackendApi,
  WorkspaceTaskGroup,
  WorkspaceTaskItem,
  WorkspaceTaskSource,
  HistorySnapshot,
} from '@dev-commander/ide-workbench/tokens';
import { invokeCommand, isDesktopRuntime } from '../ipc';
import { normalizeSlashes } from './backend-helpers';

function mapScratchLang(raw: string): ScratchLanguage {
  const lower = raw.toLowerCase();
  if (
    lower === 'json' ||
    lower === 'sql' ||
    lower === 'http' ||
    lower === 'rust' ||
    lower === 'markdown'
  ) {
    return lower;
  }
  return 'typescript';
}

function mapTodoTag(raw: string): TodoTag {
  const upper = raw.toUpperCase();
  if (upper === 'FIXME' || upper === 'HACK' || upper === 'NOTE' || upper === 'BUG') {
    return upper;
  }
  return 'TODO';
}

export class TauriProductivityBackend implements ProductivityBackendApi {
  async listScratches(): Promise<readonly ScratchFileEntry[]> {
    const entries = await invokeCommand<RustScratchFileEntry[]>('core_list_scratches', {});
    return entries.map((s) => ({
      id: `scratch-${s.name}`,
      name: s.name,
      path: s.path,
      language: mapScratchLang(s.language),
      content: '',
      byteLen: s.byteLen,
      modifiedMs: s.modifiedMs,
      lastRunStatus: 'idle',
    }));
  }

  async createScratch(
    language: ScratchLanguage,
    name?: string,
    initialContent = '',
  ): Promise<ScratchFileEntry> {
    const s = await invokeCommand<RustScratchFileEntry>('core_create_scratch', {
      name: name ?? null,
      language,
      initialContent,
    });
    return {
      id: `scratch-${s.name}`,
      name: s.name,
      path: s.path,
      language: mapScratchLang(s.language),
      content: initialContent,
      byteLen: s.byteLen,
      modifiedMs: s.modifiedMs,
      lastRunStatus: 'idle',
    };
  }

  async readScratch(name: string): Promise<string> {
    return invokeCommand<string>('core_read_scratch', { name });
  }

  async saveScratch(name: string, content: string): Promise<ScratchFileEntry> {
    const s = await invokeCommand<RustScratchFileEntry>('core_save_scratch', {
      name,
      content,
    });
    return {
      id: `scratch-${s.name}`,
      name: s.name,
      path: s.path,
      language: mapScratchLang(s.language),
      content,
      byteLen: s.byteLen,
      modifiedMs: s.modifiedMs,
      lastRunStatus: 'idle',
    };
  }

  async deleteScratch(name: string): Promise<void> {
    await invokeCommand<void>('core_delete_scratch', { name });
  }

  async scanTodos(workspaceRoot: string, tags?: readonly string[]): Promise<readonly TodoItem[]> {
    const rows = await invokeCommand<RustTodoEntry[]>('core_scan_todos', {
      workspaceRoot,
      tags: tags ? [...tags] : null,
    });
    const normRoot = normalizeSlashes(workspaceRoot).replace(/\/+$/, '');
    return rows.map((t, idx) => {
      const normPath = normalizeSlashes(t.filePath);
      const relPath = normPath.startsWith(`${normRoot}/`)
        ? normPath.slice(normRoot.length + 1)
        : normPath;
      return {
        id: `todo-live-${idx + 1}`,
        filePath: normPath,
        relPath,
        line: t.line,
        endLine: t.endLine && t.endLine >= t.line ? t.endLine : t.line,
        column: t.column,
        tag: mapTodoTag(t.tag),
        text: t.text,
        continuationLines:
          t.continuationLines && t.continuationLines.length > 0 ? t.continuationLines : undefined,
      };
    });
  }

  async workspaceStructuralSearch(
    workspaceRoot: string,
    pattern: string,
    replacement?: string,
  ): Promise<readonly SsrMatchEntry[]> {
    const rows = await invokeCommand<RustWorkspaceSsrMatch[]>('core_workspace_structural_search', {
      workspaceRoot,
      pattern,
      replacement: replacement ?? null,
      maxMatches: 200,
    });
    return rows.map((row, idx) => ({
      id: `ssr-live-${idx + 1}`,
      filePath: `${normalizeSlashes(workspaceRoot).replace(/\/+$/, '')}/${row.filePath}`,
      relPath: row.filePath,
      line: row.matchItem.line,
      column: row.matchItem.startCol + 1,
      matchedText: row.matchItem.matchedText,
      replacementPreview: row.matchItem.replacementPreview,
      captures: row.matchItem.captures,
      applied: false,
    }));
  }

  async resolveEditorConfig(filePath: string): Promise<Readonly<Record<string, unknown>>> {
    return invokeCommand<Record<string, unknown>>('core_resolve_editorconfig', { filePath });
  }

  async previewSafeMove(
    workspaceRoot: string,
    oldPath: string,
    newPath: string,
  ): Promise<SafeMovePreview> {
    const preview = await invokeCommand<RustSafeMovePreview>('core_preview_safe_move', {
      workspaceRoot,
      oldPath,
      newPath,
    });
    return {
      sourcePath: preview.oldPath,
      targetPath: preview.newPath,
      impacts: preview.edits.map((e) => ({
        filePath: e.filePath,
        relPath: e.relPath,
        line: e.line,
        oldSpecifier: e.oldImport,
        newSpecifier: e.newImport,
      })),
      backupSnapshotId: preview.historySnapshotIds[0] ?? 'preview-only',
    };
  }

  async applySafeMove(
    workspaceRoot: string,
    oldPath: string,
    newPath: string,
  ): Promise<SafeMovePreview> {
    const preview = await invokeCommand<RustSafeMovePreview>('core_apply_safe_move', {
      workspaceRoot,
      oldPath,
      newPath,
    });
    return {
      sourcePath: preview.oldPath,
      targetPath: preview.newPath,
      impacts: preview.edits.map((e) => ({
        filePath: e.filePath,
        relPath: e.relPath,
        line: e.line,
        oldSpecifier: e.oldImport,
        newSpecifier: e.newImport,
      })),
      backupSnapshotId: preview.historySnapshotIds[0] ?? 'applied',
    };
  }

  async checkSafeDelete(workspaceRoot: string, targetPath: string): Promise<SafeDeleteCheckResult> {
    return invokeCommand<SafeDeleteCheckResult>('core_check_safe_delete', {
      workspaceRoot,
      targetPath,
    });
  }

  async listLocalHistory(filePath: string): Promise<readonly TimelineEntry[]> {
    const snaps = await invokeCommand<HistorySnapshot[]>('list_local_history', { filePath });
    return snaps.map((snap) => ({
      id: `lh-${snap.id}`,
      source: 'localHistory',
      filePath: snap.filePath,
      title: snap.label ?? snap.action,
      author: 'Local History',
      timestampMs: snap.timestampMs,
      relativeTime: new Date(snap.timestampMs).toLocaleTimeString(),
      refId: snap.id,
      snapshotContent: '',
    }));
  }

  async putLocalHistoryLabel(filePath: string, label: string, content: string): Promise<void> {
    await invokeCommand('local_history_put_label', {
      filePath,
      content,
      label,
    });
  }
}

function mapTaskGroup(raw?: string | null): WorkspaceTaskGroup {
  const lower = (raw ?? '').toLowerCase();
  if (lower.includes('build')) return 'build';
  if (lower.includes('test')) return 'test';
  if (lower.includes('service')) return 'service';
  if (lower.includes('dev')) return 'dev';
  return 'other';
}

function mapTaskSource(raw: string): WorkspaceTaskSource {
  if (
    raw === '.dev-commander/tasks.json' ||
    raw === '.vscode/tasks.json' ||
    raw === 'service' ||
    raw === 'npm' ||
    raw === 'cargo'
  ) {
    return raw;
  }
  return '.dev-commander/tasks.json';
}

export class TauriWorkbenchServicesBackend implements WorkbenchServicesBackendApi {
  private lastRawProfileStore: RustProfileStoreState | null = null;

  async loadTasks(workspaceRoot: string): Promise<readonly WorkspaceTaskItem[]> {
    const rows = await invokeCommand<RustWorkspaceTask[]>('core_load_tasks', { workspaceRoot });
    return rows.map((t) => ({
      id: t.id,
      label: t.label,
      command: t.command,
      args: t.args,
      cwd: t.cwd ?? undefined,
      group: mapTaskGroup(t.group),
      source: mapTaskSource(t.source),
      isBackground: t.isBackground,
      status: 'stopped',
      logs: [],
    }));
  }

  async detectListeningPorts(): Promise<readonly ListeningPortItem[]> {
    const rows = await invokeCommand<RustListeningPortInfo[]>('core_detect_listening_ports');
    return rows.map((p) => ({
      port: p.port,
      protocol: p.protocol.toUpperCase() === 'UDP' ? 'UDP' : 'TCP',
      address: p.address,
      pid: p.pid ?? null,
      processName: p.processName,
      url: p.url,
      state: 'listening',
    }));
  }

  async loadProfiles(): Promise<BackendProfileStoreState> {
    const raw = await invokeCommand<RustProfileStoreState>('core_load_profiles', {});
    this.lastRawProfileStore = raw;
    return this.toFrontendProfileStore(raw);
  }

  async saveProfiles(state: BackendProfileStoreState): Promise<BackendProfileStoreState> {
    const baseLayouts = new Map(
      (this.lastRawProfileStore?.layouts ?? []).map((l) => [l.id, l.layout]),
    );
    const payload = {
      activeProfileId: state.activeProfileId,
      activeLayoutId: state.activeLayoutId,
      profiles: state.profiles.map((p) => ({
        id: p.id,
        name: p.name,
        description: p.description,
        builtin: p.builtin,
        ideThemeId: p.ideThemeId,
        editorSchemeId: p.editorSchemeId,
        iconThemeId: p.iconThemeId,
        keymapProfile: p.keymapProfile,
        layoutPresetId: p.layoutPresetId,
        activeToolWindows: [...p.activeToolWindows],
        formatOnSave: p.formatOnSave,
        editorOptions: {},
      })),
      layouts: state.layouts.map((l) => ({
        id: l.id,
        name: l.name,
        description: l.description,
        builtin: l.builtin,
        layout: baseLayouts.get(l.id) ?? {
          leftDock: {
            open: l.leftDockOpen,
            sizePx: 260,
            primaryToolId: l.leftToolId,
            secondaryToolId: null,
            splitRatio: 0.5,
          },
          rightDock: {
            open: l.rightDockOpen,
            sizePx: 300,
            primaryToolId: l.rightToolId,
            secondaryToolId: null,
            splitRatio: 0.5,
          },
          bottomDock: {
            open: l.bottomDockOpen,
            heightPx: 240,
            activeToolId: l.bottomToolId,
          },
          editorTree: { kind: 'leaf', paneId: 'pane-main' },
          activePaneId: 'pane-main',
          pinnedLeftTools: null,
          leftToolPlacement: null,
          session: null,
        },
      })),
      projectProfiles: this.lastRawProfileStore?.projectProfiles ?? {},
    };
    const saved = await invokeCommand<RustProfileStoreState>('core_save_profiles', {
      state: payload,
    });
    this.lastRawProfileStore = saved;
    return this.toFrontendProfileStore(saved);
  }

  private toFrontendProfileStore(raw: RustProfileStoreState): BackendProfileStoreState {
    const profiles: IdeProfileItem[] = raw.profiles.map((p) => ({
      id: p.id,
      name: p.name,
      description: p.description,
      builtin: p.builtin,
      ideThemeId: p.ideThemeId,
      editorSchemeId: p.editorSchemeId,
      iconThemeId: p.iconThemeId,
      keymapProfile: p.keymapProfile,
      layoutPresetId: p.layoutPresetId,
      formatOnSave: p.formatOnSave,
      activeToolWindows: p.activeToolWindows,
    }));
    const layouts: LayoutPresetItem[] = raw.layouts.map((l) => ({
      id: l.id,
      name: l.name,
      description: l.description,
      builtin: l.builtin,
      leftDockOpen: l.layout.leftDock.open,
      leftToolId: l.layout.leftDock.primaryToolId,
      rightDockOpen: l.layout.rightDock.open,
      rightToolId: l.layout.rightDock.primaryToolId,
      bottomDockOpen: l.layout.bottomDock.open,
      bottomToolId: l.layout.bottomDock.activeToolId,
      editorSplits: 1,
    }));
    return {
      activeProfileId: raw.activeProfileId,
      activeLayoutId: raw.activeLayoutId,
      profiles,
      layouts,
    };
  }
}

export function createProductivityBackend(): ProductivityBackendApi | null {
  return isDesktopRuntime() ? new TauriProductivityBackend() : null;
}

export function createWorkbenchServicesBackend(): WorkbenchServicesBackendApi | null {
  return isDesktopRuntime() ? new TauriWorkbenchServicesBackend() : null;
}

// ---------------------------------------------------------------------------
// Prompt 057: Real Web Studio (SSE Live Reload & CDP WebSocket) + Live Profiler
// ---------------------------------------------------------------------------
