import {
  extractBinaryErrorMessage,
  isRasterImagePath,
  isUnsupportedBinaryError,
  isUnsupportedBinaryPath,
} from '@dev-commander/super-editor/core';
import { IgnoreFileKindDto } from '../../core/backend/ide-backend.api';
import { Injectable } from '@angular/core';
import { WorkbenchHost } from './workbench-host.token';
import { PendingCreateIgnoreFile, basenameOf, contentSignature } from './workbench-helpers';

@Injectable({ providedIn: 'root' })
export class WorkbenchProjectFilesService {
  private wb!: WorkbenchHost;
  private externalSync: Promise<void> | null = null;

  attach(host: WorkbenchHost): void {
    this.wb = host;
  }

  async openInExternalTerminal(targetPath: string, profileId?: string): Promise<void> {
    const dir =
      targetPath || this.wb.defaultExternalTerminalDir() || this.wb.computed.activeProjectRoot();
    if (!this.wb.backend.isDesktop) {
      this.wb.nav.ensureBottomTool('terminal');
      this.wb.lastRunMessage.set(`Built-in Terminal active for ${dir}`);
      this.wb.toastService.show(
        'External OS terminal requires desktop app; opened built-in terminal',
        {
          detail: dir,
          severity: 'info',
        },
      );
      return;
    }
    try {
      const spec = await this.wb.backend.openExternalTerminal(dir, profileId ?? null);
      this.wb.lastRunMessage.set(`Opened External Terminal in ${spec?.workingDir ?? dir}`);
      this.wb.toastService.show('Opened External Terminal', {
        detail: spec?.workingDir ?? dir,
        severity: 'success',
      });
    } catch (err) {
      this.wb.toastService.show('Failed to launch External Terminal', {
        detail: err instanceof Error ? err.message : String(err),
        severity: 'error',
      });
    }
  }

  openRenameFileModal(filePath: string, currentTitle: string): void {
    this.wb.renameFileTargetPath.set(filePath);
    this.wb.renameFileDraft.set(currentTitle || basenameOf(filePath));
    this.wb.renameFileModalOpen.set(true);
  }

  onRenameFileInput(event: Event): void {
    this.wb.renameFileDraft.set((event.target as HTMLInputElement).value);
  }

  async submitRenameFileModal(event: Event): Promise<void> {
    event.preventDefault();
    const targetPath = this.wb.renameFileTargetPath().trim();
    const nextName = this.wb.renameFileDraft().trim();
    this.wb.renameFileModalOpen.set(false);
    if (!targetPath || !nextName) {
      return;
    }
    const renamedPath = await this.wb.explorerService.renameEntry(targetPath, nextName);
    if (renamedPath) {
      this.wb.toastService.show(`Renamed to ${nextName}`, {
        detail: renamedPath,
        severity: 'success',
      });
    } else if (this.wb.explorerService.errorMessage()) {
      this.wb.toastService.show('Rename failed', {
        detail: this.wb.explorerService.errorMessage() ?? undefined,
        severity: 'error',
      });
    }
  }

  onWorkbenchDragOver(event: DragEvent): void {
    const dt = event.dataTransfer;
    if (!dt) {
      return;
    }
    const hasFiles = Array.from(dt.types ?? []).includes('Files');
    if (hasFiles) {
      event.preventDefault();
      dt.dropEffect = 'copy';
      this.wb.osFileDropActive.set(true);
    }
  }

  onWorkbenchDragLeave(event: DragEvent): void {
    if (event.relatedTarget === null) {
      this.wb.osFileDropActive.set(false);
    }
  }

  async onWorkbenchDrop(event: DragEvent): Promise<void> {
    this.wb.osFileDropActive.set(false);
    const dt = event.dataTransfer;
    if (!dt || !dt.files || dt.files.length === 0) {
      return;
    }
    event.preventDefault();
    for (const file of Array.from(dt.files)) {
      const desktopPath = (file as File & { readonly path?: string }).path;
      if (desktopPath && this.wb.backend.isDesktop) {
        await this.handleDroppedPaths([desktopPath]);
        continue;
      }
      if (isUnsupportedBinaryPath(file.name)) {
        this.wb.tabs.notifyUnsupportedBinaryFile(file.name);
        continue;
      }
      try {
        const text = await file.text();
        await this.wb.editorRef()?.openFileAt(file.name, 1, 1, text);
        this.wb.activeBufferText.set(text);
        this.wb.lastRunMessage.set(`Opened dropped file: ${file.name}`);
      } catch (err: unknown) {
        if (isUnsupportedBinaryError(err)) {
          this.wb.tabs.notifyUnsupportedBinaryFile(file.name, extractBinaryErrorMessage(err));
        } else {
          this.wb.toastService.show(`Could not read dropped file ${file.name}`, {
            severity: 'error',
          });
        }
      }
    }
  }

  async handleDroppedPaths(paths: readonly string[]): Promise<void> {
    for (const rawPath of paths) {
      const trimmed = rawPath.trim();
      if (!trimmed) {
        continue;
      }
      if (isUnsupportedBinaryPath(trimmed)) {
        this.wb.tabs.notifyUnsupportedBinaryFile(trimmed);
        continue;
      }
      if (isRasterImagePath(trimmed)) {
        await this.wb.openFileInEditor(trimmed, 1, 1);
        this.wb.lastRunMessage.set(`Opened dropped file: ${basenameOf(trimmed)}`);
        continue;
      }
      try {
        // Attempt reading as text file first; if it fails (e.g. directory), open as project folder.
        await this.wb.backend.readTextFile(trimmed);
        await this.wb.openFileInEditor(trimmed, 1, 1);
        this.wb.lastRunMessage.set(`Opened dropped file: ${basenameOf(trimmed)}`);
      } catch (err: unknown) {
        const msg = extractBinaryErrorMessage(err);
        if (/exceeds 16 MB/i.test(msg)) {
          // Large file (not a directory): let the streaming editor check binary/text directly.
          await this.wb.openFileInEditor(trimmed, 1, 1);
          continue;
        }
        await this.wb.project.loadProjectAtPath(trimmed, false);
      }
    }
  }

  onWorkbenchWindowFocus(): void {
    void this.syncOpenFilesWithDisk();
    this.wb.git.scheduleGitStatusRefresh(0);
  }

  onDocumentVisibilityChange(): void {
    if (typeof document !== 'undefined' && document.visibilityState === 'visible') {
      void this.syncOpenFilesWithDisk();
      this.wb.git.scheduleGitStatusRefresh(0);
    }
  }

  /**
   * Brings the open files in line with the disk. A request that arrives while a sync is running
   * is queued, and its promise resolves only after the queued files were checked as well.
   */
  syncOpenFilesWithDisk(changedPaths?: readonly string[]): Promise<void> {
    this.queueExternalSync(changedPaths);
    if (!this.wb.runtime.externalSyncInFlight || !this.externalSync) {
      this.externalSync = this.drainExternalSyncQueue();
    }
    return this.externalSync;
  }

  private queueExternalSync(changedPaths?: readonly string[]): void {
    const queued = this.wb.runtime.queuedExternalSync;
    if (queued === 'all' || !changedPaths || changedPaths.length === 0) {
      this.wb.runtime.queuedExternalSync = 'all';
      return;
    }
    const paths = changedPaths.map((p) => p.replace(/\\/g, '/'));
    this.wb.runtime.queuedExternalSync = new Set([...(queued ?? []), ...paths]);
  }

  private async drainExternalSyncQueue(): Promise<void> {
    const runtime = this.wb.runtime;
    const errors: unknown[] = [];
    runtime.externalSyncInFlight = true;
    try {
      while (runtime.queuedExternalSync !== null) {
        const requested = runtime.queuedExternalSync;
        runtime.queuedExternalSync = null;
        try {
          await this.syncRequestedFilesWithDisk(requested);
        } catch (err: unknown) {
          errors.push(err); // Must not keep the requests queued behind it from being served.
        }
      }
    } finally {
      runtime.externalSyncInFlight = false;
    }
    if (errors.length > 0) {
      throw errors[0];
    }
  }

  private async syncRequestedFilesWithDisk(requested: ReadonlySet<string> | 'all'): Promise<void> {
    const editor = this.wb.editorRef();
    if (!editor) {
      return;
    }
    const openBuffers = await editor.getOpenBuffersSnapshot();
    const now = Date.now();

    for (const buf of openBuffers) {
      if (!buf.path || buf.largeFileProfile?.disableFullTextSync) {
        continue;
      }
      const normPath = buf.path.replace(/\\/g, '/');
      if (requested !== 'all' && !requested.has(normPath)) {
        continue;
      }
      const lastSelfSave = this.wb.runtime.recentSelfSaves.get(normPath);
      if (lastSelfSave !== undefined && now - lastSelfSave < 1200) {
        continue;
      }

      const diskContent = await this.readDiskContentForWatch(buf.path, normPath);
      if (diskContent === null) {
        continue;
      }

      const currentText = await editor.getBufferText(buf.id);
      const normalizedDisk = diskContent.replace(/\r\n/g, '\n');
      const normalizedCurrent = currentText.replace(/\r\n/g, '\n');
      const diskSignature = contentSignature(normalizedDisk);
      if (normalizedDisk === normalizedCurrent) {
        this.wb.runtime.knownDiskContent.set(normPath, diskSignature);
        continue;
      }

      if (!buf.dirty) {
        if (!(await editor.reloadBufferContentIfClean(buf.id, diskContent))) {
          // Edited since the snapshot was taken: look again, now as a file with unsaved changes.
          this.queueExternalSync([buf.path]);
          continue;
        }
        this.wb.runtime.knownDiskContent.set(normPath, diskSignature);
        if (this.wb.activeEditorBuffer()?.id === buf.id) {
          this.wb.activeBufferText.set(diskContent);
        }
        this.wb.runtime.dismissedConflictContent.delete(normPath);
        this.wb.lastRunMessage.set(`Reloaded ${buf.title} from disk`);
        this.wb.toastService.show(`Reloaded ${buf.title} from disk`, {
          detail: buf.path,
          severity: 'info',
        });
      } else {
        // An unsaved edit makes the buffer differ from the disk as well. It is an external
        // change only if the disk no longer holds what it held when both last agreed. A file
        // not compared yet counts as changed when a watcher named it, and as unchanged in a
        // check of all open files (window focus, after a Git operation).
        const known = this.wb.runtime.knownDiskContent.get(normPath);
        if (known === diskSignature || (known === undefined && requested === 'all')) {
          this.wb.runtime.knownDiskContent.set(normPath, diskSignature);
          continue;
        }
        if (this.wb.runtime.dismissedConflictContent.get(normPath) === normalizedDisk) {
          continue;
        }
        const existingConflict = this.wb.externalFileConflict();
        if (!existingConflict || existingConflict.bufferId === buf.id) {
          this.wb.externalFileConflict.set({
            bufferId: buf.id,
            title: buf.title,
            path: buf.path,
            diskContent,
          });
        }
      }
    }
  }

  async resolveExternalFileConflict(choice: 'reload' | 'overwrite' | 'keep'): Promise<void> {
    const conflict = this.wb.externalFileConflict();
    if (!conflict) {
      return;
    }
    const editor = this.wb.editorRef();
    const normPath = conflict.path.replace(/\\/g, '/');
    this.wb.externalFileConflict.set(null);

    if (choice === 'reload') {
      if (editor) {
        await editor.reloadBufferContent(conflict.bufferId, conflict.diskContent);
      }
      if (this.wb.activeEditorBuffer()?.id === conflict.bufferId) {
        this.wb.activeBufferText.set(conflict.diskContent);
      }
      this.wb.runtime.dismissedConflictContent.delete(normPath);
      this.wb.runtime.knownDiskContent.set(
        normPath,
        contentSignature(conflict.diskContent.replace(/\r\n/g, '\n')),
      );
      this.wb.lastRunMessage.set(`Loaded disk version of ${conflict.title}`);
      this.wb.toastService.show(`Loaded disk version of ${conflict.title}`, {
        detail: conflict.path,
        severity: 'info',
      });
    } else if (choice === 'overwrite') {
      this.wb.runtime.recentSelfSaves.set(normPath, Date.now());
      this.wb.runtime.dismissedConflictContent.delete(normPath);
      this.wb.runtime.knownDiskContent.delete(normPath);
      if (editor) {
        const memoryText = await editor.getBufferText(conflict.bufferId);
        await this.wb.externalFileSource?.writeDiskContent?.(normPath, memoryText);
        await editor.saveBufferById(conflict.bufferId);
      }
      this.wb.lastRunMessage.set(`Overwrote ${conflict.title} on disk`);
    } else {
      this.wb.runtime.dismissedConflictContent.set(
        normPath,
        conflict.diskContent.replace(/\r\n/g, '\n'),
      );
      this.wb.lastRunMessage.set(`Kept in-memory changes for ${conflict.title}`);
    }
  }

  async readDiskContentForWatch(rawPath: string, normPath: string): Promise<string | null> {
    if (this.wb.externalFileSource) {
      return await this.wb.externalFileSource.readDiskContent(normPath);
    }
    if (!this.wb.backend.isDesktop) {
      return null;
    }
    if (!rawPath.startsWith('/') && !/^[A-Za-z]:[\\/]/.test(rawPath)) {
      return null;
    }
    try {
      return await this.wb.backend.readTextFile(rawPath);
    } catch {
      return null;
    }
  }

  ignoreFileNameForKind(kind: IgnoreFileKindDto): string {
    switch (kind) {
      case 'gitInfoExclude':
        return '.git/info/exclude';
      case 'prettierIgnore':
        return '.prettierignore';
      case 'dockerIgnore':
        return '.dockerignore';
      case 'eslintIgnore':
        return '.eslintignore';
      case 'gitIgnore':
      default:
        return '.gitignore';
    }
  }

  computeRelativeIgnoreTarget(projectRoot: string, targetPath: string, isDir: boolean): string {
    const normRoot = projectRoot.replace(/\\/g, '/').replace(/\/+$/, '');
    const normTarget = targetPath.replace(/\\/g, '/').replace(/\/+$/, '');
    let rel = normTarget;
    if (normRoot && normTarget.startsWith(`${normRoot}/`)) {
      rel = normTarget.slice(normRoot.length + 1);
    }
    rel = rel.replace(/^\/+/, '');
    if (isDir && rel && !rel.endsWith('/')) {
      rel = `${rel}/`;
    }
    return rel;
  }

  async requestAddToIgnoreFile(
    targetPath: string,
    displayName: string,
    kind: IgnoreFileKindDto = 'gitIgnore',
    options?: { projectId?: string; isDir?: boolean },
  ): Promise<void> {
    const openProjects = this.wb.explorerService.openProjects();
    const normTarget = targetPath.replace(/\\/g, '/');
    const matchedProject =
      (options?.projectId ? openProjects.find((p) => p.id === options.projectId) : undefined) ??
      openProjects.find((p) => {
        const normRoot = p.rootPath.replace(/\\/g, '/').replace(/\/+$/, '');
        return normTarget === normRoot || normTarget.startsWith(`${normRoot}/`);
      }) ??
      openProjects[0];

    const projectRoot = matchedProject?.rootPath ?? this.wb.computed.activeProjectRoot();
    const projectId = matchedProject?.id ?? null;
    const isDir = options?.isDir ?? false;
    const ignoreFileName = this.ignoreFileNameForKind(kind);

    if (!projectRoot || !targetPath) {
      this.wb.toastService.show(`No target file selected for ${ignoreFileName}`, {
        severity: 'warning',
      });
      return;
    }

    const relativeTarget = this.computeRelativeIgnoreTarget(projectRoot, targetPath, isDir);
    if (!relativeTarget || relativeTarget === ignoreFileName) {
      this.wb.toastService.show(`Cannot add '${displayName}' to ${ignoreFileName}`, {
        severity: 'info',
      });
      return;
    }

    const ignoreFilePath = `${projectRoot.replace(/\/+$/, '')}/${ignoreFileName}`;
    const baseRequest: PendingCreateIgnoreFile = {
      projectRoot,
      projectId,
      targetPath,
      displayName,
      isDir,
      kind,
      ignoreFileName,
      ignoreFilePath,
      relativeTarget,
    };

    if (this.wb.backend.isDesktop) {
      try {
        const statuses = await this.wb.backend.inspectIgnoreStatus(projectRoot, targetPath);
        const status = statuses.find((s) => s.kind === kind);
        if (status) {
          if (status.state === 'directEntry') {
            this.wb.toastService.show(`'${displayName}' is already in ${status.relativeFileName}`, {
              severity: 'info',
            });
            return;
          }
          if (!status.fileExists) {
            const relFromStatus =
              isDir && !status.relativeTarget.endsWith('/')
                ? `${status.relativeTarget}/`
                : status.relativeTarget;
            this.wb.pendingCreateIgnoreFile.set({
              ...baseRequest,
              ignoreFileName: status.relativeFileName,
              ignoreFilePath: status.ignoreFilePath,
              relativeTarget: relFromStatus || relativeTarget,
            });
            return;
          }
        }
      } catch {
        // Fall through to commitAddToIgnoreFile which surfaces any backend error.
      }
      await this.commitAddToIgnoreFile(baseRequest, false);
      return;
    }

    const existingContent = await this.wb.explorerService.readCurrentFileContent(ignoreFilePath);

    if (existingContent === null) {
      this.wb.pendingCreateIgnoreFile.set(baseRequest);
      return;
    }

    const trimmedRel = relativeTarget.replace(/^\/+/, '');
    const alreadyPresent = existingContent.split(/\r?\n/).some((line) => {
      const cleaned = line.trim().replace(/^\/+/, '');
      if (!cleaned || cleaned.startsWith('#') || cleaned.startsWith('!')) {
        return false;
      }
      return cleaned === trimmedRel || (isDir && `${cleaned}/` === trimmedRel);
    });
    if (alreadyPresent) {
      this.wb.toastService.show(`'${displayName}' is already in ${ignoreFileName}`, {
        severity: 'info',
      });
      return;
    }

    await this.commitAddToIgnoreFile(baseRequest, false, existingContent);
  }

  cancelCreateIgnoreFile(): void {
    this.wb.pendingCreateIgnoreFile.set(null);
  }

  async confirmCreateIgnoreFile(): Promise<void> {
    const pending = this.wb.pendingCreateIgnoreFile();
    if (!pending) {
      return;
    }
    this.wb.pendingCreateIgnoreFile.set(null);
    await this.commitAddToIgnoreFile(pending, true, '');
  }

  async commitAddToIgnoreFile(
    req: PendingCreateIgnoreFile,
    createdNew: boolean,
    existingBrowserContent = '',
  ): Promise<void> {
    if (this.wb.backend.isDesktop) {
      try {
        const status = await this.wb.backend.addIgnoreEntry(
          req.projectRoot,
          req.targetPath,
          req.kind,
        );
        const fileName = status?.relativeFileName ?? req.ignoreFileName;
        if (req.projectId) {
          void this.wb.explorerService.reloadDirectory(req.projectId, req.projectRoot);
        }
        void this.wb.git.refreshGitStatusesOnly(req.projectRoot);
        this.wb.toastService.show(
          createdNew
            ? `Created ${fileName} and added ${req.displayName}`
            : `Added ${req.displayName} to ${fileName}`,
          { severity: 'success' },
        );
      } catch (err: unknown) {
        this.wb.toastService.show('Failed to update ignore file', {
          detail: err instanceof Error ? err.message : String(err),
          severity: 'error',
        });
      }
      return;
    }

    try {
      const normalized = existingBrowserContent.replace(/\r\n/g, '\n');
      const prefix =
        normalized.length === 0 ? '' : normalized.endsWith('\n') ? normalized : `${normalized}\n`;
      const nextContent = `${prefix}${req.relativeTarget}\n`;
      await this.wb.explorerService.writeFileContent(
        req.projectRoot,
        req.ignoreFileName,
        nextContent,
      );
      this.wb.toastService.show(
        createdNew
          ? `Created ${req.ignoreFileName} and added ${req.displayName}`
          : `Added ${req.displayName} to ${req.ignoreFileName}`,
        { severity: 'success' },
      );
    } catch (err: unknown) {
      this.wb.toastService.show('Failed to update ignore file', {
        detail: err instanceof Error ? err.message : String(err),
        severity: 'error',
      });
    }
  }

  mapIgnoreFileKind(payload?: string): IgnoreFileKindDto {
    const normalized = (payload ?? '.gitignore').trim().toLowerCase();
    if (normalized.includes('info/exclude') || normalized.includes('gitinfoexclude')) {
      return 'gitInfoExclude';
    }
    if (normalized.includes('prettier')) {
      return 'prettierIgnore';
    }
    if (normalized.includes('docker')) {
      return 'dockerIgnore';
    }
    if (normalized.includes('eslint')) {
      return 'eslintIgnore';
    }
    return 'gitIgnore';
  }

  cancelCloseWindow(): void {
    this.wb.runtime.pendingUnsavedAction.set(null);
    this.wb.unsavedCloseModalOpen.set(false);
  }

  async saveAllAndCloseWindow(): Promise<void> {
    const pending = this.wb.runtime.pendingUnsavedAction() ?? { kind: 'closeWindow' as const };
    try {
      await this.wb.editorRef()?.saveAllBuffers();
      this.wb.runtime.pendingUnsavedAction.set(null);
      this.wb.unsavedCloseModalOpen.set(false);
      await this.wb.backend.setUnsavedChangesState(false);
      if (pending.kind === 'switchProject') {
        await this.wb.project.performProjectSwitch(pending.path);
      } else {
        await this.wb.backend.confirmCloseWindow();
      }
    } catch (err) {
      this.wb.toastService.show('Failed to save all modified files', {
        detail: err instanceof Error ? err.message : String(err),
        severity: 'error',
      });
    }
  }

  async discardChangesAndCloseWindow(): Promise<void> {
    const pending = this.wb.runtime.pendingUnsavedAction() ?? { kind: 'closeWindow' as const };
    this.wb.runtime.pendingUnsavedAction.set(null);
    this.wb.unsavedCloseModalOpen.set(false);
    await this.wb.backend.setUnsavedChangesState(false);
    if (pending.kind === 'switchProject') {
      await this.wb.project.performProjectSwitch(pending.path);
    } else {
      await this.wb.backend.confirmCloseWindow();
    }
  }
}
