import { signal } from '@angular/core';
import { InlineEditTurn } from '@dev-commander/ide-workbench/tokens';
import { StructureSymbol } from '@dev-commander/super-editor/core';
import type { SuperEditorComponent } from '@dev-commander/super-editor/core';
import { GitBrowserHandle, ShellConsoleHandle } from '../workbench.handles';

export class WorkbenchRuntimeState {
  readonly sessionRestoreDone = signal(false);
  readonly startupHydrationDone = signal(false);
  readonly switchingProjectSession = signal(false);
  sessionRestore: Promise<void> = Promise.resolve();
  vcsOverlayGeneration = 0;
  resolveEditorMounted: (editor: SuperEditorComponent) => void = () => undefined;
  readonly editorMounted = new Promise<SuperEditorComponent>((resolve) => {
    this.resolveEditorMounted = resolve;
  });
  readonly pendingShellAction = signal<((shell: ShellConsoleHandle) => void) | null>(null);
  readonly pendingGitBrowserAction = signal<((git: GitBrowserHandle) => void) | null>(null);
  readonly recentSelfSaves = new Map<string, number>();
  readonly dismissedConflictContent = new Map<string, string>();
  /**
   * Signature of the disk content of an open file at the last moment its buffer and the disk
   * agreed. Without it a file with unsaved changes cannot be told apart from one that changed
   * on disk: both differ from the buffer. Dropped when the IDE writes the file itself.
   */
  readonly knownDiskContent = new Map<string, string>();
  externalSyncInFlight = false;
  /** Paths reported while a disk sync was running; `'all'` asks for every open file. */
  queuedExternalSync: Set<string> | 'all' | null = null;
  gitStatusRefreshTimer: ReturnType<typeof setTimeout> | null = null;
  gitStatusRefreshInFlight = false;
  pendingActiveBufferTextFetch: {
    readonly bufferId: string;
    readonly promise: Promise<string>;
  } | null = null;
  readonly lspOutlineSymbols = signal<readonly StructureSymbol[]>([]);
  lspOutlineSeq = 0;
  readonly pendingUnsavedAction = signal<
    | { readonly kind: 'closeWindow' }
    | { readonly kind: 'switchProject'; readonly path: string }
    | null
  >(null);
  inlineEditAbortController: AbortController | null = null;
  inlineEditHistory: InlineEditTurn[] = [];
  syncedTrustWorkspace: string | null = null;
  syncingTrustFromBackend = false;
  trustSyncGeneration = 0;
  lastBackendTrustState: { readonly root: string; readonly trusted: boolean } | null = null;
  hasHadWorkspaceRoot = false;
  lastRecordedLocation: {
    readonly filePath: string;
    readonly line: number;
    readonly changed: boolean;
  } | null = null;
  paletteSearchTimer: ReturnType<typeof setTimeout> | null = null;
  paletteFileQuerySeq = 0;
  lastSyncedTabConfig: string | null = null;
}
