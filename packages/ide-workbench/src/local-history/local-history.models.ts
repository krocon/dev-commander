import { HistorySnapshot } from '../project-explorer/project-explorer.models';

export type LocalHistoryDialogMode = 'file' | 'selection' | 'project' | 'recentChanges';

export interface LocalHistorySelectionRange {
  readonly startLine: number;
  readonly endLine: number;
}

export interface LocalHistoryRevertEvent {
  readonly filePath: string;
  readonly content: string;
  readonly snapshotId: string | null;
  readonly label: string;
}

export interface LocalHistoryLabelCreatedEvent {
  readonly filePath: string;
  readonly label: string;
  readonly snapshot: HistorySnapshot;
}
