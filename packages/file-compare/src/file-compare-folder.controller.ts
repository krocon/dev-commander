import { signal } from '@angular/core';
import { DiffBackendApi, DirDiffEntry, DirDiffFilter, FileComparePair } from './diff-backend.api';

export interface FolderControllerHost {
  readonly backend: DiffBackendApi;
  readonly leftDir: () => string;
  readonly rightDir: () => string;
  readonly setLeftDir: (value: string) => void;
  readonly setRightDir: (value: string) => void;
  readonly setStatusBanner: (msg: string | null) => void;
  readonly openPairInSideBySide: (pair: FileComparePair) => void;
}

/**
 * Encapsulates directory comparison state, filtering, synchronization and pair opening
 * for `FileCompareComponent`.
 */
export class FileCompareFolderController {
  readonly folderUseSha256 = signal<boolean>(true);
  readonly folderFilter = signal<DirDiffFilter>('all');
  readonly folderEntries = signal<readonly DirDiffEntry[]>([]);
  readonly selectedFolderEntry = signal<DirDiffEntry | null>(null);

  constructor(private readonly host: FolderControllerHost) {}

  onDirInput(side: 'left' | 'right', event: Event): void {
    const value = (event.target as HTMLInputElement).value;
    if (side === 'left') {
      this.host.setLeftDir(value);
    } else {
      this.host.setRightDir(value);
    }
  }

  toggleFolderSha256(): void {
    this.folderUseSha256.update((prev) => !prev);
  }

  setFolderFilter(filter: DirDiffFilter): void {
    this.folderFilter.set(filter);
  }

  refreshFolderCompare(): void {
    void this.loadFolderEntries(
      this.host.leftDir(),
      this.host.rightDir(),
      this.folderUseSha256(),
      this.folderFilter(),
    );
  }

  async openSelectedFolderEntry(): Promise<void> {
    const entry = this.selectedFolderEntry();
    if (!entry || entry.isDir) {
      return;
    }
    await this.openFolderEntryInSideBySide(entry);
  }

  async openFolderEntryInSideBySide(entry: DirDiffEntry): Promise<void> {
    const pair = await this.host.backend.readFilePair(
      this.host.leftDir(),
      this.host.rightDir(),
      entry.relPath,
    );
    this.host.openPairInSideBySide(pair);
  }

  async syncSelectedEntry(direction: 'leftToRight' | 'rightToLeft'): Promise<void> {
    const entry = this.selectedFolderEntry();
    if (!entry) {
      return;
    }
    if (direction === 'leftToRight') {
      await this.host.backend.syncEntryLeftToRight(
        this.host.leftDir(),
        this.host.rightDir(),
        entry.relPath,
      );
    } else {
      await this.host.backend.syncEntryRightToLeft(
        this.host.leftDir(),
        this.host.rightDir(),
        entry.relPath,
      );
    }
    await this.loadFolderEntries(
      this.host.leftDir(),
      this.host.rightDir(),
      this.folderUseSha256(),
      this.folderFilter(),
    );
  }

  async loadFolderEntries(
    leftDir: string,
    rightDir: string,
    useSha256: boolean,
    filter: DirDiffFilter,
  ): Promise<void> {
    if (!leftDir.trim() || !rightDir.trim()) {
      this.folderEntries.set([]);
      this.selectedFolderEntry.set(null);
      return;
    }
    try {
      const entries = await this.host.backend.compareDirectories(
        leftDir,
        rightDir,
        useSha256,
        filter,
      );
      this.folderEntries.set(entries);
      const current = this.selectedFolderEntry();
      if (current && !entries.some((e) => e.relPath === current.relPath)) {
        this.selectedFolderEntry.set(entries[0] ?? null);
      } else if (!current && entries.length > 0) {
        this.selectedFolderEntry.set(entries[0]);
      }
    } catch (err) {
      this.folderEntries.set([]);
      this.selectedFolderEntry.set(null);
      this.host.setStatusBanner(
        err instanceof Error ? err.message : 'Failed to compare directories.',
      );
    }
  }
}
