import { computed, signal } from '@angular/core';
import {
  CloneErrorInfo,
  cloneErrorInfo,
  newCloneId,
  normalizeCloneHistory,
  normalizeCloneUrlInput,
  shallowDepthError,
} from './clone-repository.models';
import type {
  CloneProgressEvent,
  CloneProgressPhase,
  CloneTargetValidation,
  GitCloneApi,
} from './git-clone.api';

/**
 * `editing` -> (`authorizing`) -> `cloning` -> `done` (project open) or closed (no project);
 * `cloning` -> `cancelling` -> `editing`; a failure returns to `editing` with the error shown.
 */
export type ClonePhase = 'editing' | 'authorizing' | 'cloning' | 'cancelling' | 'done';

/** Message shown at a field: an i18n key, its parameters and whether it blocks `Clone`. */
export interface CloneFieldMessage {
  readonly key: string;
  readonly params?: Readonly<Record<string, string>>;
  readonly severity: 'error' | 'warning' | 'info';
}

/** Validation delay after the last keystroke. */
export const CLONE_VALIDATION_DEBOUNCE_MS = 250;

const DESTINATION_ERRORS: Partial<Record<CloneTargetValidation['destinationState'], string>> = {
  existsNotEmpty: 'clone.destination.notEmpty',
  parentMissing: 'clone.destination.parentMissing',
  parentNotWritable: 'clone.destination.parentNotWritable',
};

/**
 * State machine of the `Clone Repository` dialog: inputs, debounced live validation (only the
 * newest answer counts), folder release, clone with progress and cancellation. Path logic stays
 * in the backend; this class only decides which request to send.
 */
export class CloneRepositoryDialogState {
  readonly url = signal('');
  readonly destination = signal('');
  /** `Clone into` follows `<base>/<name from URL>` until the user edits it. */
  readonly autoDerive = signal(true);
  readonly baseDirectory = signal('');
  readonly shallow = signal(false);
  readonly depthText = signal('1');
  /** Optional connected hosting account ID attached to HTTPS clones. */
  readonly selectedAccountId = signal<string | null>(null);

  readonly validation = signal<CloneTargetValidation | null>(null);
  readonly validating = signal(false);
  readonly phase = signal<ClonePhase>('editing');
  readonly progress = signal<CloneProgressEvent | null>(null);
  /** Last phase announced to screen readers (changes only on a phase switch). */
  readonly announcedPhase = signal<CloneProgressPhase | null>(null);
  readonly error = signal<CloneErrorInfo | null>(null);
  readonly notice = signal<CloneFieldMessage | null>(null);
  readonly clonedPath = signal<string | null>(null);
  readonly history = signal<readonly string[]>([]);
  readonly confirmCloseOpen = signal(false);

  private seq = 0;
  private readonly validatedKey = signal('');
  private timer: ReturnType<typeof setTimeout> | null = null;
  private cloneId: string | null = null;
  private closeAfterCancel = false;

  readonly busy = computed(() => this.phase() !== 'editing' && this.phase() !== 'done');
  readonly depthError = computed(() =>
    this.shallow() ? shallowDepthError(this.depthText()) : null,
  );

  readonly urlMessage = computed<CloneFieldMessage | null>(() => {
    if (!this.url().trim()) {
      return { key: 'clone.url.required', severity: 'info' };
    }
    const v = this.currentValidation();
    if (!v) {
      return null;
    }
    if (!v.urlValid) {
      return { key: v.urlError ?? 'errors.clone.url.invalid', severity: 'error' };
    }
    if (v.urlWarnings.includes('credentialsInUrl')) {
      return { key: 'clone.url.credentialsWarning', severity: 'warning' };
    }
    if (v.urlWarnings.includes('unencrypted')) {
      return { key: 'clone.url.unencrypted', severity: 'warning' };
    }
    return null;
  });

  readonly destinationMessage = computed<CloneFieldMessage | null>(() => {
    const v = this.currentValidation();
    if (!this.url().trim() && this.autoDerive()) {
      return null;
    }
    if (!v) {
      return null;
    }
    if (v.destinationState === 'invalid') {
      return { key: v.destinationError ?? 'clone.destination.invalid', severity: 'error' };
    }
    const key = DESTINATION_ERRORS[v.destinationState];
    if (key) {
      return { key, severity: 'error' };
    }
    if (v.destinationState === 'unchecked' && v.parentToAuthorize) {
      return {
        key: 'clone.destination.needsAuthorization',
        params: { path: v.parentToAuthorize },
        severity: 'info',
      };
    }
    if (v.destinationState === 'unchecked' && !v.destination) {
      return { key: 'clone.destination.required', severity: 'info' };
    }
    return null;
  });

  readonly canClone = computed(() => {
    const v = this.currentValidation();
    if (this.phase() !== 'editing' || this.validating() || !v || this.depthError()) {
      return false;
    }
    if (!v.urlValid || !v.destination) {
      return false;
    }
    return (
      v.destinationState === 'free' ||
      v.destinationState === 'existsEmpty' ||
      (v.destinationState === 'unchecked' && !!v.parentToAuthorize)
    );
  });

  constructor(private readonly backend: GitCloneApi) {}

  /** Loads the default base folder and the history, then validates. */
  async init(): Promise<void> {
    // A failing lookup leaves the field empty (the user types a folder) instead of breaking.
    const [base, history] = await Promise.all([
      Promise.resolve()
        .then(() => this.backend.defaultCloneDirectory())
        .catch(() => ''),
      Promise.resolve()
        .then(() => this.backend.cloneUrlHistory())
        .catch(() => [] as readonly string[]),
    ]);
    this.baseDirectory.set(base);
    this.history.set(normalizeCloneHistory(history));
    await this.validateNow();
  }

  setUrl(value: string): void {
    this.url.set(value);
    this.error.set(null);
    this.notice.set(null);
    this.scheduleValidation();
  }

  /** Normalizes a pasted or picked URL (`git clone ` prefix, surrounding whitespace). */
  setUrlNormalized(value: string): void {
    this.setUrl(normalizeCloneUrlInput(value));
  }

  /** Selects a repository from a hosting browser: sets URL & account and validates immediately. */
  selectHostedRepository(url: string, accountId: string | null): void {
    this.url.set(url);
    this.selectedAccountId.set(accountId);
    this.error.set(null);
    this.notice.set(null);
    void this.validateNow();
  }

  setSelectedAccountId(accountId: string | null): void {
    this.selectedAccountId.set(accountId);
  }

  setDestination(value: string): void {
    this.autoDerive.set(false);
    this.destination.set(value);
    this.error.set(null);
    this.notice.set(null);
    this.scheduleValidation();
  }

  /** Native folder dialog; the picked folder becomes the base and derivation resumes. */
  async pickDirectory(): Promise<void> {
    const start = this.autoDerive() ? this.baseDirectory() : this.destination();
    let picked: string | null;
    try {
      picked = await this.backend.pickCloneDirectory(start || null);
    } catch (err) {
      // e.g. a filesystem root, which is never released for cloning.
      this.error.set(cloneErrorInfo(err));
      return;
    }
    if (!picked) {
      return;
    }
    this.baseDirectory.set(picked);
    this.autoDerive.set(true);
    await this.validateNow();
  }

  setShallow(on: boolean): void {
    this.shallow.set(on);
  }

  setDepth(text: string): void {
    this.depthText.set(text);
  }

  async refreshHistory(): Promise<void> {
    const history = await this.backend.cloneUrlHistory().catch(() => this.history());
    this.history.set(normalizeCloneHistory(history));
  }

  async clearHistory(): Promise<void> {
    await this.backend.clearCloneUrlHistory();
    this.history.set([]);
  }

  scheduleValidation(): void {
    if (this.timer !== null) {
      clearTimeout(this.timer);
    }
    this.validating.set(true);
    this.timer = setTimeout(() => {
      this.timer = null;
      void this.validateNow();
    }, CLONE_VALIDATION_DEBOUNCE_MS);
  }

  /** Validates the current inputs; an answer to an older request is dropped. */
  async validateNow(): Promise<CloneTargetValidation | null> {
    if (this.timer !== null) {
      clearTimeout(this.timer);
      this.timer = null;
    }
    const seq = ++this.seq;
    const key = this.inputKey();
    const auto = this.autoDerive();
    this.validating.set(true);
    try {
      const result = await this.backend.validateCloneTarget({
        url: this.url(),
        destination: auto ? null : this.destination(),
        baseDirectory: auto ? this.baseDirectory() : null,
      });
      if (seq !== this.seq) {
        return null;
      }
      if (auto) {
        this.destination.set(result.destination ?? '');
      }
      this.validatedKey.set(key);
      this.validation.set(result);
      return result;
    } catch (err) {
      if (seq === this.seq) {
        this.validation.set(null);
        this.error.set(cloneErrorInfo(err));
      }
      return null;
    } finally {
      if (seq === this.seq) {
        this.validating.set(false);
      }
    }
  }

  /**
   * Starts the clone: releases the parent folder first when needed (native dialog), validates
   * again and clones. Resolves with the new repository path, `null` when nothing was cloned.
   */
  async clone(onProgress?: (event: CloneProgressEvent) => void): Promise<string | null> {
    if (!this.canClone()) {
      return null;
    }
    let validation = this.validation();
    if (validation && !validation.parentAuthorized && validation.parentToAuthorize) {
      this.phase.set('authorizing');
      let allowed = false;
      try {
        allowed = await this.backend.authorizeCloneParent(validation.parentToAuthorize);
      } catch (err) {
        this.phase.set('editing');
        this.error.set(cloneErrorInfo(err));
        return null;
      }
      if (!allowed) {
        this.phase.set('editing');
        this.notice.set({
          key: 'clone.authorize.declined',
          params: { path: validation.parentToAuthorize },
          severity: 'error',
        });
        return null;
      }
      this.phase.set('editing');
      validation = await this.validateNow();
      if (!validation || !this.canClone() || !validation.parentAuthorized) {
        return null;
      }
    }
    const destination = validation?.destination ?? this.destination();
    const depth = this.shallow() ? Number(this.depthText().trim()) : null;
    const id = newCloneId();
    this.cloneId = id;
    this.phase.set('cloning');
    this.error.set(null);
    this.notice.set(null);
    this.progress.set({ phase: 'connecting', percent: null, message: '' });
    this.announcedPhase.set('connecting');
    try {
      const accountId = this.selectedAccountId();
      const path = await this.backend.startClone(
        {
          url: normalizeCloneUrlInput(this.url()),
          destination,
          depth,
          ...(accountId ? { accountId } : {}),
        },
        id,
        (event) => {
          this.progress.set(event);
          if (event.phase !== this.announcedPhase()) {
            this.announcedPhase.set(event.phase);
          }
          onProgress?.(event);
        },
      );
      this.clonedPath.set(path);
      this.phase.set('done');
      void this.refreshHistory();
      return path;
    } catch (err) {
      const info = cloneErrorInfo(err);
      this.phase.set('editing');
      this.progress.set(null);
      if (info.kind === 'cancelled' && info.leftover) {
        this.notice.set({
          key: info.leftover.key,
          params: { path: info.leftover.path },
          severity: 'warning',
        });
      } else if (info.kind === 'cancelled') {
        this.notice.set({ key: 'clone.cancelled', severity: 'info' });
      } else {
        this.error.set(info);
      }
      void this.validateNow();
      return null;
    } finally {
      this.cloneId = null;
      this.confirmCloseOpen.set(false);
    }
  }

  /** `Cancel Clone`: asks the backend to stop; `clone()` resolves once Git is gone. */
  async cancel(): Promise<void> {
    const id = this.cloneId;
    if (!id || this.phase() !== 'cloning') {
      return;
    }
    this.phase.set('cancelling');
    await this.backend.cancelClone(id).catch(() => false);
  }

  /** Escape / close while busy: ask first. Returns whether the dialog may close now. */
  requestClose(): boolean {
    if (this.busy()) {
      this.confirmCloseOpen.set(true);
      return false;
    }
    return true;
  }

  /** `Cancel Clone and Close` in the confirmation. */
  async cancelAndClose(): Promise<void> {
    this.closeAfterCancel = true;
    this.confirmCloseOpen.set(false);
    await this.cancel();
  }

  /** Whether the dialog should close once the cancelled clone has finished. */
  shouldCloseAfterCancel(): boolean {
    return this.closeAfterCancel;
  }

  dispose(): void {
    if (this.timer !== null) {
      clearTimeout(this.timer);
      this.timer = null;
    }
    if (this.cloneId) {
      void this.backend.cancelClone(this.cloneId).catch(() => false);
    }
  }

  private currentValidation(): CloneTargetValidation | null {
    return this.validatedKey() === this.inputKey() ? this.validation() : null;
  }

  private inputKey(): string {
    return JSON.stringify([
      this.url(),
      this.autoDerive() ? null : this.destination(),
      this.autoDerive() ? this.baseDirectory() : null,
    ]);
  }
}
