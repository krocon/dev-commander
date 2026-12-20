export interface InlineCodeRequest {
  readonly providerId: string;
  readonly model: string;
  readonly filePath: string;
  readonly language: string;
  readonly originalCode: string;
  readonly prompt: string;
  readonly previousProposal?: string;
  readonly workspaceRoot?: string | null;
}

export interface InlineCodeProposal {
  readonly originalCode: string;
  readonly proposedCode: string;
  readonly summary: string;
  readonly providerLabel: string;
  readonly model: string;
}

export type InlineCompletionMode = 'disabled' | 'localFim' | 'cloudFim';
export type InlineCompletionStatusKind = 'local' | 'cloud' | 'off' | 'noModel';

export interface InlineCompletionTelemetry {
  readonly sampleCount: number;
  readonly cacheHits: number;
  readonly lastLatencyMs?: number | null;
  readonly p50LatencyMs?: number | null;
  readonly p95LatencyMs?: number | null;
  readonly targetLocalMs: number;
  readonly targetCloudMs: number;
}

export interface InlineCompletionStatusDto {
  readonly state: InlineCompletionStatusKind;
  readonly configuredMode: InlineCompletionMode;
  readonly activeModel?: string | null;
  readonly activeProviderLabel?: string | null;
  readonly localModelsCount: number;
  readonly cloudProviderAvailable: boolean;
  readonly cloudProviderLabel?: string | null;
  readonly cloudOptInRecommended: boolean;
  readonly telemetry: InlineCompletionTelemetry;
}

export interface InlineCompletionRecentEdit {
  readonly filePath: string;
  readonly line: number;
  readonly snippet: string;
}

export interface InlineCompletionOpenTabContext {
  readonly path: string;
  readonly language: string;
  readonly header: string;
}

export interface InlineCompletionRequest {
  readonly requestId: string;
  readonly bufferId?: string;
  readonly filePath: string;
  readonly language: string;
  readonly prefix: string;
  readonly suffix: string;
  readonly mode?: InlineCompletionMode;
  readonly multiline?: boolean;
  readonly maxCandidates?: number;
  readonly model?: string | null;
  readonly providerId?: string | null;
  readonly baseUrl?: string | null;
  readonly workspaceRoot?: string | null;
  readonly openTabs?: readonly InlineCompletionOpenTabContext[];
  readonly recentEdits?: readonly InlineCompletionRecentEdit[];
  readonly imports?: readonly string[];
  readonly indexSignatures?: readonly string[];
}

export type NextEditMode = 'disabled' | 'localEditModel' | 'cloudFastModel';

export interface NextEditHistoryEntry {
  readonly filePath: string;
  readonly version: number;
  readonly startLine: number;
  readonly endLine: number;
  readonly oldText: string;
  readonly newText: string;
}

export interface NextEditOpenFileWindow {
  readonly bufferId: string;
  readonly filePath: string;
  readonly language: string;
  readonly documentVersion: number;
  readonly startLine: number;
  readonly content: string;
}

export interface NextEditRequest {
  readonly requestId: string;
  readonly bufferId: string;
  readonly filePath: string;
  readonly language: string;
  readonly documentVersion: number;
  readonly caretLine: number;
  readonly caretColumn: number;
  readonly windowStartLine?: number;
  readonly documentWindow: string;
  readonly recentEdits?: readonly NextEditHistoryEntry[];
  readonly openFiles?: readonly NextEditOpenFileWindow[];
  readonly mode?: NextEditMode;
  readonly model?: string | null;
  readonly providerId?: string | null;
  readonly baseUrl?: string | null;
  readonly workspaceRoot?: string | null;
}

export interface NextEditProposal {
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

export interface NextEditResponse {
  readonly requestId: string;
  readonly proposal?: NextEditProposal | null;
  readonly cancelled: boolean;
  readonly stale: boolean;
  readonly excludedByIgnore: boolean;
  readonly redactedSecrets: number;
  readonly latencyMs: number;
}

export type StreamInlineEditScopeMode = 'selection' | 'enclosingBlock' | 'insertAtCaret';

export interface InlineEditTurn {
  readonly instruction: string;
  readonly proposedCode: string;
}

export interface InlineEditStreamEvent {
  readonly streamId: string;
  readonly deltaText: string;
  readonly fullText: string;
  readonly done: boolean;
  readonly error?: string | null;
  readonly providerLabel?: string | null;
  readonly model?: string | null;
  readonly activeRulesCount: number;
}

export type TerminalFixCommandRisk = 'readOnly' | 'modifiesFiles' | 'destructive';

export interface TerminalErrorFixResult {
  readonly explanation: string;
  readonly rootCause: string;
  readonly suggestedCommand?: string | null;
  readonly risk: TerminalFixCommandRisk;
  readonly requiresConfirmation: boolean;
  readonly shell: string;
  readonly redactedSecrets: number;
  readonly providerLabel: string;
  readonly model: string;
}

export interface InlineCompletionCandidate {
  readonly text: string;
  readonly displayText: string;
  readonly providerLabel: string;
  readonly model: string;
  readonly fromCache: boolean;
}

export interface InlineCompletionResponse {
  readonly requestId: string;
  readonly candidates: readonly InlineCompletionCandidate[];
  readonly cancelled: boolean;
  readonly fromCache: boolean;
  readonly excludedByIgnore: boolean;
  readonly redactedSecrets: number;
  readonly latencyMs: number;
}

export interface LocalFimModelInfo {
  readonly name: string;
  readonly family: string;
  readonly sizeBytes: number;
  readonly supportsNativeFim: boolean;
  readonly recommended: boolean;
}

export interface InlineAiAcceptEvent {
  readonly filePath: string;
  readonly originalCode: string;
  readonly acceptedCode: string;
  readonly prompt: string;
  readonly atomicUndoLabel: string;
}

export interface AiCodeApplyRequest {
  readonly language: string;
  readonly code: string;
  readonly sourceMessageId: string;
}

export type AiMarkdownSegment =
  | {
      readonly kind: 'text';
      readonly text: string;
    }
  | {
      readonly kind: 'code';
      readonly language: string;
      readonly code: string;
    };
