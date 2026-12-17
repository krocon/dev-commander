import {
  Component,
  DestroyRef,
  ElementRef,
  OnInit,
  computed,
  effect,
  inject,
  input,
  output,
  signal,
  viewChild,
  viewChildren,
} from '@angular/core';
import { DcIconComponent, onGlobalPointerDownOutside } from '@dev-commander/ui-kit';
import {
  TerminalAiCommandGenerator,
  TerminalErrorFixExplainer,
  TerminalExplainErrorEvent,
  TerminalSharedMode,
  redactTerminalSecrets,
} from './shell-ai-agent';
import { ShellAiPromptBarComponent } from './shell-ai-prompt-bar.component';
import {
  CustomProfileSpec,
  SHELL_BACKEND_API,
  ShellFileLinkEvent,
  ShellKind,
  ShellOutputChunk,
  ShellProfile,
  ShellSessionInfo,
} from './shell-backend.api';
import { ShellTabBarComponent, ShellTabHeaderItem } from './shell-tab-bar.component';
import {
  TerminalPaneViewportComponent,
  TerminalSearchStatus,
  TerminalViewportSize,
  classifyTerminalShortcut,
} from './terminal-pane-viewport.component';

const MAX_RECENT_CONTEXT_LINES = 200;
const ANSI_STRIP_REGEX =
  // eslint-disable-next-line no-control-regex
  /\x1b(?:\][^\x07\x1b]*(?:\x07|\x1b\\)|\[[0-?]*[ -/]*[@-~]|[@-Z\\-_])/g;

export type TerminalSplitMode = 'none' | 'right' | 'down';

export interface TerminalStartError {
  /** `restricted`: Workspace Trust refused the spawn. `failed`: any other start error. */
  readonly kind: 'restricted' | 'failed';
  readonly message: string;
  readonly cwd: string;
}

/**
 * Maps a rejected `spawnSession` (structured `DcError` from Tauri, `Error`, or string)
 * to what the terminal panel shows.
 */
export function describeTerminalStartError(error: unknown, cwd: string): TerminalStartError {
  let code = '';
  let message = '';
  let path = '';
  if (typeof error === 'string') {
    message = error;
  } else if (error && typeof error === 'object') {
    const rec = error as { code?: unknown; message?: unknown; path?: unknown };
    code = typeof rec.code === 'string' ? rec.code : '';
    message = typeof rec.message === 'string' ? rec.message : '';
    path = typeof rec.path === 'string' ? rec.path : '';
  }
  message = message.trim() || 'Unknown error while starting the shell.';
  const restricted = code === 'permissionDenied' && /restricted mode/i.test(message);
  return {
    kind: restricted ? 'restricted' : 'failed',
    message,
    cwd: path.trim() || cwd,
  };
}

interface TerminalPaneState {
  readonly sessionId: string;
  readonly profileId: string;
  readonly cwd: string;
  readonly recentPlainLines: readonly string[];
  readonly initialReplay: readonly string[];
  readonly inputDraft: string;
  readonly lastCommand?: string;
  readonly lastExitCode?: number;
  readonly exited: boolean;
  readonly exitCode?: number;
  readonly cols: number;
  readonly rows: number;
}

interface TerminalTabState {
  readonly id: string;
  readonly title: string;
  readonly customTitle: boolean;
  readonly kind: ShellKind;
  readonly primary: TerminalPaneState;
  readonly splitMode: TerminalSplitMode;
  readonly secondary?: TerminalPaneState;
  readonly focusedPane: 'primary' | 'secondary';
}

let nextTabSeq = 1;

@Component({
  selector: 'dc-shell-console',
  imports: [
    DcIconComponent,
    ShellTabBarComponent,
    ShellAiPromptBarComponent,
    TerminalPaneViewportComponent,
  ],
  host: {
    '(keydown)': 'onHostKeydown($event)',
  },
  template: `
    <section
      class="shell-root"
      aria-label="Integrated Terminal"
      [style.--dc-term-font]="consoleFont()"
      [style.--dc-term-font-size.px]="consoleFontSize()"
    >
      <dc-shell-tab-bar
        [tabs]="tabHeaders()"
        [activeTabId]="activeTabId()"
        [activeTab]="activeTabHeader()"
        [sharedMode]="sharedMode()"
        [shellProfiles]="shellProfiles()"
        [aiAgentProfiles]="aiAgentProfiles()"
        [profileMenuOpen]="profileMenuOpen()"
        [aiMenuOpen]="aiMenuOpen()"
        [aiPromptOpen]="aiPromptOpen()"
        [searchOpen]="searchOpen()"
        [renamingTabId]="renamingTabId()"
        [renameDraft]="renameDraft()"
        (tabSelected)="selectTab($event)"
        (tabClosed)="closeTab($event)"
        (newTabRequested)="startTerminalFromUi()"
        (profileMenuToggled)="toggleProfileMenu()"
        (aiMenuToggled)="toggleAiMenu()"
        (profileSelected)="launchProfileFromUi($event)"
        (customProfileRequested)="openCustomProfileForm($event)"
        (renameStarted)="startRenameById($event)"
        (renameInput)="renameDraft.set($event)"
        (renameCommit)="commitRename($event)"
        (renameCancel)="cancelRename()"
        (splitRequested)="splitActiveTabFromUi($event)"
        (aiPromptToggled)="toggleAiPrompt()"
        (searchToggled)="toggleSearch()"
        (clearRequested)="clearFocusedPane()"
        (interruptRequested)="interruptFocusedPane()"
      />

      @if (customFormOpen()) {
        <div class="shell-subbar" role="region" aria-label="Custom CLI profile form">
          <span class="shell-subbar-title">
            <dc-icon
              [name]="customKind() === 'aiAgent' ? 'sparkles' : 'terminal'"
              [size]="13"
              tone="accent"
            />
            <span>New {{ customKind() === 'aiAgent' ? 'AI CLI Agent' : 'Shell' }} Profile</span>
          </span>
          <input
            type="text"
            class="shell-subbar-input"
            placeholder="Label (e.g. Aider)"
            aria-label="Custom profile label"
            [value]="customLabel()"
            (input)="customLabel.set(inputValue($event))"
          />
          <input
            type="text"
            class="shell-subbar-input"
            placeholder="Command (e.g. aider)"
            aria-label="Custom profile command"
            [value]="customCommand()"
            (input)="customCommand.set(inputValue($event))"
          />
          <input
            type="text"
            class="shell-subbar-input"
            placeholder="Args (space separated)"
            aria-label="Custom profile arguments"
            [value]="customArgs()"
            (input)="customArgs.set(inputValue($event))"
          />
          <button type="button" class="shell-action-btn active" (click)="saveCustomProfile()">
            <dc-icon name="plus" [size]="13" />
            <span>Add &amp; Launch</span>
          </button>
          <button type="button" class="shell-action-btn" (click)="customFormOpen.set(false)">
            <dc-icon name="close" [size]="13" />
            <span>Cancel</span>
          </button>
        </div>
      }

      @if (searchOpen()) {
        <div class="shell-subbar" role="search" aria-label="Search terminal scrollback">
          <div class="shell-search-box">
            <dc-icon name="search" [size]="13" tone="muted" />
            <input
              #searchInput
              type="search"
              class="shell-subbar-input shell-search-input"
              placeholder="Search scrollback..."
              aria-label="Search scrollback query"
              [value]="searchQuery()"
              (input)="onSearchQueryInput($event)"
              (keydown.enter)="onSearchEnter($event)"
              (keydown.escape)="closeSearch()"
            />
          </div>
          <span class="shell-search-count" aria-live="polite">
            @if (searchResultCount() > 0) {
              {{ searchResultIndex() + 1 }} / {{ searchResultCount() }}
            } @else if (searchQuery().trim()) {
              0 matches
            } @else {
              Type to search
            }
          </span>
          <button
            type="button"
            class="shell-icon-btn"
            aria-label="Previous search match"
            title="Previous Match (Shift+Enter)"
            [disabled]="!searchQuery().trim()"
            (click)="prevSearchMatch()"
          >
            <dc-icon name="chevron-up" [size]="13" />
          </button>
          <button
            type="button"
            class="shell-icon-btn"
            aria-label="Next search match"
            title="Next Match (Enter)"
            [disabled]="!searchQuery().trim()"
            (click)="nextSearchMatch()"
          >
            <dc-icon name="chevron-down" [size]="13" />
          </button>
          <button
            type="button"
            class="shell-icon-btn"
            aria-label="Close scrollback search"
            title="Close Search (Esc)"
            (click)="closeSearch()"
          >
            <dc-icon name="close" [size]="13" />
          </button>
        </div>
      }

      @if (aiPromptOpen()) {
        <dc-shell-ai-prompt-bar
          [shellId]="focusedPaneState()?.profileId ?? 'zsh'"
          [cwd]="activeCwd()"
          [aiAvailable]="aiAvailable()"
          [isDesktop]="isDesktop()"
          [aiDisabledHint]="aiDisabledHint()"
          [generator]="aiCommandGenerator()"
          [errorFixExplainer]="errorFixExplainer()"
          (runCommand)="runAiCommand($event)"
          (insertCommand)="insertAiCommand($event)"
          (closed)="aiPromptOpen.set(false)"
        />
      }

      <div class="shell-ai-selection-bar">
        <button
          type="button"
          class="shell-ai-fix-chip"
          data-testid="shell-explain-fix-btn"
          [disabled]="!aiAvailable()"
          [title]="
            aiAvailable()
              ? 'Explain or fix selected terminal output (or recent error output) with AI'
              : aiDisabledHint()
          "
          (click)="explainOrFixSelection()"
        >
          <dc-icon name="sparkles" [size]="12" tone="accent" />
          <span>Explain / Fix Output</span>
        </button>
      </div>

      @if (focusedPaneError(); as errInfo) {
        <div class="shell-error-chip-bar" role="status" aria-live="polite">
          <span class="shell-error-code">Exit {{ errInfo.exitCode }}</span>
          <button
            type="button"
            class="shell-ai-fix-chip"
            [disabled]="!aiAvailable()"
            [title]="aiAvailable() ? 'Explain and fix terminal error with AI' : aiDisabledHint()"
            (click)="explainOrFixSelection(errInfo)"
          >
            <dc-icon name="sparkles" [size]="12" tone="accent" />
            <span>Explain / Fix Error with AI</span>
          </button>
          <button
            type="button"
            class="shell-tab-close"
            aria-label="Dismiss error chip"
            title="Dismiss"
            (click)="dismissPaneError()"
          >
            <dc-icon name="close" [size]="11" />
          </button>
        </div>
      }

      @if (startError(); as startErr) {
        @if (tabs().length > 0) {
          <div class="shell-start-error-bar" role="alert">
            <dc-icon
              [name]="startErr.kind === 'restricted' ? 'shield-alert' : 'warning'"
              [size]="13"
              tone="warning"
            />
            <span class="shell-start-error-text">{{ startErrorTitle(startErr) }}</span>
            @if (startErr.kind === 'restricted') {
              <button
                type="button"
                class="shell-action-btn active"
                [disabled]="trustPending()"
                (click)="requestTrustFolder()"
              >
                <dc-icon name="shield" [size]="13" />
                <span>Trust Folder</span>
              </button>
            }
            <button
              type="button"
              class="shell-tab-close"
              aria-label="Dismiss terminal start error"
              title="Dismiss"
              (click)="dismissStartError()"
            >
              <dc-icon name="close" [size]="11" />
            </button>
          </div>
        }
      }

      @if (tabs().length > 0) {
        <div class="shell-tabs-stage">
          @for (tab of tabs(); track tab.id) {
            <div
              class="shell-panes"
              role="region"
              [attr.aria-label]="'Terminal session ' + tab.title"
              [hidden]="tab.id !== activeTabId()"
              [class.hidden-tab]="tab.id !== activeTabId()"
              [class.split-right]="tab.splitMode === 'right'"
              [class.split-down]="tab.splitMode === 'down'"
            >
              <div class="shell-pane" [class.focused]="tab.focusedPane === 'primary'">
                @if (tab.secondary) {
                  <div class="shell-pane-header">
                    <button
                      type="button"
                      class="shell-pane-focus-btn"
                      (click)="focusPane('primary')"
                    >
                      <dc-icon name="terminal" [size]="11" tone="muted" />
                      <span>Pane 1 - {{ tab.primary.cwd }}</span>
                    </button>
                  </div>
                }

                <dc-terminal-pane-viewport
                  [sessionId]="tab.primary.sessionId"
                  [cwd]="tab.primary.cwd"
                  [consoleFont]="consoleFont()"
                  [consoleFontSize]="consoleFontSize()"
                  [cursorStyle]="cursorStyle()"
                  [focused]="tab.id === activeTabId() && tab.focusedPane === 'primary'"
                  [exited]="tab.primary.exited"
                  [exitCode]="tab.primary.exitCode"
                  [ariaLabel]="'Interactive terminal for ' + tab.title"
                  [initialReplay]="tab.primary.initialReplay"
                  (dataInput)="onPaneTerminalData(tab.id, 'primary', tab.primary.sessionId, $event)"
                  (resized)="onPaneResized(tab.id, 'primary', tab.primary.sessionId, $event)"
                  (fileLinkClicked)="fileLinkClicked.emit($event)"
                  (urlLinkClicked)="urlLinkClicked.emit($event)"
                  (paneFocused)="focusPane('primary')"
                  (clearRequested)="clearPaneContext(tab.id, 'primary')"
                  (searchResultsChanged)="onViewportSearchResults(tab.primary.sessionId, $event)"
                  (copyNotice)="liveStatusMessage.set($event)"
                />
              </div>

              @if (tab.secondary; as secondPane) {
                <div class="shell-pane" [class.focused]="tab.focusedPane === 'secondary'">
                  <div class="shell-pane-header">
                    <button
                      type="button"
                      class="shell-pane-focus-btn"
                      (click)="focusPane('secondary')"
                    >
                      <dc-icon name="terminal" [size]="11" tone="muted" />
                      <span>Pane 2 - {{ secondPane.cwd }}</span>
                    </button>
                    <button
                      type="button"
                      class="shell-tab-close"
                      aria-label="Close split terminal pane"
                      title="Close Split Pane"
                      (click)="closeSplitPane()"
                    >
                      <dc-icon name="close" [size]="12" />
                    </button>
                  </div>

                  <dc-terminal-pane-viewport
                    [sessionId]="secondPane.sessionId"
                    [cwd]="secondPane.cwd"
                    [consoleFont]="consoleFont()"
                    [consoleFontSize]="consoleFontSize()"
                    [cursorStyle]="cursorStyle()"
                    [focused]="tab.id === activeTabId() && tab.focusedPane === 'secondary'"
                    [exited]="secondPane.exited"
                    [exitCode]="secondPane.exitCode"
                    [ariaLabel]="'Split interactive terminal for ' + tab.title"
                    [initialReplay]="secondPane.initialReplay"
                    (dataInput)="
                      onPaneTerminalData(tab.id, 'secondary', secondPane.sessionId, $event)
                    "
                    (resized)="onPaneResized(tab.id, 'secondary', secondPane.sessionId, $event)"
                    (fileLinkClicked)="fileLinkClicked.emit($event)"
                    (urlLinkClicked)="urlLinkClicked.emit($event)"
                    (paneFocused)="focusPane('secondary')"
                    (clearRequested)="clearPaneContext(tab.id, 'secondary')"
                    (searchResultsChanged)="onViewportSearchResults(secondPane.sessionId, $event)"
                    (copyNotice)="liveStatusMessage.set($event)"
                  />
                </div>
              }
            </div>
          }
        </div>
      } @else {
        <div class="shell-empty">
          @if (startError(); as startErr) {
            <div class="shell-start-error" role="alert">
              <dc-icon
                [name]="startErr.kind === 'restricted' ? 'shield-alert' : 'warning'"
                [size]="24"
                tone="warning"
              />
              <strong class="shell-start-error-title">{{ startErrorTitle(startErr) }}</strong>
              @if (startErr.kind === 'restricted') {
                <span class="shell-start-error-detail">
                  Restricted Mode blocks shells and commands in folders you have not trusted yet.
                  Trust this folder only if you know where its code comes from.
                </span>
                <code class="shell-start-error-path">{{ startErr.cwd }}</code>
                <div class="shell-start-error-actions">
                  <button
                    type="button"
                    class="shell-action-btn active"
                    [disabled]="trustPending()"
                    (click)="requestTrustFolder()"
                  >
                    <dc-icon name="shield" [size]="13" />
                    <span>Trust Folder and Start Terminal</span>
                  </button>
                  <button
                    type="button"
                    class="shell-action-btn"
                    (click)="securityCenterRequested.emit()"
                  >
                    <span>Open Security Center</span>
                  </button>
                </div>
              } @else {
                <span class="shell-start-error-detail">{{ startErr.message }}</span>
                <code class="shell-start-error-path">{{ startErr.cwd }}</code>
                <div class="shell-start-error-actions">
                  <button
                    type="button"
                    class="shell-action-btn active"
                    [disabled]="starting()"
                    (click)="startTerminalFromUi()"
                  >
                    <dc-icon name="plus" [size]="13" />
                    <span>Try Again</span>
                  </button>
                </div>
              }
            </div>
          } @else {
            <dc-icon name="terminal" [size]="24" tone="muted" />
            <span>{{ starting() ? 'Starting terminal...' : 'No active terminal session.' }}</span>
            <button
              type="button"
              class="shell-action-btn active"
              [disabled]="starting()"
              (click)="startTerminalFromUi()"
            >
              <dc-icon name="plus" [size]="13" />
              <span>Start Terminal</span>
            </button>
          }
        </div>
      }

      <p class="sr-only" role="status" aria-live="polite">{{ liveStatusMessage() }}</p>
    </section>
  `,
  styles: `
    :host {
      display: flex;
      flex-direction: column;
      width: 100%;
      height: 100%;
      min-width: 0;
      min-height: 0;
    }

    .shell-root {
      display: flex;
      flex-direction: column;
      width: 100%;
      height: 100%;
      min-width: 0;
      min-height: 0;
      background: var(--term-bg);
      color: var(--term-fg);
      border: none;
      border-radius: 0;
      overflow: hidden;
    }

    .shell-error-chip-bar {
      display: flex;
      align-items: center;
      gap: 8px;
      padding: 4px 10px;
      background: color-mix(in srgb, var(--dc-danger) 10%, var(--dc-bg-surface-alt));
      border-bottom: 1px solid var(--dc-border-subtle);
      color: var(--dc-text);
      font-size: 11px;
      flex-shrink: 0;
    }

    .shell-error-code {
      font-family: var(--dc-font-mono);
      font-weight: 700;
      color: var(--dc-danger);
    }

    .shell-ai-fix-chip {
      display: inline-flex;
      align-items: center;
      gap: 5px;
      padding: 2px 9px;
      border: 1px solid var(--dc-accent);
      border-radius: 999px;
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 11px;
      font-weight: 600;
      cursor: pointer;
    }

    .shell-ai-fix-chip:hover {
      background: var(--dc-bg-selected);
    }

    .shell-tab-close,
    .shell-icon-btn,
    .shell-action-btn {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      gap: 5px;
      border: 1px solid transparent;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text);
      cursor: pointer;
      font-size: 12px;
      min-block-size: 24px;
      padding: 0 6px;
      white-space: nowrap;
    }

    .shell-icon-btn {
      min-inline-size: 24px;
      padding: 0;
    }

    .shell-tab-close {
      min-inline-size: 18px;
      min-block-size: 18px;
      padding: 0;
      color: var(--dc-text-muted);
    }

    .shell-icon-btn:hover:not(:disabled),
    .shell-action-btn:hover:not(:disabled),
    .shell-tab-close:hover:not(:disabled) {
      background: var(--dc-bg-hover);
    }

    .shell-icon-btn:disabled,
    .shell-action-btn:disabled {
      opacity: 0.45;
      cursor: not-allowed;
    }

    .shell-icon-btn:focus-visible,
    .shell-action-btn:focus-visible,
    .shell-tab-close:focus-visible,
    .shell-ai-fix-chip:focus-visible {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }

    .shell-action-btn.active {
      background: var(--dc-bg-selected);
      border-color: transparent;
      color: var(--dc-accent);
    }

    .shell-subbar {
      display: flex;
      align-items: center;
      flex-wrap: wrap;
      gap: 6px;
      padding: 5px 8px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
      color: var(--dc-text);
      flex-shrink: 0;
    }

    .shell-subbar-title,
    .shell-search-count {
      display: inline-flex;
      align-items: center;
      gap: 5px;
      font-size: 12px;
      color: var(--dc-text-muted);
    }

    .shell-search-box {
      display: inline-flex;
      align-items: center;
      gap: 5px;
      height: 24px;
      padding: 0 7px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
    }

    .shell-search-box:focus-within {
      box-shadow: var(--dc-focus-ring);
    }

    .shell-subbar-input {
      height: 24px;
      padding: 0 8px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 12px;
    }

    .shell-search-input {
      min-width: 190px;
      height: 22px;
      padding: 0;
      border: 0;
      background: transparent;
    }

    .shell-search-input:focus-visible {
      outline: none;
      box-shadow: none;
    }

    .shell-tabs-stage {
      position: relative;
      display: flex;
      flex: 1;
      min-width: 0;
      min-height: 0;
      background: var(--term-bg);
    }

    .shell-panes {
      display: flex;
      flex: 1;
      min-width: 0;
      min-height: 0;
      background: var(--term-bg);
    }

    .shell-panes.hidden-tab {
      display: none;
    }

    .shell-panes.split-right {
      flex-direction: row;
    }

    .shell-panes.split-down {
      flex-direction: column;
    }

    .shell-pane {
      display: flex;
      flex-direction: column;
      flex: 1;
      min-width: 0;
      min-height: 0;
      border: 1px solid transparent;
    }

    .shell-panes.split-right .shell-pane + .shell-pane {
      border-left: 1px solid var(--dc-border);
    }

    .shell-panes.split-down .shell-pane + .shell-pane {
      border-top: 1px solid var(--dc-border);
    }

    .shell-pane-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      padding: 2px 8px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .shell-pane-focus-btn {
      display: inline-flex;
      align-items: center;
      gap: 5px;
      border: none;
      background: transparent;
      color: var(--dc-text-muted);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      cursor: pointer;
      padding: 0;
      text-align: left;
    }

    .shell-empty {
      flex: 1;
      display: flex;
      flex-direction: column;
      align-items: center;
      justify-content: center;
      gap: 8px;
      color: var(--dc-text-muted);
    }

    .shell-start-error {
      display: flex;
      flex-direction: column;
      align-items: center;
      gap: 8px;
      max-width: 520px;
      padding: 0 16px;
      text-align: center;
    }

    .shell-start-error-title {
      color: var(--dc-text);
      font-size: 13px;
    }

    .shell-start-error-detail {
      font-size: 12px;
      line-height: 1.45;
      overflow-wrap: anywhere;
    }

    .shell-start-error-path {
      font-family: var(--dc-font-mono);
      font-size: 11px;
      overflow-wrap: anywhere;
    }

    .shell-start-error-actions {
      display: flex;
      flex-wrap: wrap;
      justify-content: center;
      gap: 6px;
      margin-top: 4px;
    }

    .shell-start-error-bar {
      display: flex;
      align-items: center;
      gap: 8px;
      padding: 4px 10px;
      background: color-mix(in srgb, var(--dc-warning) 12%, var(--dc-bg-surface-alt));
      border-bottom: 1px solid var(--dc-border-subtle);
      color: var(--dc-text);
      font-size: 12px;
      flex-shrink: 0;
    }

    .shell-start-error-text {
      flex: 1;
      min-width: 0;
      overflow-wrap: anywhere;
    }

    .sr-only {
      position: absolute;
      width: 1px;
      height: 1px;
      padding: 0;
      margin: -1px;
      overflow: hidden;
      clip: rect(0, 0, 0, 0);
      white-space: nowrap;
      border: 0;
    }
  `,
})
export class ShellConsoleComponent implements OnInit {
  private readonly backend = inject(SHELL_BACKEND_API);
  private readonly destroyRef = inject(DestroyRef);
  private readonly aiPromptBar = viewChild(ShellAiPromptBarComponent);
  private readonly searchInput = viewChild<ElementRef<HTMLInputElement>>('searchInput');
  private readonly paneViewports = viewChildren(TerminalPaneViewportComponent);

  readonly initialCwd = input<string>('/workspace/dev-commander');
  readonly consoleFont = input<string>('var(--dc-font-mono)');
  readonly consoleFontSize = input<number>(13);
  readonly cursorStyle = input<'block' | 'bar' | 'underline'>('bar');
  readonly defaultProfileId = input<string>('');
  readonly autoStart = input<boolean>(true);
  readonly sharedMode = input<TerminalSharedMode>('none');
  readonly aiAvailable = input<boolean>(true);
  readonly isDesktop = input<boolean>(false);
  readonly aiDisabledHint = input<string>('Configure an AI provider in Settings');
  readonly aiCommandGenerator = input<TerminalAiCommandGenerator | null>(null);
  readonly errorFixExplainer = input<TerminalErrorFixExplainer | null>(null);

  readonly fileLinkClicked = output<ShellFileLinkEvent>();
  readonly urlLinkClicked = output<string>();
  readonly activeCwdChanged = output<string>();
  readonly explainErrorRequested = output<TerminalExplainErrorEvent>();
  /** Emits the blocked working directory when the user asks to trust it from the terminal. */
  readonly trustFolderRequested = output<string>();
  readonly securityCenterRequested = output<void>();

  readonly profiles = signal<readonly ShellProfile[]>([]);
  readonly customProfiles = signal<readonly CustomProfileSpec[]>([]);
  readonly tabs = signal<readonly TerminalTabState[]>([]);
  readonly activeTabId = signal<string | null>(null);

  readonly profileMenuOpen = signal<boolean>(false);
  readonly aiMenuOpen = signal<boolean>(false);
  readonly aiPromptOpen = signal<boolean>(false);
  readonly errorBannerDismissed = signal<boolean>(false);
  readonly renamingTabId = signal<string | null>(null);
  readonly renameDraft = signal<string>('');

  readonly searchOpen = signal<boolean>(false);
  readonly searchQuery = signal<string>('');
  readonly searchResultIndex = signal<number>(0);
  readonly searchResultCount = signal<number>(0);
  readonly liveStatusMessage = signal<string>('');
  /** Last failed attempt to start a shell; rendered instead of failing silently. */
  readonly startError = signal<TerminalStartError | null>(null);
  readonly starting = signal<boolean>(false);
  readonly trustPending = signal<boolean>(false);

  readonly customFormOpen = signal<boolean>(false);
  readonly customKind = signal<ShellKind>('shell');
  readonly customLabel = signal<string>('');
  readonly customCommand = signal<string>('');
  readonly customArgs = signal<string>('');

  readonly shellProfiles = computed(() => this.profiles().filter((p) => p.kind === 'shell'));
  readonly aiAgentProfiles = computed(() => this.profiles().filter((p) => p.kind === 'aiAgent'));

  readonly tabHeaders = computed<readonly ShellTabHeaderItem[]>(() =>
    this.tabs().map((tab) => ({
      id: tab.id,
      title: tab.title,
      kind: tab.kind,
      cwd: tab.primary.cwd,
      splitMode: tab.splitMode,
    })),
  );

  readonly activeTab = computed(() => {
    const id = this.activeTabId();
    return this.tabs().find((tab) => tab.id === id) ?? null;
  });

  readonly activeTabHeader = computed<ShellTabHeaderItem | null>(() => {
    const tab = this.activeTab();
    if (!tab) {
      return null;
    }
    return {
      id: tab.id,
      title: tab.title,
      kind: tab.kind,
      cwd: tab.primary.cwd,
      splitMode: tab.splitMode,
    };
  });

  readonly activeCwd = computed(() => {
    const tab = this.activeTab();
    if (!tab) {
      return this.initialCwd();
    }
    if (tab.focusedPane === 'secondary' && tab.secondary) {
      return tab.secondary.cwd;
    }
    return tab.primary.cwd;
  });

  readonly focusedPaneState = computed(() => {
    const tab = this.activeTab();
    if (!tab) {
      return null;
    }
    if (tab.focusedPane === 'secondary' && tab.secondary) {
      return tab.secondary;
    }
    return tab.primary;
  });

  readonly focusedPaneError = computed<TerminalExplainErrorEvent | null>(() => {
    if (this.errorBannerDismissed()) {
      return null;
    }
    const pane = this.focusedPaneState();
    if (!pane) {
      return null;
    }
    const code = pane.lastExitCode ?? pane.exitCode;
    if (code === undefined || code === 0) {
      return null;
    }
    const recent = pane.recentPlainLines.slice(-20);
    return {
      sessionId: pane.sessionId,
      cwd: pane.cwd,
      exitCode: code,
      command: pane.lastCommand ?? '',
      recentOutput: redactTerminalSecrets(recent),
    };
  });

  private readonly pendingRawBySession = new Map<string, string[]>();
  private readonly lineInputTrackers = new Map<string, string>();
  private defaultCols = 120;
  private defaultRows = 32;
  private lastKnownInitialCwd: string | null = null;
  private profileDetectSeq = 0;
  private pendingSpawns = 0;
  private initialized = false;
  private pendingAutoStartForCwd = false;
  private readyResolve!: () => void;
  private readonly ready: Promise<void> = new Promise<void>((resolve) => {
    this.readyResolve = resolve;
  });

  constructor() {
    onGlobalPointerDownOutside('.shell-menu-anchor', () => this.onDocumentPointerDown());
    effect(() => {
      const nextCwd = this.initialCwd().trim();
      if (this.lastKnownInitialCwd === null) {
        this.lastKnownInitialCwd = nextCwd;
        return;
      }
      if (!nextCwd || nextCwd === this.lastKnownInitialCwd) {
        return;
      }
      this.lastKnownInitialCwd = nextCwd;
      const shouldRetryStart =
        this.initialized &&
        this.autoStart() &&
        this.tabs().length === 0 &&
        !this.starting() &&
        (this.pendingAutoStartForCwd || this.startError() !== null);
      if (shouldRetryStart) {
        this.pendingAutoStartForCwd = false;
        this.startError.set(null);
      }
      void this.refreshProfilesForCwd(nextCwd)
        .catch(() => {
          // Profile detection is best effort; the backend still resolves a default shell.
        })
        .then(() => {
          if (shouldRetryStart && this.tabs().length === 0 && !this.starting()) {
            return this.startTerminalFromUi();
          }
          return undefined;
        });
    });

    effect(() => {
      this.activeCwdChanged.emit(this.activeCwd());
    });

    effect(() => {
      // Flush any raw chunks that arrived while a viewport component was initializing.
      const viewports = this.paneViewports();
      for (const viewport of viewports) {
        const sid = viewport.sessionId();
        const pending = this.pendingRawBySession.get(sid);
        if (pending && pending.length > 0) {
          this.pendingRawBySession.delete(sid);
          for (const raw of pending) {
            viewport.writeRaw(raw);
          }
        }
      }
    });

    this.destroyRef.onDestroy(() => {
      this.pendingRawBySession.clear();
      this.lineInputTrackers.clear();
      for (const tab of this.tabs()) {
        void this.backend.closeSession(tab.primary.sessionId);
        if (tab.secondary) {
          void this.backend.closeSession(tab.secondary.sessionId);
        }
      }
    });
  }

  ngOnInit(): void {
    if (this.initialized) {
      return;
    }
    this.initialized = true;
    void this.initialize().finally(() => this.readyResolve());
  }

  async openDefaultTab(): Promise<void> {
    await this.spawnNewTab(this.resolveDefaultShellProfile());
  }

  /** Button / menu entry point: a failed start is shown in the panel, never thrown. */
  async startTerminalFromUi(): Promise<boolean> {
    return this.settleUiStart(this.openDefaultTab());
  }

  async launchProfileFromUi(profile: ShellProfile): Promise<boolean> {
    return this.settleUiStart(this.launchProfile(profile));
  }

  async splitActiveTabFromUi(mode: 'right' | 'down'): Promise<boolean> {
    return this.settleUiStart(this.splitActiveTab(mode));
  }

  /**
   * Called by the host once the folder was trusted (or the request failed), so the
   * terminal can start right away instead of asking for a second click.
   */
  async completeTrustRequest(trusted: boolean): Promise<boolean> {
    this.trustPending.set(false);
    if (!trusted) {
      return false;
    }
    return this.retryBlockedStart();
  }

  /**
   * Starts the terminal again after trust was granted anywhere in the IDE. Does nothing
   * unless the last start was refused by Restricted Mode.
   */
  async retryBlockedStart(): Promise<boolean> {
    if (this.startError()?.kind !== 'restricted') {
      return false;
    }
    if (this.tabs().length > 0) {
      this.startError.set(null);
      return true;
    }
    if (this.starting()) {
      return false;
    }
    return this.startTerminalFromUi();
  }

  requestTrustFolder(): void {
    const err = this.startError();
    if (!err || this.trustPending()) {
      return;
    }
    this.trustPending.set(true);
    this.trustFolderRequested.emit(err.cwd);
  }

  dismissStartError(): void {
    this.startError.set(null);
  }

  startErrorTitle(err: TerminalStartError): string {
    return err.kind === 'restricted'
      ? 'Terminal is blocked: this folder is in Restricted Mode.'
      : 'The terminal could not be started.';
  }

  private async settleUiStart(attempt: Promise<void>): Promise<boolean> {
    try {
      await attempt;
      return true;
    } catch {
      // createPaneSession already recorded the failure in startError.
      return false;
    }
  }

  async openNewTabInCwd(cwd: string): Promise<void> {
    await this.spawnNewTab(this.resolveDefaultShellProfile(), cwd);
  }

  private resolveDefaultShellProfile(): ShellProfile | undefined {
    const preferredId = this.defaultProfileId().trim().toLowerCase();
    const allProfiles = this.profiles();
    const shells = this.shellProfiles();
    const matchByPreferred = (list: readonly ShellProfile[]): ShellProfile | undefined => {
      if (!preferredId) return undefined;
      return list.find((p) => {
        if (!p.available) return false;
        const idLower = p.id.toLowerCase();
        const labelLower = p.label.toLowerCase();
        const cmdBase = (p.command.split(/[\\/]/).pop() ?? p.command)
          .toLowerCase()
          .replace(/\.exe$/, '');
        return (
          idLower === preferredId ||
          cmdBase === preferredId ||
          labelLower === preferredId ||
          labelLower.startsWith(`${preferredId} `)
        );
      });
    };
    return matchByPreferred(allProfiles) ?? shells.find((p) => p.available) ?? shells[0];
  }

  async launchProfile(profile: ShellProfile): Promise<void> {
    this.profileMenuOpen.set(false);
    this.aiMenuOpen.set(false);
    await this.spawnNewTab(profile);
  }

  async launchProfileById(profileId: string, cwd?: string): Promise<void> {
    const all = this.profiles();
    const profile =
      all.find((p) => p.id === profileId) ??
      all.find((p) => p.command === profileId) ??
      this.shellProfiles()[0];
    await this.spawnNewTab(profile, cwd);
  }

  /**
   * Opens a dedicated interactive PTY tab executing an explicit command + arguments
   * (e.g., `docker exec -it <container> /bin/sh` or `ssh host`).
   */
  async openCommandTab(
    label: string,
    command: string,
    args: readonly string[] = [],
    cwd?: string,
  ): Promise<void> {
    const profile: ShellProfile = {
      id: `cmd-${Date.now()}`,
      label,
      kind: 'shell',
      command,
      args: [...args],
      available: true,
      custom: true,
    };
    await this.spawnNewTab(profile, cwd);
  }

  async runCommandInActiveTab(command: string, cwd?: string): Promise<void> {
    // Wait for profile detection and the auto-started tab so a command that arrives
    // while the console is still mounting does not open a second tab.
    await this.ready;
    const requestedCwd = cwd?.trim() || undefined;
    const currentPane = this.focusedPaneState();
    const cwdMismatch =
      Boolean(requestedCwd) &&
      (!currentPane ||
        normalizePathForCompare(currentPane.cwd) !== normalizePathForCompare(requestedCwd!));

    if (this.tabs().length === 0 || cwdMismatch) {
      await this.spawnNewTab(this.resolveDefaultShellProfile(), requestedCwd);
    }
    const tab = this.activeTab();
    if (!tab) {
      return;
    }
    const pane = tab.focusedPane === 'secondary' && tab.secondary ? tab.secondary : tab.primary;
    this.errorBannerDismissed.set(false);
    this.updatePane(tab.id, tab.focusedPane, (p) => ({
      ...p,
      lastCommand: command,
      lastExitCode: undefined,
    }));
    await this.backend.writeInput(pane.sessionId, `${command}\r`);
  }

  toggleAiPrompt(): void {
    const next = !this.aiPromptOpen();
    this.aiPromptOpen.set(next);
    if (next) {
      queueMicrotask(() => this.aiPromptBar()?.focusGoalInput());
    }
  }

  async runAiCommand(command: string): Promise<void> {
    this.aiPromptOpen.set(false);
    await this.runCommandInActiveTab(command);
  }

  insertAiCommand(command: string): void {
    const current = this.activeTab();
    if (!current) {
      return;
    }
    const pane =
      current.focusedPane === 'secondary' && current.secondary
        ? current.secondary
        : current.primary;
    this.updatePane(current.id, current.focusedPane, (p) => ({
      ...p,
      inputDraft: command,
    }));
    this.aiPromptOpen.set(false);
    if (!pane.exited && command.length > 0) {
      void this.backend.writeInput(pane.sessionId, command);
      this.findViewport(pane.sessionId)?.focus();
    }
  }

  reportCommandExit(exitCode: number, command?: string): void {
    const current = this.activeTab();
    if (!current) {
      return;
    }
    this.errorBannerDismissed.set(false);
    this.updatePane(current.id, current.focusedPane, (pane) => ({
      ...pane,
      lastCommand: command ?? pane.lastCommand,
      lastExitCode: exitCode,
    }));
  }

  requestExplainError(event: TerminalExplainErrorEvent): void {
    this.explainErrorRequested.emit(event);
  }

  explainOrFixSelection(explicitError?: TerminalExplainErrorEvent): void {
    if (!this.aiAvailable()) {
      return;
    }
    const pane = this.focusedPaneState();
    const viewport = pane ? this.findViewport(pane.sessionId) : null;
    const selectedText = viewport?.getSelectionText().trim() ?? '';
    const recentLines = explicitError?.recentOutput ?? pane?.recentPlainLines.slice(-40) ?? [];
    const outputToExplain = selectedText || recentLines.join('\n').trim();

    if (this.errorFixExplainer()) {
      this.aiPromptOpen.set(true);
      queueMicrotask(() => {
        void this.aiPromptBar()?.explainSelectedOutput(
          outputToExplain || 'No terminal output selected.',
          explicitError?.command ?? pane?.lastCommand ?? null,
          explicitError?.exitCode ?? pane?.lastExitCode ?? null,
        );
      });
      return;
    }

    if (explicitError) {
      this.explainErrorRequested.emit(explicitError);
    } else if (pane) {
      this.explainErrorRequested.emit({
        sessionId: pane.sessionId,
        cwd: pane.cwd,
        exitCode: pane.lastExitCode ?? 1,
        command: pane.lastCommand ?? '',
        recentOutput: selectedText ? [selectedText] : recentLines,
      });
    }
  }

  dismissPaneError(): void {
    this.errorBannerDismissed.set(true);
  }

  async splitActiveTab(mode: 'right' | 'down'): Promise<void> {
    const current = this.activeTab();
    if (!current) {
      return;
    }

    if (current.secondary) {
      this.updateTab(current.id, (tab) => ({ ...tab, splitMode: mode }));
      queueMicrotask(() => this.refitActiveTabViewports());
      return;
    }

    const inheritCwd = this.activeCwd();
    const defaultShell = this.resolveDefaultShellProfile();
    const pane = await this.createPaneSession(defaultShell, inheritCwd);
    this.updateTab(current.id, (tab) => ({
      ...tab,
      splitMode: mode,
      secondary: pane,
      focusedPane: 'secondary',
    }));
    queueMicrotask(() => {
      this.refitActiveTabViewports();
      this.findViewport(pane.sessionId)?.focus();
    });
  }

  async closeSplitPane(): Promise<void> {
    const current = this.activeTab();
    if (!current?.secondary) {
      return;
    }
    const closingSessionId = current.secondary.sessionId;
    this.pendingRawBySession.delete(closingSessionId);
    this.lineInputTrackers.delete(closingSessionId);
    this.updateTab(current.id, (tab) => ({
      ...tab,
      splitMode: 'none',
      secondary: undefined,
      focusedPane: 'primary',
    }));
    await this.backend.closeSession(closingSessionId);
    queueMicrotask(() => {
      this.refitActiveTabViewports();
      this.findViewport(current.primary.sessionId)?.focus();
    });
  }

  selectTab(tabId: string): void {
    this.activeTabId.set(tabId);
    this.searchResultIndex.set(0);
    this.searchResultCount.set(0);
    queueMicrotask(() => {
      this.refitActiveTabViewports();
      const pane = this.focusedPaneState();
      if (pane) {
        this.findViewport(pane.sessionId)?.focus();
      }
    });
  }

  focusPane(which: 'primary' | 'secondary'): void {
    const current = this.activeTab();
    if (!current) {
      return;
    }
    this.updateTab(current.id, (tab) => ({ ...tab, focusedPane: which }));
  }

  async closeTab(tabId: string): Promise<void> {
    const existing = this.tabs().find((t) => t.id === tabId);
    if (!existing) {
      return;
    }

    this.pendingRawBySession.delete(existing.primary.sessionId);
    this.lineInputTrackers.delete(existing.primary.sessionId);
    if (existing.secondary) {
      this.pendingRawBySession.delete(existing.secondary.sessionId);
      this.lineInputTrackers.delete(existing.secondary.sessionId);
    }

    this.tabs.update((list) => list.filter((t) => t.id !== tabId));
    if (this.activeTabId() === tabId) {
      const remaining = this.tabs();
      this.activeTabId.set(remaining.length > 0 ? remaining[remaining.length - 1].id : null);
    }

    await this.backend.closeSession(existing.primary.sessionId);
    if (existing.secondary) {
      await this.backend.closeSession(existing.secondary.sessionId);
    }
  }

  startRename(tab: TerminalTabState): void {
    this.renamingTabId.set(tab.id);
    this.renameDraft.set(tab.title);
  }

  startRenameById(tabId: string): void {
    const found = this.tabs().find((t) => t.id === tabId);
    if (found) {
      this.startRename(found);
    }
  }

  commitRename(tabId: string): void {
    if (this.renamingTabId() !== tabId) {
      return;
    }
    const trimmed = this.renameDraft().trim();
    if (trimmed) {
      this.updateTab(tabId, (tab) => ({ ...tab, title: trimmed, customTitle: true }));
    }
    this.renamingTabId.set(null);
  }

  cancelRename(): void {
    this.renamingTabId.set(null);
  }

  toggleProfileMenu(): void {
    this.aiMenuOpen.set(false);
    this.profileMenuOpen.update((open) => !open);
  }

  toggleAiMenu(): void {
    this.profileMenuOpen.set(false);
    this.aiMenuOpen.update((open) => !open);
  }

  openCustomProfileForm(kind: ShellKind): void {
    this.profileMenuOpen.set(false);
    this.aiMenuOpen.set(false);
    this.customKind.set(kind);
    this.customLabel.set('');
    this.customCommand.set('');
    this.customArgs.set('');
    this.customFormOpen.set(true);
  }

  async saveCustomProfile(): Promise<void> {
    const label = this.customLabel().trim();
    const command = this.customCommand().trim();
    if (!command) {
      return;
    }
    const id = `custom-${(label || command).toLowerCase().replace(/[^a-z0-9]+/g, '-')}`;
    const args = this.customArgs()
      .trim()
      .split(/\s+/)
      .filter((a) => a.length > 0);

    const spec: CustomProfileSpec = {
      id,
      label: label || command,
      command,
      args,
      kind: this.customKind(),
    };

    const nextCustom = [...this.customProfiles().filter((c) => c.id !== spec.id), spec];
    this.customProfiles.set(nextCustom);
    const updated = await this.backend.detectProfiles(nextCustom, this.initialCwd());
    this.profiles.set(updated);
    this.customFormOpen.set(false);

    const created = updated.find((p) => p.id === spec.id);
    if (created) {
      await this.launchProfileFromUi(created);
    }
  }

  toggleSearch(): void {
    const next = !this.searchOpen();
    if (!next) {
      this.closeSearch();
      return;
    }
    this.searchOpen.set(true);
    queueMicrotask(() => {
      const inputEl = this.searchInput()?.nativeElement;
      inputEl?.focus();
      inputEl?.select();
    });
  }

  closeSearch(): void {
    this.searchOpen.set(false);
    this.searchResultIndex.set(0);
    this.searchResultCount.set(0);
    const pane = this.focusedPaneState();
    if (pane) {
      const viewport = this.findViewport(pane.sessionId);
      viewport?.clearSearch();
      viewport?.focus();
    }
  }

  onSearchQueryInput(event: Event): void {
    const query = this.inputValue(event);
    this.searchQuery.set(query);
    this.executeViewportSearch(query, 'next');
  }

  onSearchEnter(event: Event): void {
    const kb = event as KeyboardEvent;
    if (kb.shiftKey) {
      this.prevSearchMatch();
    } else {
      this.nextSearchMatch();
    }
  }

  nextSearchMatch(): void {
    this.executeViewportSearch(this.searchQuery(), 'next');
  }

  prevSearchMatch(): void {
    this.executeViewportSearch(this.searchQuery(), 'prev');
  }

  onViewportSearchResults(sessionId: string, status: TerminalSearchStatus): void {
    if (this.focusedPaneState()?.sessionId !== sessionId) {
      return;
    }
    this.searchResultCount.set(Math.max(0, status.resultCount));
    this.searchResultIndex.set(Math.max(0, status.resultIndex));
  }

  clearFocusedPane(): void {
    const current = this.activeTab();
    if (!current) {
      return;
    }
    const pane =
      current.focusedPane === 'secondary' && current.secondary
        ? current.secondary
        : current.primary;
    this.findViewport(pane.sessionId)?.clear();
    this.clearPaneContext(current.id, current.focusedPane);
  }

  clearPaneContext(tabId: string, which: 'primary' | 'secondary'): void {
    this.updatePane(tabId, which, (pane) => ({
      ...pane,
      recentPlainLines: [],
    }));
  }

  async interruptFocusedPane(): Promise<void> {
    const pane = this.focusedPaneState();
    if (!pane || pane.exited) {
      return;
    }
    await this.backend.sendSignal(pane.sessionId, 'interrupt');
  }

  onPaneTerminalData(
    tabId: string,
    which: 'primary' | 'secondary',
    sessionId: string,
    data: string,
  ): void {
    // Lightweight tracker for lastCommand context on Enter (never echoes or stores secrets in DOM).
    if (data.includes('\r') || data.includes('\n')) {
      const tracked = (this.lineInputTrackers.get(sessionId) ?? '').trim();
      this.lineInputTrackers.set(sessionId, '');
      if (tracked.length > 0) {
        this.errorBannerDismissed.set(false);
        this.updatePane(tabId, which, (p) => ({
          ...p,
          lastCommand: tracked,
          lastExitCode: undefined,
        }));
      }
    } else if (data === '\x7f' || data === '\x08') {
      const prev = this.lineInputTrackers.get(sessionId) ?? '';
      this.lineInputTrackers.set(sessionId, prev.slice(0, -1));
    } else if (data === '\x03') {
      this.lineInputTrackers.set(sessionId, '');
    } else if (data.length > 0 && !data.startsWith('\x1b')) {
      const prev = this.lineInputTrackers.get(sessionId) ?? '';
      this.lineInputTrackers.set(sessionId, (prev + data).slice(-512));
    }

    void this.backend.writeInput(sessionId, data);
  }

  onPaneResized(
    tabId: string,
    which: 'primary' | 'secondary',
    sessionId: string,
    size: TerminalViewportSize,
  ): void {
    this.defaultCols = size.cols;
    this.defaultRows = size.rows;
    this.updatePane(tabId, which, (pane) => ({
      ...pane,
      cols: size.cols,
      rows: size.rows,
    }));
    void this.backend.resizeSession(sessionId, size.cols, size.rows);
  }

  onDocumentPointerDown(): void {
    if (this.profileMenuOpen()) {
      this.profileMenuOpen.set(false);
    }
    if (this.aiMenuOpen()) {
      this.aiMenuOpen.set(false);
    }
  }

  onHostKeydown(event: KeyboardEvent): void {
    const key = event.key.toLowerCase();
    if (
      (event.metaKey && !event.ctrlKey && !event.altKey && key === 'i') ||
      (event.ctrlKey && event.shiftKey && !event.altKey && key === 'i')
    ) {
      event.preventDefault();
      this.toggleAiPrompt();
      return;
    }
    if ((event.metaKey || event.ctrlKey) && !event.altKey && key === 'f') {
      const pane = this.focusedPaneState();
      const viewport = pane ? this.findViewport(pane.sessionId) : undefined;
      const decision = classifyTerminalShortcut(event, {
        isMac: isMacPlatformEnv(),
        hasSelection: Boolean(viewport?.getSelectionText()),
        isAlternateBuffer: viewport?.isAlternateBuffer() ?? false,
      });
      if (decision !== 'host') {
        // Inside alternate-screen TUIs (vim, less, tmux) Ctrl+F belongs to the PTY.
        return;
      }
      event.preventDefault();
      this.searchOpen.set(true);
      queueMicrotask(() => {
        const inputEl = this.searchInput()?.nativeElement;
        inputEl?.focus();
        inputEl?.select();
      });
      return;
    }
    if (event.key === 'Escape') {
      this.profileMenuOpen.set(false);
      this.aiMenuOpen.set(false);
      this.customFormOpen.set(false);
      this.aiPromptOpen.set(false);
      if (this.searchOpen()) {
        this.closeSearch();
      }
    }
  }

  inputValue(event: Event): string {
    return (event.target as HTMLInputElement).value;
  }

  private async initialize(): Promise<void> {
    const cwd = this.initialCwd().trim();
    if (!cwd) {
      this.pendingAutoStartForCwd = this.autoStart();
      return;
    }
    try {
      await this.refreshProfilesForCwd(cwd);
    } catch {
      // Profile detection is best effort; the backend still resolves a default shell.
    }
    if (this.autoStart() && this.tabs().length === 0) {
      await this.startTerminalFromUi();
    }
  }

  private async refreshProfilesForCwd(cwd: string): Promise<void> {
    const seq = ++this.profileDetectSeq;
    const detected = await this.backend.detectProfiles(this.customProfiles(), cwd);
    if (seq !== this.profileDetectSeq) {
      return;
    }
    this.profiles.set(detected);
  }

  private async spawnNewTab(profile?: ShellProfile, cwdOverride?: string): Promise<void> {
    const cwd = cwdOverride?.trim() || this.initialCwd().trim() || this.activeCwd();
    const pane = await this.createPaneSession(profile, cwd);
    const id = `term-tab-${nextTabSeq++}`;
    const explicitLabel = profile?.label?.trim() ?? '';
    let defaultTitle: string;
    let customTitle = false;

    if (profile?.kind === 'aiAgent' && explicitLabel) {
      defaultTitle = explicitLabel;
    } else if (profile?.custom && explicitLabel) {
      defaultTitle = explicitLabel;
      customTitle = true;
    } else if (explicitLabel) {
      const sameLabelCount = this.tabs().filter(
        (t) => t.title === explicitLabel || t.title.startsWith(`${explicitLabel} (`),
      ).length;
      defaultTitle =
        sameLabelCount === 0 ? explicitLabel : `${explicitLabel} (${sameLabelCount + 1})`;
    } else {
      const existingLocalCount = this.tabs().filter((t) => t.kind === 'shell').length;
      defaultTitle = existingLocalCount === 0 ? 'Local' : `Local (${existingLocalCount + 1})`;
    }

    const tab: TerminalTabState = {
      id,
      title: defaultTitle,
      customTitle,
      kind: profile?.kind ?? 'shell',
      primary: pane,
      splitMode: 'none',
      focusedPane: 'primary',
    };

    this.tabs.update((list) => [...list, tab]);
    this.activeTabId.set(id);
    queueMicrotask(() => {
      this.findViewport(pane.sessionId)?.focus();
    });
  }

  private async createPaneSession(
    profile: ShellProfile | undefined,
    cwd: string,
  ): Promise<TerminalPaneState> {
    const bufferedChunks: ShellOutputChunk[] = [];
    let registeredSessionId: string | null = null;

    let info: ShellSessionInfo;
    this.pendingSpawns += 1;
    this.starting.set(true);
    try {
      info = await this.backend.spawnSession(
        {
          profileId: profile?.id,
          command: profile?.command,
          args: profile?.args,
          cwd,
          cols: this.defaultCols,
          rows: this.defaultRows,
          env: profile?.env,
        },
        (chunk) => {
          if (!registeredSessionId) {
            bufferedChunks.push(chunk);
            return;
          }
          this.applyChunkToSession(chunk);
        },
      );
    } catch (error) {
      const startError = describeTerminalStartError(error, cwd);
      this.startError.set(startError);
      this.liveStatusMessage.set(
        `${this.startErrorTitle(startError)} ${startError.kind === 'failed' ? startError.message : ''}`.trim(),
      );
      // Callers such as runCommandInActiveTab rely on the rejection to report it themselves.
      throw error;
    } finally {
      this.pendingSpawns -= 1;
      this.starting.set(this.pendingSpawns > 0);
    }
    this.startError.set(null);

    registeredSessionId = info.sessionId;
    let pane: TerminalPaneState = {
      sessionId: info.sessionId,
      profileId: info.profileId,
      cwd: info.cwd,
      recentPlainLines: [],
      initialReplay: [],
      inputDraft: '',
      exited: false,
      cols: info.cols,
      rows: info.rows,
    };

    const replayChunks: string[] = [];
    for (const chunk of bufferedChunks) {
      pane = applyChunkMetadataToPane(pane, chunk);
      if (chunk.raw.length > 0) {
        replayChunks.push(chunk.raw);
      }
    }
    return {
      ...pane,
      initialReplay: replayChunks,
    };
  }

  private applyChunkToSession(chunk: ShellOutputChunk): void {
    if (chunk.exitCode !== undefined && chunk.exitCode !== 0) {
      this.errorBannerDismissed.set(false);
    }

    if (chunk.raw.length > 0) {
      const viewport = this.findViewport(chunk.sessionId);
      if (viewport) {
        viewport.writeRaw(chunk.raw);
      } else {
        const queued = this.pendingRawBySession.get(chunk.sessionId) ?? [];
        queued.push(chunk.raw);
        this.pendingRawBySession.set(chunk.sessionId, queued);
      }
    }

    this.tabs.update((list) =>
      list.map((tab) => {
        if (tab.primary.sessionId === chunk.sessionId) {
          const updatedPrimary = applyChunkMetadataToPane(tab.primary, chunk);
          const nextTitle =
            !tab.customTitle && chunk.detectedTitle && tab.kind === 'aiAgent'
              ? chunk.detectedTitle
              : tab.title;
          return { ...tab, title: nextTitle, primary: updatedPrimary };
        }
        if (tab.secondary?.sessionId === chunk.sessionId) {
          return { ...tab, secondary: applyChunkMetadataToPane(tab.secondary, chunk) };
        }
        return tab;
      }),
    );
  }

  private executeViewportSearch(query: string, direction: 'next' | 'prev'): void {
    const pane = this.focusedPaneState();
    if (!pane) {
      return;
    }
    const trimmed = query.trim();
    const viewport = this.findViewport(pane.sessionId);
    if (!trimmed) {
      viewport?.clearSearch();
      this.searchResultIndex.set(0);
      this.searchResultCount.set(0);
      return;
    }

    if (viewport) {
      if (direction === 'next') {
        viewport.findNext(trimmed);
      } else {
        viewport.findPrevious(trimmed);
      }
      if (viewport.fallbackMode()) {
        const lower = trimmed.toLowerCase();
        const matches = pane.recentPlainLines.filter((line) => line.toLowerCase().includes(lower));
        this.searchResultCount.set(matches.length);
        if (matches.length === 0) {
          this.searchResultIndex.set(0);
        } else {
          const delta = direction === 'next' ? 1 : -1;
          this.searchResultIndex.set(
            (this.searchResultIndex() + delta + matches.length) % matches.length,
          );
        }
      }
    }
  }

  private findViewport(sessionId: string): TerminalPaneViewportComponent | undefined {
    return this.paneViewports().find((vp) => vp.sessionId() === sessionId);
  }

  private refitActiveTabViewports(): void {
    const current = this.activeTab();
    if (!current) {
      return;
    }
    this.findViewport(current.primary.sessionId)?.fitAndSyncSize();
    if (current.secondary) {
      this.findViewport(current.secondary.sessionId)?.fitAndSyncSize();
    }
  }

  private updateTab(tabId: string, updater: (tab: TerminalTabState) => TerminalTabState): void {
    this.tabs.update((list) => list.map((tab) => (tab.id === tabId ? updater(tab) : tab)));
  }

  private updatePane(
    tabId: string,
    which: 'primary' | 'secondary',
    updater: (pane: TerminalPaneState) => TerminalPaneState,
  ): void {
    this.updateTab(tabId, (tab) => {
      if (which === 'secondary' && tab.secondary) {
        return { ...tab, secondary: updater(tab.secondary) };
      }
      return { ...tab, primary: updater(tab.primary) };
    });
  }
}

function applyChunkMetadataToPane(
  pane: TerminalPaneState,
  chunk: ShellOutputChunk,
): TerminalPaneState {
  const clearRequested = chunk.raw.includes('\x1b[2J');
  let nextPlain = clearRequested ? [] : [...pane.recentPlainLines];

  const plainSource =
    chunk.spans.length > 0
      ? chunk.spans.map((s) => s.text).join('')
      : chunk.raw.replace(ANSI_STRIP_REGEX, '');

  if (plainSource.length > 0) {
    const parts = plainSource
      .replace(/\r\n/g, '\n')
      .replace(/\r/g, '\n')
      .split('\n')
      .map((line) => line.trimEnd())
      .filter((line) => line.length > 0);
    if (parts.length > 0) {
      nextPlain = [...nextPlain, ...parts];
      if (nextPlain.length > MAX_RECENT_CONTEXT_LINES) {
        nextPlain = nextPlain.slice(nextPlain.length - MAX_RECENT_CONTEXT_LINES);
      }
    }
  }

  return {
    ...pane,
    cwd: chunk.detectedCwd ?? pane.cwd,
    recentPlainLines: nextPlain,
    exited: pane.exited || chunk.exited,
    exitCode: chunk.exitCode ?? pane.exitCode,
    lastExitCode: chunk.exitCode !== undefined ? chunk.exitCode : pane.lastExitCode,
  };
}

function normalizePathForCompare(path: string): string {
  return path.trim().replace(/[\\/]+$/, '');
}

function isMacPlatformEnv(): boolean {
  if (typeof navigator === 'undefined') {
    return false;
  }
  return /mac|iphone|ipad|ipod/i.test(navigator.platform || navigator.userAgent);
}
