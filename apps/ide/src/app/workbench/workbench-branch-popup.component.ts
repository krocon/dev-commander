import {
  Component,
  ElementRef,
  afterRenderEffect,
  computed,
  effect,
  inject,
  input,
  signal,
  untracked,
  viewChild,
} from '@angular/core';
import type { BranchRef } from '@dev-commander/git-browser/backend';
import {
  DcIconComponent,
  DcIconName,
  KeyboardDispatcherService,
  TooltipDirective,
  onGlobalPointerDown,
} from '@dev-commander/ui-kit';
import { IdeWorkbenchController } from './ide-workbench.controller';

interface BranchQuickAction {
  readonly id: string;
  readonly label: string;
  readonly icon: DcIconName | null;
  readonly shortcut: string;
  readonly group: 1 | 2;
  readonly run: () => void;
}

type PopupSubview =
  | { readonly kind: 'main' }
  | { readonly kind: 'refActions'; readonly ref: BranchRef }
  | { readonly kind: 'newBranch'; readonly startPoint: string | null }
  | { readonly kind: 'rename'; readonly ref: BranchRef }
  | { readonly kind: 'checkoutRef' };

function detectNativePopoverSupport(): boolean {
  return typeof HTMLElement !== 'undefined' && 'showPopover' in HTMLElement.prototype;
}

function formatCompactShortcut(raw: string, isMac: boolean): string {
  if (!raw || !isMac) {
    return raw;
  }
  return raw
    .replace(/Shift\+/g, '⇧')
    .replace(/Alt\+/g, '⌥')
    .replace(/Ctrl\+/g, '⌃')
    .replace(/Cmd\+/g, '⌘');
}

function shortBranchName(ref: BranchRef): string {
  if (ref.kind === 'local' && ref.name.startsWith('heads/')) {
    return ref.name.slice('heads/'.length);
  }
  if (ref.kind === 'tag' && ref.name.startsWith('tags/')) {
    return ref.name.slice('tags/'.length);
  }
  return ref.name;
}

@Component({
  selector: 'dc-workbench-branch-popup',
  imports: [DcIconComponent, TooltipDirective],
  templateUrl: './workbench-branch-popup.component.html',
  styleUrl: './workbench-branch-popup.component.css',
  host: {
    '(window:resize)': 'onWindowResize()',
  },
})
export class WorkbenchBranchPopupComponent {
  readonly wb = inject(IdeWorkbenchController);
  private readonly dispatcher = inject(KeyboardDispatcherService);
  private readonly hostRef = inject(ElementRef<HTMLElement>);

  readonly triggerEl = input<HTMLElement | null>(null);

  private readonly popupRef = viewChild<ElementRef<HTMLElement>>('popupEl');
  private readonly searchInputRef = viewChild<ElementRef<HTMLInputElement>>('searchInput');
  private readonly formInputRef = viewChild<ElementRef<HTMLInputElement>>('formInput');

  readonly supportsNativePopover = detectNativePopoverSupport();

  readonly query = signal('');
  readonly branches = signal<readonly BranchRef[]>([]);
  readonly loading = signal(false);
  readonly busy = signal(false);
  readonly notARepo = signal(false);
  readonly localOpen = signal(true);
  readonly remoteOpen = signal(false);
  readonly tagsOpen = signal(false);
  readonly subview = signal<PopupSubview>({ kind: 'main' });
  readonly formValue = signal('');
  readonly checkoutNewBranch = signal(true);

  readonly fallbackLeftPx = signal(12);
  readonly fallbackTopPx = signal(44);
  readonly fallbackMaxHeightPx = signal(520);

  readonly currentHeadName = computed(() => {
    const head = this.branches().find((b) => b.kind === 'local' && b.isHead);
    if (head) {
      return shortBranchName(head);
    }
    const label = this.wb.gitBranchLabel();
    return label && label !== 'no-git' && label !== 'detached' ? label : '';
  });

  private readonly quickActions = computed<readonly BranchQuickAction[]>(() => {
    const isMac = this.wb.isMacPlatform();
    const sc = (id: string) =>
      formatCompactShortcut(this.dispatcher.getShortcutForAction(id), isMac);
    return [
      {
        id: 'updateProject',
        label: this.wb.i18n.t('git.branchPopup.updateProject'),
        icon: 'download',
        shortcut: sc('git.updateProject'),
        group: 1,
        run: () => this.runAction('git.updateProject'),
      },
      {
        id: 'commit',
        label: this.wb.i18n.t('git.branchPopup.commit'),
        icon: 'git-commit',
        shortcut: sc('git.commit'),
        group: 1,
        run: () => this.runAction('git.commit'),
      },
      {
        id: 'push',
        label: this.wb.i18n.t('git.branchPopup.push'),
        icon: 'upload',
        shortcut: sc('git.push'),
        group: 1,
        run: () => this.runAction('git.push'),
      },
      {
        id: 'newBranch',
        label: this.wb.i18n.t('git.branchPopup.newBranch'),
        icon: 'plus',
        shortcut: sc('git.newBranch'),
        group: 2,
        run: () => this.openNewBranchForm(null),
      },
      {
        id: 'newWorktree',
        label: this.wb.i18n.t('git.branchPopup.newWorktree'),
        icon: 'git-branch',
        shortcut: sc('git.newWorktree'),
        group: 2,
        run: () => this.runAction('git.newWorktree'),
      },
      {
        id: 'checkoutRef',
        label: this.wb.i18n.t('git.branchPopup.checkoutRef'),
        icon: null,
        shortcut: '',
        group: 2,
        run: () => this.openCheckoutRefForm(),
      },
    ];
  });

  readonly filteredGroup1Actions = computed(() => this.filterActions(1));
  readonly filteredGroup2Actions = computed(() => this.filterActions(2));

  private readonly localBranches = computed(() =>
    [...this.branches().filter((b) => b.kind === 'local')].sort((a, b) => {
      if (a.isHead !== b.isHead) return a.isHead ? -1 : 1;
      return shortBranchName(a).localeCompare(shortBranchName(b));
    }),
  );

  private readonly remoteBranches = computed(() =>
    [...this.branches().filter((b) => b.kind === 'remote')].sort((a, b) =>
      a.name.localeCompare(b.name),
    ),
  );

  private readonly tagRefs = computed(() =>
    [...this.branches().filter((b) => b.kind === 'tag')].sort((a, b) =>
      shortBranchName(b).localeCompare(shortBranchName(a)),
    ),
  );

  readonly filteredLocal = computed(() => this.filterRefs(this.localBranches()));
  readonly filteredRemote = computed(() => this.filterRefs(this.remoteBranches()));
  readonly filteredTags = computed(() => this.filterRefs(this.tagRefs()));

  readonly isLocalOpen = computed(() => this.localOpen() || this.query().trim().length > 0);
  readonly isRemoteOpen = computed(
    () => this.remoteOpen() || (this.query().trim().length > 0 && this.filteredRemote().length > 0),
  );
  readonly isTagsOpen = computed(
    () => this.tagsOpen() || (this.query().trim().length > 0 && this.filteredTags().length > 0),
  );

  private readonly remoteLookup = computed(() => {
    const map = new Map<string, string>();
    for (const r of this.remoteBranches()) {
      const slash = r.name.indexOf('/');
      if (slash > 0) {
        const short = r.name.slice(slash + 1);
        if (!map.has(short) || r.name.startsWith('origin/')) {
          map.set(short, r.name);
        }
      }
    }
    return map;
  });

  constructor() {
    onGlobalPointerDown((event) => this.onDocumentPointerDown(event));
    effect(() => {
      const trigger = this.triggerEl();
      if (trigger) {
        untracked(() => this.updatePopupPosition(trigger));
      }
    });

    // Run after Angular applies `[attr.popover]` so `showPopover()` does not throw NotSupportedError.
    afterRenderEffect((onCleanup) => {
      const el = this.popupRef()?.nativeElement;
      if (!el || !this.supportsNativePopover) {
        return;
      }
      try {
        if (!el.matches(':popover-open')) {
          el.showPopover();
        }
      } catch {
        // Ignore partial popover implementations.
      }
      onCleanup(() => {
        try {
          if (el.matches(':popover-open')) {
            el.hidePopover();
          }
        } catch {
          // Ignore if detached.
        }
      });
    });

    effect(() => {
      const root = this.wb.activeProjectRoot();
      untracked(() => {
        void this.loadBranches(root);
        queueMicrotask(() => this.searchInputRef()?.nativeElement.focus({ preventScroll: true }));
      });
    });
  }

  shortName(ref: BranchRef): string {
    return shortBranchName(ref);
  }

  trackingLabelFor(branch: BranchRef): string | null {
    return this.remoteLookup().get(shortBranchName(branch)) ?? null;
  }

  onSearchInput(event: Event): void {
    this.query.set((event.target as HTMLInputElement | null)?.value ?? '');
  }

  onFormInput(event: Event): void {
    this.formValue.set((event.target as HTMLInputElement | null)?.value ?? '');
  }

  onCheckoutCheckbox(event: Event): void {
    this.checkoutNewBranch.set(Boolean((event.target as HTMLInputElement | null)?.checked));
  }

  onDocumentPointerDown(event: PointerEvent): void {
    const target = event.target as Node | null;
    if (!target) {
      return;
    }
    if (this.hostRef.nativeElement.contains(target) || this.triggerEl()?.contains(target)) {
      return;
    }
    this.close(false);
  }

  onWindowResize(): void {
    const trigger = this.triggerEl();
    if (trigger) {
      this.updatePopupPosition(trigger);
    }
  }

  onPopupKeydown(event: KeyboardEvent): void {
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      if (this.subview().kind !== 'main') {
        this.returnToMain();
        return;
      }
      if (this.query().length > 0) {
        this.query.set('');
        return;
      }
      this.close(true);
      return;
    }

    if ((event.key === 'ArrowDown' || event.key === 'ArrowUp') && this.subview().kind === 'main') {
      const rows = Array.from(
        this.popupRef()?.nativeElement.querySelectorAll<HTMLButtonElement>(
          '.bp-row:not(:disabled), .bp-section-toggle',
        ) ?? [],
      );
      if (rows.length === 0) {
        return;
      }
      const active = document.activeElement as HTMLElement | null;
      const idx = rows.indexOf(active as HTMLButtonElement);
      event.preventDefault();
      const next =
        idx < 0
          ? event.key === 'ArrowDown'
            ? 0
            : rows.length - 1
          : (idx + (event.key === 'ArrowDown' ? 1 : -1) + rows.length) % rows.length;
      rows[next].focus();
    }
  }

  runAction(actionId: string): void {
    this.close(false);
    void this.wb.actionCatalog.execute(actionId);
  }

  openGitSettings(): void {
    this.close(false);
    this.wb.openSettings('version-control');
  }

  async runFetch(): Promise<void> {
    const root = this.wb.activeProjectRoot();
    if (!root || this.busy()) {
      return;
    }
    if (!this.wb.gitBackend.fetch) {
      this.runAction('git.fetch');
      return;
    }
    this.busy.set(true);
    try {
      await this.wb.git.runGitExclusive(root, () => this.wb.gitBackend.fetch!(root));
      await this.loadBranches(root);
      await this.wb.git.refreshGitStatusesOnly(root);
      this.wb.toastService.show(this.wb.i18n.t('git.toast.fetched'), { severity: 'success' });
    } catch (err) {
      this.reportGitError(err);
    } finally {
      this.busy.set(false);
    }
  }

  openRefActions(ref: BranchRef): void {
    this.subview.set({ kind: 'refActions', ref });
  }

  openNewBranchForm(startPoint: string | null): void {
    this.formValue.set('');
    this.checkoutNewBranch.set(true);
    this.subview.set({ kind: 'newBranch', startPoint });
    this.focusFormInput();
  }

  openRenameForm(ref: BranchRef): void {
    this.formValue.set(shortBranchName(ref));
    this.subview.set({ kind: 'rename', ref });
    this.focusFormInput();
  }

  openCheckoutRefForm(): void {
    this.formValue.set('');
    this.subview.set({ kind: 'checkoutRef' });
    this.focusFormInput();
  }

  returnToMain(): void {
    this.subview.set({ kind: 'main' });
    queueMicrotask(() => this.searchInputRef()?.nativeElement.focus({ preventScroll: true }));
  }

  onBranchDoubleClick(ref: BranchRef): void {
    if (!ref.isHead) {
      void this.checkoutRef(ref);
    }
  }

  async checkoutRef(ref: BranchRef): Promise<void> {
    const target = ref.kind === 'remote' ? ref.name : shortBranchName(ref);
    await this.performCheckout(target);
  }

  async submitCheckoutRef(event: Event): Promise<void> {
    event.preventDefault();
    const target = this.formValue().trim();
    if (!target) {
      return;
    }
    await this.performCheckout(target);
  }

  async submitNewBranch(event: Event, startPoint: string | null): Promise<void> {
    event.preventDefault();
    const name = this.formValue().trim();
    const root = this.wb.activeProjectRoot();
    if (!name || !root || this.busy()) {
      return;
    }
    this.busy.set(true);
    try {
      await this.wb.git.runGitExclusive(root, () =>
        this.wb.gitBackend.createBranch(
          root,
          name,
          startPoint ?? undefined,
          this.checkoutNewBranch(),
        ),
      );
      await this.wb.git.refreshGitStatusesOnly(root);
      this.wb.toastService.show(this.wb.i18n.t('git.branchPopup.toastCreated', { name }), {
        severity: 'success',
      });
      this.close(false);
    } catch (err) {
      this.reportGitError(err);
    } finally {
      this.busy.set(false);
    }
  }

  async submitRename(event: Event, ref: BranchRef): Promise<void> {
    event.preventDefault();
    const nextName = this.formValue().trim();
    const root = this.wb.activeProjectRoot();
    const oldName = shortBranchName(ref);
    if (
      !nextName ||
      nextName === oldName ||
      !root ||
      !this.wb.gitBackend.renameBranch ||
      this.busy()
    ) {
      return;
    }
    this.busy.set(true);
    try {
      await this.wb.git.runGitExclusive(root, () =>
        this.wb.gitBackend.renameBranch!(root, oldName, nextName),
      );
      await this.wb.git.refreshGitStatusesOnly(root);
      this.wb.toastService.show(
        this.wb.i18n.t('git.branchPopup.toastRenamed', { name: nextName }),
        { severity: 'success' },
      );
      this.close(false);
    } catch (err) {
      this.reportGitError(err);
    } finally {
      this.busy.set(false);
    }
  }

  async mergeRef(ref: BranchRef): Promise<void> {
    const root = this.wb.activeProjectRoot();
    const name = shortBranchName(ref);
    const head = this.currentHeadName();
    if (!root || this.busy()) {
      return;
    }
    this.busy.set(true);
    try {
      const res = await this.wb.git.runGitExclusive(root, () =>
        this.wb.gitBackend.mergeBranch(root, ref.kind === 'remote' ? ref.name : name),
      );
      await this.wb.git.refreshGitStatusesOnly(root);
      this.wb.toastService.show(
        res.hasConflicts
          ? this.wb.i18n.t('git.branchPopup.toastMergeConflicts', { name })
          : this.wb.i18n.t('git.branchPopup.toastMerged', { name, head }),
        { severity: res.hasConflicts ? 'warning' : 'success' },
      );
      this.close(false);
    } catch (err) {
      this.reportGitError(err);
    } finally {
      this.busy.set(false);
    }
  }

  async rebaseOntoRef(ref: BranchRef): Promise<void> {
    const root = this.wb.activeProjectRoot();
    const name = shortBranchName(ref);
    const head = this.currentHeadName();
    if (!root || !this.wb.gitBackend.rebase || this.busy()) {
      return;
    }
    this.busy.set(true);
    try {
      const res = await this.wb.git.runGitExclusive(root, () =>
        this.wb.gitBackend.rebase!(root, ref.kind === 'remote' ? ref.name : name),
      );
      await this.wb.git.refreshGitStatusesOnly(root);
      this.wb.toastService.show(
        res.hasConflicts
          ? this.wb.i18n.t('git.branchPopup.toastRebaseConflicts', { name })
          : this.wb.i18n.t('git.branchPopup.toastRebased', { head, name }),
        { severity: res.hasConflicts ? 'warning' : 'success' },
      );
      this.close(false);
    } catch (err) {
      this.reportGitError(err);
    } finally {
      this.busy.set(false);
    }
  }

  async deleteLocalBranch(ref: BranchRef): Promise<void> {
    const root = this.wb.activeProjectRoot();
    const name = shortBranchName(ref);
    if (!root || ref.isHead || this.busy()) {
      return;
    }
    this.busy.set(true);
    try {
      await this.wb.git.runGitExclusive(root, () =>
        this.wb.gitBackend.deleteBranch(root, name, false),
      );
      await this.loadBranches(root);
      await this.wb.git.refreshGitStatusesOnly(root);
      this.wb.toastService.show(this.wb.i18n.t('git.branchPopup.toastDeleted', { name }), {
        severity: 'success',
      });
      this.returnToMain();
    } catch (err) {
      this.reportGitError(err);
    } finally {
      this.busy.set(false);
    }
  }

  async deleteTag(ref: BranchRef): Promise<void> {
    const root = this.wb.activeProjectRoot();
    const name = shortBranchName(ref);
    if (!root || !this.wb.gitBackend.deleteTag || this.busy()) {
      return;
    }
    this.busy.set(true);
    try {
      await this.wb.git.runGitExclusive(root, () => this.wb.gitBackend.deleteTag!(root, name));
      await this.loadBranches(root);
      this.wb.toastService.show(this.wb.i18n.t('git.branchPopup.toastDeleted', { name }), {
        severity: 'success',
      });
      this.returnToMain();
    } catch (err) {
      this.reportGitError(err);
    } finally {
      this.busy.set(false);
    }
  }

  close(restoreFocus: boolean): void {
    const trigger = this.triggerEl();
    this.wb.branchPopupOpen.set(false);
    this.wb.branchPopupTrigger.set(null);
    if (restoreFocus) {
      trigger?.focus();
    }
  }

  private async performCheckout(target: string): Promise<void> {
    const root = this.wb.activeProjectRoot();
    if (!root || this.busy()) {
      return;
    }
    this.busy.set(true);
    try {
      await this.wb.git.runGitExclusive(root, () =>
        this.wb.gitBackend.checkoutBranch(root, target),
      );
      await this.wb.git.refreshGitStatusesOnly(root);
      this.wb.toastService.show(
        this.wb.i18n.t('git.branchPopup.toastCheckedOut', { name: target }),
        { severity: 'success' },
      );
      this.close(false);
    } catch (err) {
      this.reportGitError(err);
    } finally {
      this.busy.set(false);
    }
  }

  private async loadBranches(root: string): Promise<void> {
    if (!root || this.wb.gitBranchLabel() === 'no-git') {
      this.branches.set([]);
      this.notARepo.set(true);
      return;
    }
    this.loading.set(true);
    this.notARepo.set(false);
    try {
      const refs = await this.wb.gitBackend.listBranchesAndTags(root);
      this.branches.set(refs);
    } catch {
      this.branches.set([]);
      this.notARepo.set(true);
    } finally {
      this.loading.set(false);
    }
  }

  private filterActions(group: 1 | 2): readonly BranchQuickAction[] {
    const needle = this.query().trim().toLowerCase();
    return this.quickActions().filter(
      (a) => a.group === group && (!needle || a.label.toLowerCase().includes(needle)),
    );
  }

  private filterRefs(refs: readonly BranchRef[]): readonly BranchRef[] {
    const needle = this.query().trim().toLowerCase();
    if (!needle) {
      return refs;
    }
    return refs.filter(
      (r) =>
        shortBranchName(r).toLowerCase().includes(needle) || r.name.toLowerCase().includes(needle),
    );
  }

  private reportGitError(err: unknown): void {
    const reason = err instanceof Error ? err.message : String(err);
    this.wb.toastService.show(this.wb.i18n.t('git.branchPopup.toastOpFailed', { reason }), {
      severity: 'error',
    });
  }

  private focusFormInput(): void {
    queueMicrotask(() => {
      const el = this.formInputRef()?.nativeElement;
      if (el) {
        el.focus({ preventScroll: true });
        el.select();
      }
    });
  }

  private updatePopupPosition(triggerEl: HTMLElement): void {
    if (typeof window === 'undefined') {
      return;
    }
    const rect = triggerEl.getBoundingClientRect();
    const viewportW = window.innerWidth || 1280;
    const viewportH = window.innerHeight || 800;
    const left = Math.max(8, Math.min(rect.left, viewportW - 328));
    const top = Math.max(8, Math.round(rect.bottom + 4));
    this.fallbackLeftPx.set(Math.round(left));
    this.fallbackTopPx.set(top);
    this.fallbackMaxHeightPx.set(Math.max(200, Math.min(540, Math.round(viewportH - top - 12))));
  }
}
