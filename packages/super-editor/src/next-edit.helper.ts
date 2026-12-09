import { EditorPosition } from './editor-backend.models';

/**
 * Version-anchored Next-Edit proposal rendered inside `<dc-super-editor>`.
 */
export interface EditorNextEditProposal {
  readonly proposalId: string;
  readonly targetBufferId: string;
  readonly targetFilePath: string;
  readonly expectedVersion: number;
  readonly startLine: number;
  readonly startColumn: number;
  readonly endLine: number;
  readonly endColumn: number;
  readonly originalText: string;
  readonly replacementText: string;
  readonly rationale: string;
  readonly providerLabel: string;
  readonly model: string;
  readonly latencyMs: number;
}

export interface NextEditSuppressionState {
  readonly isComposing: boolean;
  readonly hasActiveSnippet: boolean;
  readonly completionPopupOpen: boolean;
  readonly readOnly: boolean;
  readonly largeFileMode: boolean;
  readonly inlineEditOpen: boolean;
}

/**
 * Returns `true` when Next-Edit prediction MUST be strictly suppressed (IME composition,
 * active snippet tabstop session, open completion popup, read-only, large file, or active inline edit).
 */
export function isNextEditSuppressed(state: NextEditSuppressionState): boolean {
  return (
    state.isComposing ||
    state.hasActiveSnippet ||
    state.completionPopupOpen ||
    state.readOnly ||
    state.largeFileMode ||
    state.inlineEditOpen
  );
}

/**
 * Returns `true` when `proposal` is still valid for the given live buffer id and version.
 */
export function isNextEditProposalFresh(
  proposal: EditorNextEditProposal,
  activeBufferId: string,
  currentVersion: number,
): boolean {
  if (proposal.targetBufferId !== activeBufferId) {
    // Cross-file proposal remains valid until the target buffer itself mutates.
    return true;
  }
  return proposal.expectedVersion === currentVersion;
}

/**
 * Determines whether the editor caret is already positioned at (or inside) the Next-Edit target
 * span so `Tab` applies immediately instead of jumping first.
 */
export function isCaretAtNextEditTarget(
  proposal: EditorNextEditProposal,
  activeBufferId: string,
  caret: EditorPosition,
): boolean {
  if (proposal.targetBufferId !== activeBufferId) {
    return false;
  }
  return caret.line >= proposal.startLine && caret.line <= proposal.endLine;
}

export type NextEditTabAction = 'jump-cross-file' | 'jump-in-file' | 'apply';

/**
 * Pure keyboard state transition for `Tab` when a Next-Edit proposal is active:
 * - Different file -> `'jump-cross-file'`
 * - Same file, caret elsewhere and not yet jumped -> `'jump-in-file'`
 * - Same file, caret at target (or already jumped) -> `'apply'`
 */
export function resolveNextEditTabAction(
  proposal: EditorNextEditProposal,
  activeBufferId: string,
  caret: EditorPosition,
  alreadyJumped: boolean,
): NextEditTabAction {
  if (proposal.targetBufferId !== activeBufferId) {
    return 'jump-cross-file';
  }
  if (alreadyJumped || isCaretAtNextEditTarget(proposal, activeBufferId, caret)) {
    return 'apply';
  }
  return 'jump-in-file';
}
