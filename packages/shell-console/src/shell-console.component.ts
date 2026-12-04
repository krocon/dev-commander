import {
  Component,
  DestroyRef,
  ElementRef,
  computed,
  effect,
  inject,
  input,
  output,
  signal,
  viewChild,
} from '@angular/core';
import { DcIconComponent } from '@dev-commander/ui-kit';
import {
  TerminalAiCommandGenerator,
  TerminalExplainErrorEvent,
  TerminalSharedMode,
  redactTerminalSecrets,
} from './shell-ai-agent';
import { ShellAiPromptBarComponent } from './shell-ai-prompt-bar.component';
import {
  AnsiSpan,
  CustomProfileSpec,
  DetectedLink,
  SHELL_BACKEND_API,
  ShellFileLinkEvent,
  ShellKind,
  ShellOutputChunk,
  ShellProfile,
  ansiColorToCss,
  detectTerminalLinks,
} from './shell-backend.api';

const MAX_SCROLLBACK_LINES = 2000;

export type TerminalSplitMode = 'none' | 'right' | 'down';

interface RenderedSegment {
  readonly id: number;
  readonly text: string;
  readonly fg: string | null;
  readonly bg: string | null;
  readonly bold: boolean;
  readonly dim: boolean;
  readonly italic: boolean;
  readonly underline: boolean;
  readonly inverse: boolean;
  readonly strikethrough: boolean;
  readonly link?: DetectedLink;
}

interface TerminalLine {
  readonly id: number;
  readonly text: string;
  readonly spans: readonly AnsiSpan[];
  readonly segments: readonly RenderedSegment[];
}

interface TerminalPaneState {
  readonly sessionId: string;
  readonly profileId: string;
  readonly cwd: string;
  readonly lines: readonly TerminalLine[];
  readonly history: readonly string[];
  readonly historyIndex: number;
  readonly inputDraft: string;
  readonly lastCommand?: string;
  readonly lastExitCode?: number;
  readonly exited: boolean;
  readonly exitCode?: number;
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
let nextLineSeq = 1;
let nextSegmentSeq = 1;

@Component({
  selector: 'dc-shell-console',
  imports: [DcIconComponent, ShellAiPromptBarComponent],
  host: {
    '(document:pointerdown)': 'onDocumentPointerDown()',
    '(keydown)': 'onHostKeydown($event)',
  },
  template: `
    <section
      class="shell-root"
      aria-label="Integrated Terminal"
      [style.--dc-term-font]="consoleFont()"
      [style.--dc-term-font-size.px]="consoleFontSize()"
    >
      <header class="shell-header">
        <div class="shell-header-left">
          <span class="shell-title">
            <dc-icon name="terminal" [size]="14" tone="accent" />
            <span>Terminal</span>
          </span>

          @if (sharedMode() !== 'none') {
            <span
              class="shell-shared-badge"
              [class.read-write]="sharedMode() === 'readWrite'"
              [title]="
                sharedMode() === 'readWrite'
                  ? 'Shared terminal (Read-Write)'
                  : 'Shared terminal (Read-Only)'
              "
            >
              <dc-icon name="share" [size]="11" tone="accent" />
              <span>Shared</span>
              <span class="shell-shared-perm">{{
                sharedMode() === 'readWrite' ? 'RW' : 'RO'
              }}</span>
            </span>
          }

          <div class="shell-tabs" role="tablist" aria-label="Terminal sessions">
            @for (tab of tabs(); track tab.id) {
              <div class="shell-tab" [class.active]="tab.id === activeTabId()" role="presentation">
                @if (renamingTabId() === tab.id) {
                  <input
                    type="text"
                    class="shell-tab-rename-input"
                    aria-label="Rename terminal tab"
                    [value]="renameDraft()"
                    (input)="onRenameInput($event)"
                    (keydown.enter)="commitRename(tab.id)"
                    (keydown.escape)="cancelRename()"
                    (blur)="commitRename(tab.id)"
                  />
                } @else {
                  <button
                    type="button"
                    role="tab"
                    class="shell-tab-btn"
                    [attr.aria-selected]="tab.id === activeTabId()"
                    [title]="tab.primary.cwd"
                    (click)="selectTab(tab.id)"
                    (dblclick)="startRename(tab)"
                  >
                    <dc-icon
                      [name]="tab.kind === 'aiAgent' ? 'sparkles' : 'terminal'"
                      [size]="13"
                      [tone]="tab.kind === 'aiAgent' ? 'accent' : 'muted'"
                    />
                    <span class="shell-tab-label">{{ tab.title }}</span>
                  </button>
                }

                <button
                  type="button"
                  class="shell-tab-close"
                  [attr.aria-label]="'Close terminal tab ' + tab.title"
                  title="Close Tab"
                  (click)="closeTab(tab.id)"
                >
                  <dc-icon name="close" [size]="12" />
                </button>
              </div>
            }
          </div>

          <button
            type="button"
            class="shell-icon-btn"
            aria-label="New local terminal tab"
            title="New Terminal"
            (click)="openDefaultTab()"
          >
            <dc-icon name="plus" [size]="14" />
          </button>

          <div class="shell-menu-anchor" (pointerdown)="$event.stopPropagation()">
            <button
              type="button"
              class="shell-icon-btn"
              aria-label="Select shell profile"
              aria-haspopup="menu"
              [attr.aria-expanded]="profileMenuOpen()"
              title="New Terminal with Profile"
              (click)="toggleProfileMenu()"
            >
              <dc-icon name="chevron-down" [size]="13" />
            </button>

            @if (profileMenuOpen()) {
              <div class="shell-dropdown" role="menu" aria-label="Shell profiles">
                <div class="shell-dropdown-heading">Shell Profiles</div>
                @for (profile of shellProfiles(); track profile.id) {
                  <button
                    type="button"
                    role="menuitem"
                    class="shell-dropdown-item"
                    [disabled]="!profile.available"
                    (click)="launchProfile(profile)"
                  >
                    <span class="shell-dropdown-main">
                      <dc-icon name="terminal" [size]="13" tone="muted" />
                      <span class="shell-dropdown-label">{{ profile.label }}</span>
                    </span>
                    <span class="shell-dropdown-meta">{{ profile.command }}</span>
                  </button>
                }
                <div class="shell-dropdown-divider" role="separator"></div>
                <button
                  type="button"
                  role="menuitem"
                  class="shell-dropdown-item"
                  (click)="openCustomProfileForm('shell')"
                >
                  <span class="shell-dropdown-main">
                    <dc-icon name="plus" [size]="13" tone="accent" />
                    <span class="shell-dropdown-label">Add Custom CLI Profile...</span>
                  </span>
                </button>
              </div>
            }
          </div>
        </div>

        <div class="shell-header-right">
          @if (activeTab(); as currentTab) {
            <button
              type="button"
              class="shell-icon-btn"
              aria-label="Rename active tab"
              title="Rename Tab"
              (click)="startRename(currentTab)"
            >
              <dc-icon name="edit" [size]="13" />
            </button>
            <button
              type="button"
              class="shell-icon-btn"
              [class.active]="currentTab.splitMode === 'right'"
              aria-label="Split terminal right"
              title="Split Right"
              (click)="splitActiveTab('right')"
            >
              <dc-icon name="split-horizontal" [size]="14" />
            </button>
            <button
              type="button"
              class="shell-icon-btn"
              [class.active]="currentTab.splitMode === 'down'"
              aria-label="Split terminal down"
              title="Split Down"
              (click)="splitActiveTab('down')"
            >
              <dc-icon name="split-vertical" [size]="14" />
            </button>
            <button
              type="button"
              class="shell-icon-btn"
              [class.active]="aiPromptOpen()"
              [attr.aria-pressed]="aiPromptOpen()"
              aria-label="Toggle Inline Terminal AI Agent"
              title="Terminal AI Agent (Cmd+I)"
              (click)="toggleAiPrompt()"
            >
              <dc-icon name="bot" [size]="14" tone="accent" />
            </button>
            <button
              type="button"
              class="shell-icon-btn"
              [class.active]="searchOpen()"
              aria-label="Search in terminal scrollback"
              title="Search Scrollback (Cmd/Ctrl+F)"
              (click)="toggleSearch()"
            >
              <dc-icon name="search" [size]="14" />
            </button>
            <button
              type="button"
              class="shell-icon-btn"
              aria-label="Clear terminal buffer"
              title="Clear Buffer (Ctrl+L)"
              (click)="clearFocusedPane()"
            >
              <dc-icon name="trash" [size]="14" />
            </button>
            <button
              type="button"
              class="shell-icon-btn"
              aria-label="Send interrupt signal"
              title="Interrupt (Ctrl+C)"
              (click)="interruptFocusedPane()"
            >
              <dc-icon name="stop" [size]="13" tone="danger" />
            </button>
          }

          <div class="shell-menu-anchor" (pointerdown)="$event.stopPropagation()">
            <button
              type="button"
              class="shell-ai-trigger"
              aria-haspopup="menu"
              [attr.aria-expanded]="aiMenuOpen()"
              aria-label="Launch AI CLI agent"
              title="Launch AI CLI Agent"
              (click)="toggleAiMenu()"
            >
              <dc-icon name="sparkles" [size]="13" tone="accent" />
              <span>AI Agents</span>
              <dc-icon name="chevron-down" [size]="12" tone="muted" />
            </button>

            @if (aiMenuOpen()) {
              <div
                class="shell-dropdown shell-dropdown-right"
                role="menu"
                aria-label="AI CLI Agents"
              >
                <div class="shell-dropdown-heading">Launch in Active CWD</div>
                @for (agent of aiAgentProfiles(); track agent.id) {
                  <button
                    type="button"
                    role="menuitem"
                    class="shell-dropdown-item"
                    [disabled]="!agent.available"
                    (click)="launchProfile(agent)"
                  >
                    <span class="shell-dropdown-main">
                      <dc-icon
                        name="sparkles"
                        [size]="13"
                        [tone]="agent.available ? 'accent' : 'muted'"
                      />
                      <span class="shell-dropdown-label">{{ agent.label }}</span>
                    </span>
                    <span
                      class="shell-status-pill"
                      [class.ready]="agent.available"
                      [class.missing]="!agent.available"
                    >
                      {{ agent.available ? agent.command : 'not found' }}
                    </span>
                  </button>
                }
                <div class="shell-dropdown-divider" role="separator"></div>
                <button
                  type="button"
                  role="menuitem"
                  class="shell-dropdown-item"
                  (click)="openCustomProfileForm('aiAgent')"
                >
                  <span class="shell-dropdown-main">
                    <dc-icon name="plus" [size]="13" tone="accent" />
                    <span class="shell-dropdown-label">Configure Custom AI CLI...</span>
                  </span>
                </button>
              </div>
            }
          </div>
        </div>
      </header>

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
              type="search"
              class="shell-subbar-input shell-search-input"
              placeholder="Search scrollback..."
              aria-label="Search scrollback query"
              [value]="searchQuery()"
              (input)="onSearchQueryInput($event)"
              (keydown.enter)="nextSearchMatch()"
              (keydown.escape)="searchOpen.set(false)"
            />
          </div>
          <span class="shell-search-count" aria-live="polite">
            @if (searchMatches().length > 0) {
              {{ activeMatchIndex() + 1 }} / {{ searchMatches().length }}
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
            title="Previous Match"
            [disabled]="searchMatches().length === 0"
            (click)="prevSearchMatch()"
          >
            <dc-icon name="chevron-up" [size]="13" />
          </button>
          <button
            type="button"
            class="shell-icon-btn"
            aria-label="Next search match"
            title="Next Match"
            [disabled]="searchMatches().length === 0"
            (click)="nextSearchMatch()"
          >
            <dc-icon name="chevron-down" [size]="13" />
          </button>
          <button
            type="button"
            class="shell-icon-btn"
            aria-label="Close scrollback search"
            title="Close Search"
            (click)="searchOpen.set(false)"
          >
            <dc-icon name="close" [size]="13" />
          </button>
        </div>
      }

      @if (aiPromptOpen()) {
        <dc-shell-ai-prompt-bar
          [shellId]="focusedPaneState()?.profileId ?? 'zsh'"
          [cwd]="activeCwd()"
          [generator]="aiCommandGenerator()"
          (runCommand)="runAiCommand($event)"
          (insertCommand)="insertAiCommand($event)"
          (closed)="aiPromptOpen.set(false)"
        />
      }

      @if (focusedPaneError(); as errInfo) {
        <div class="shell-error-chip-bar" role="status" aria-live="polite">
          <span class="shell-error-code">Exit {{ errInfo.exitCode }}</span>
          <button type="button" class="shell-ai-fix-chip" (click)="requestExplainError(errInfo)">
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

      @if (activeTab(); as currentTab) {
        <div
          #viewportHost
          class="shell-panes"
          role="tabpanel"
          [class.split-right]="currentTab.splitMode === 'right'"
          [class.split-down]="currentTab.splitMode === 'down'"
        >
          <div class="shell-pane" [class.focused]="currentTab.focusedPane === 'primary'">
            @if (currentTab.secondary) {
              <div class="shell-pane-header">
                <button type="button" class="shell-pane-focus-btn" (click)="focusPane('primary')">
                  <dc-icon name="terminal" [size]="11" tone="muted" />
                  <span>Pane 1 - {{ currentTab.primary.cwd }}</span>
                </button>
              </div>
            }

            <div class="shell-output" role="log" aria-live="off">
              @for (line of currentTab.primary.lines; track line.id) {
                <div
                  class="term-line"
                  [class.search-hit]="isSearchHit(line.id)"
                  [class.search-current]="isActiveSearchMatch(line.id)"
                >
                  @for (seg of line.segments; track seg.id) {
                    @if (seg.link && seg.link.kind === 'file') {
                      <button
                        type="button"
                        class="term-span term-link term-file-link"
                        [class.bold]="seg.bold"
                        [class.dim]="seg.dim"
                        [class.italic]="seg.italic"
                        [class.underline]="seg.underline"
                        [class.inverse]="seg.inverse"
                        [class.strikethrough]="seg.strikethrough"
                        [style.color]="seg.fg"
                        [style.background-color]="seg.bg"
                        [title]="'Open ' + seg.link.target + ':' + (seg.link.line ?? 1)"
                        (click)="onFileLinkClick(seg.link, currentTab.primary.cwd)"
                      >
                        {{ seg.text }}
                      </button>
                    } @else if (seg.link && seg.link.kind === 'url') {
                      <a
                        class="term-span term-link term-url-link"
                        [href]="seg.link.target"
                        target="_blank"
                        rel="noopener noreferrer"
                        [class.bold]="seg.bold"
                        [class.dim]="seg.dim"
                        [class.italic]="seg.italic"
                        [class.underline]="seg.underline"
                        [class.inverse]="seg.inverse"
                        [class.strikethrough]="seg.strikethrough"
                        [style.color]="seg.fg"
                        [style.background-color]="seg.bg"
                        (click)="onUrlLinkClick(seg.link.target)"
                      >
                        {{ seg.text }}
                      </a>
                    } @else {
                      <span
                        class="term-span"
                        [class.bold]="seg.bold"
                        [class.dim]="seg.dim"
                        [class.italic]="seg.italic"
                        [class.underline]="seg.underline"
                        [class.inverse]="seg.inverse"
                        [class.strikethrough]="seg.strikethrough"
                        [style.color]="seg.fg"
                        [style.background-color]="seg.bg"
                        >{{ seg.text }}</span
                      >
                    }
                  }
                </div>
              }
            </div>

            <div class="shell-prompt-bar">
              <span class="shell-prompt-cwd" [title]="currentTab.primary.cwd">
                {{ shortCwd(currentTab.primary.cwd) }} %
              </span>
              <input
                type="text"
                class="shell-prompt-input"
                [attr.aria-label]="'Terminal input for ' + currentTab.title"
                [disabled]="currentTab.primary.exited"
                [placeholder]="
                  currentTab.primary.exited
                    ? 'Session exited (code ' + (currentTab.primary.exitCode ?? 0) + ')'
                    : 'Enter command...'
                "
                [value]="currentTab.primary.inputDraft"
                (focus)="focusPane('primary')"
                (input)="onPaneInputDraft('primary', $event)"
                (keydown)="onPaneInputKeydown('primary', $event)"
              />
              <span class="shell-cursor-indicator" aria-hidden="true"></span>
            </div>
          </div>

          @if (currentTab.secondary; as secondPane) {
            <div class="shell-pane" [class.focused]="currentTab.focusedPane === 'secondary'">
              <div class="shell-pane-header">
                <button type="button" class="shell-pane-focus-btn" (click)="focusPane('secondary')">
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

              <div class="shell-output" role="log" aria-live="off">
                @for (line of secondPane.lines; track line.id) {
                  <div
                    class="term-line"
                    [class.search-hit]="isSearchHit(line.id)"
                    [class.search-current]="isActiveSearchMatch(line.id)"
                  >
                    @for (seg of line.segments; track seg.id) {
                      @if (seg.link && seg.link.kind === 'file') {
                        <button
                          type="button"
                          class="term-span term-link term-file-link"
                          [class.bold]="seg.bold"
                          [class.dim]="seg.dim"
                          [class.italic]="seg.italic"
                          [class.underline]="seg.underline"
                          [class.inverse]="seg.inverse"
                          [class.strikethrough]="seg.strikethrough"
                          [style.color]="seg.fg"
                          [style.background-color]="seg.bg"
                          [title]="'Open ' + seg.link.target + ':' + (seg.link.line ?? 1)"
                          (click)="onFileLinkClick(seg.link, secondPane.cwd)"
                        >
                          {{ seg.text }}
                        </button>
                      } @else if (seg.link && seg.link.kind === 'url') {
                        <a
                          class="term-span term-link term-url-link"
                          [href]="seg.link.target"
                          target="_blank"
                          rel="noopener noreferrer"
                          [class.bold]="seg.bold"
                          [class.dim]="seg.dim"
                          [class.italic]="seg.italic"
                          [class.underline]="seg.underline"
                          [class.inverse]="seg.inverse"
                          [class.strikethrough]="seg.strikethrough"
                          [style.color]="seg.fg"
                          [style.background-color]="seg.bg"
                          (click)="onUrlLinkClick(seg.link.target)"
                        >
                          {{ seg.text }}
                        </a>
                      } @else {
                        <span
                          class="term-span"
                          [class.bold]="seg.bold"
                          [class.dim]="seg.dim"
                          [class.italic]="seg.italic"
                          [class.underline]="seg.underline"
                          [class.inverse]="seg.inverse"
                          [class.strikethrough]="seg.strikethrough"
                          [style.color]="seg.fg"
                          [style.background-color]="seg.bg"
                          >{{ seg.text }}</span
                        >
                      }
                    }
                  </div>
                }
              </div>

              <div class="shell-prompt-bar">
                <span class="shell-prompt-cwd" [title]="secondPane.cwd">
                  {{ shortCwd(secondPane.cwd) }} %
                </span>
                <input
                  type="text"
                  class="shell-prompt-input"
                  [attr.aria-label]="'Split terminal input for ' + currentTab.title"
                  [disabled]="secondPane.exited"
                  [placeholder]="
                    secondPane.exited
                      ? 'Session exited (code ' + (secondPane.exitCode ?? 0) + ')'
                      : 'Enter command...'
                  "
                  [value]="secondPane.inputDraft"
                  (focus)="focusPane('secondary')"
                  (input)="onPaneInputDraft('secondary', $event)"
                  (keydown)="onPaneInputKeydown('secondary', $event)"
                />
                <span class="shell-cursor-indicator" aria-hidden="true"></span>
              </div>
            </div>
          }
        </div>
      } @else {
        <div class="shell-empty">
          <dc-icon name="terminal" [size]="24" tone="muted" />
          <span>No active terminal session.</span>
          <button type="button" class="shell-action-btn active" (click)="openDefaultTab()">
            <dc-icon name="plus" [size]="13" />
            <span>Start Terminal</span>
          </button>
        </div>
      }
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
      border: 1px solid var(--dc-border-subtle);
      border-radius: var(--dc-radius-md);
      overflow: hidden;
    }

    .shell-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      min-height: 32px;
      padding: 0 8px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      color: var(--dc-text);
      flex-shrink: 0;
    }

    .shell-header-left,
    .shell-header-right {
      display: flex;
      align-items: center;
      gap: 4px;
      min-width: 0;
    }

    .shell-header-left {
      flex: 1;
      overflow: visible;
    }

    .shell-title {
      display: inline-flex;
      align-items: center;
      gap: 5px;
      font-weight: 600;
      font-size: var(--dc-font-size-ui);
      margin-right: 4px;
      white-space: nowrap;
    }

    .shell-shared-badge {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      padding: 1px 7px;
      border-radius: 999px;
      border: 1px solid var(--dc-accent);
      background: color-mix(in srgb, var(--dc-accent) 14%, transparent);
      color: var(--dc-text);
      font-size: 11px;
      font-weight: 600;
      white-space: nowrap;
    }

    .shell-shared-badge.read-write {
      border-color: var(--dc-success);
      background: color-mix(in srgb, var(--dc-success) 14%, transparent);
    }

    .shell-shared-perm {
      font-family: var(--dc-font-mono);
      font-size: 10px;
      color: var(--dc-text-muted);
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

    .shell-tabs {
      display: flex;
      align-items: center;
      gap: 3px;
      overflow-x: auto;
      min-width: 0;
    }

    .shell-tab {
      display: inline-flex;
      align-items: center;
      border-radius: var(--dc-radius-sm);
      border: 1px solid transparent;
      background: transparent;
      height: 24px;
      padding: 0 4px 0 6px;
      gap: 3px;
    }

    .shell-tab:hover {
      background: var(--dc-bg-hover);
    }

    .shell-tab.active {
      background: var(--dc-bg-selected);
      border-color: var(--dc-border);
    }

    .shell-tab-btn {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      border: none;
      background: transparent;
      color: var(--dc-text);
      font-size: var(--dc-font-size-ui);
      cursor: pointer;
      padding: 0;
      white-space: nowrap;
    }

    .shell-tab-rename-input {
      width: 110px;
      height: 20px;
      padding: 0 4px;
      border: 1px solid var(--dc-accent);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: var(--dc-font-size-ui);
    }

    .shell-tab-close,
    .shell-icon-btn,
    .shell-action-btn,
    .shell-ai-trigger {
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
      height: 22px;
      padding: 0 6px;
      white-space: nowrap;
    }

    .shell-icon-btn {
      width: 24px;
      padding: 0;
    }

    .shell-tab-close {
      width: 18px;
      height: 18px;
      padding: 0;
      color: var(--dc-text-muted);
    }

    .shell-icon-btn:hover:not(:disabled),
    .shell-action-btn:hover:not(:disabled),
    .shell-tab-close:hover:not(:disabled),
    .shell-ai-trigger:hover:not(:disabled) {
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
    .shell-ai-trigger:focus-visible,
    .shell-tab-btn:focus-visible {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }

    .shell-icon-btn.active,
    .shell-action-btn.active {
      background: var(--dc-bg-selected);
      border-color: var(--dc-accent);
    }

    .shell-ai-trigger {
      font-weight: 600;
      border-color: var(--dc-border);
      background: var(--dc-bg-surface);
    }

    .shell-menu-anchor {
      position: relative;
      display: inline-flex;
    }

    .shell-dropdown {
      position: absolute;
      top: calc(100% + 4px);
      left: 0;
      min-width: 220px;
      padding: 4px;
      z-index: 40;
      background: var(--dc-bg-surface);
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-md);
      box-shadow: var(--dc-shadow);
      display: flex;
      flex-direction: column;
      gap: 2px;
    }

    .shell-dropdown-right {
      left: auto;
      right: 0;
    }

    .shell-dropdown-heading {
      padding: 4px 8px;
      font-size: 11px;
      font-weight: 600;
      color: var(--dc-text-muted);
    }

    .shell-dropdown-item {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      width: 100%;
      padding: 6px 8px;
      border: none;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text);
      cursor: pointer;
      text-align: left;
      font-size: var(--dc-font-size-ui);
    }

    .shell-dropdown-item:hover:not(:disabled) {
      background: var(--dc-bg-hover);
    }

    .shell-dropdown-item:disabled {
      opacity: 0.5;
      cursor: not-allowed;
    }

    .shell-dropdown-main {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      min-width: 0;
    }

    .shell-dropdown-meta {
      font-family: var(--dc-font-mono);
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .shell-status-pill {
      font-family: var(--dc-font-mono);
      font-size: 11px;
      padding: 1px 6px;
      border-radius: var(--dc-radius-sm);
    }

    .shell-status-pill.ready {
      background: var(--dc-bg-selected);
      color: var(--dc-accent);
    }

    .shell-status-pill.missing {
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text-muted);
    }

    .shell-dropdown-divider {
      height: 1px;
      margin: 4px 0;
      background: var(--dc-border-subtle);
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

    .shell-panes {
      display: flex;
      flex: 1;
      min-width: 0;
      min-height: 0;
      background: var(--term-bg);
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

    .shell-pane.focused {
      border-color: transparent;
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

    .shell-output {
      flex: 1;
      overflow-y: auto;
      padding: 8px 10px;
      font-family: var(--dc-term-font, var(--dc-font-mono));
      font-size: var(--dc-term-font-size, var(--dc-font-size-code));
      line-height: 1.45;
      white-space: pre-wrap;
      word-break: break-word;
      user-select: text;
    }

    .term-line {
      min-height: 1.45em;
    }

    .term-line.search-hit {
      background: var(--dc-bg-hover);
    }

    .term-line.search-current {
      background: var(--dc-bg-selected);
    }

    .term-span.bold {
      font-weight: 700;
    }

    .term-span.dim {
      opacity: 0.68;
    }

    .term-span.italic {
      font-style: italic;
    }

    .term-span.underline {
      text-decoration: underline;
    }

    .term-span.strikethrough {
      text-decoration: line-through;
    }

    .term-span.inverse {
      background: var(--term-fg);
      color: var(--term-bg);
    }

    .term-link {
      border: none;
      background: transparent;
      padding: 0;
      font: inherit;
      color: var(--term-ansi-4);
      text-decoration: underline;
      text-underline-offset: 2px;
      cursor: pointer;
    }

    .term-link:hover {
      color: var(--dc-accent);
    }

    .shell-prompt-bar {
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 5px 10px;
      border-top: 1px solid var(--dc-border-subtle);
      background: var(--term-bg);
      font-family: var(--dc-term-font, var(--dc-font-mono));
      font-size: var(--dc-term-font-size, var(--dc-font-size-code));
      flex-shrink: 0;
    }

    .shell-prompt-cwd {
      color: var(--term-ansi-6);
      font-weight: 600;
      white-space: nowrap;
    }

    .shell-prompt-input {
      flex: 1;
      min-width: 0;
      border: none;
      outline: none;
      background: transparent;
      color: var(--term-fg);
      caret-color: var(--term-cursor);
      font-family: inherit;
      font-size: inherit;
    }

    .shell-prompt-input:focus-visible {
      box-shadow: none;
    }

    .shell-cursor-indicator {
      width: 6px;
      height: 14px;
      background: var(--term-cursor);
      opacity: 0.75;
      border-radius: 1px;
      flex-shrink: 0;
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
  `,
})
export class ShellConsoleComponent {
  private readonly backend = inject(SHELL_BACKEND_API);
  private readonly destroyRef = inject(DestroyRef);
  private readonly viewportHost = viewChild<ElementRef<HTMLElement>>('viewportHost');
  private readonly aiPromptBar = viewChild(ShellAiPromptBarComponent);

  readonly initialCwd = input<string>('/workspace/dev-commander');
  readonly consoleFont = input<string>('var(--dc-font-mono)');
  readonly consoleFontSize = input<number>(13);
  readonly autoStart = input<boolean>(true);
  readonly sharedMode = input<TerminalSharedMode>('none');
  readonly aiCommandGenerator = input<TerminalAiCommandGenerator | null>(null);

  readonly fileLinkClicked = output<ShellFileLinkEvent>();
  readonly urlLinkClicked = output<string>();
  readonly activeCwdChanged = output<string>();
  readonly explainErrorRequested = output<TerminalExplainErrorEvent>();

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
  readonly activeMatchIndex = signal<number>(0);

  readonly customFormOpen = signal<boolean>(false);
  readonly customKind = signal<ShellKind>('shell');
  readonly customLabel = signal<string>('');
  readonly customCommand = signal<string>('');
  readonly customArgs = signal<string>('');

  readonly shellProfiles = computed(() => this.profiles().filter((p) => p.kind === 'shell'));
  readonly aiAgentProfiles = computed(() => this.profiles().filter((p) => p.kind === 'aiAgent'));

  readonly activeTab = computed(() => {
    const id = this.activeTabId();
    return this.tabs().find((tab) => tab.id === id) ?? null;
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
    const recent = pane.lines.slice(-20).map((line) => line.text);
    return {
      sessionId: pane.sessionId,
      cwd: pane.cwd,
      exitCode: code,
      command: pane.lastCommand ?? pane.history[pane.history.length - 1] ?? '',
      recentOutput: redactTerminalSecrets(recent),
    };
  });

  readonly searchMatches = computed<readonly number[]>(() => {
    const query = this.searchQuery().trim().toLowerCase();
    const pane = this.focusedPaneState();
    if (!query || !pane) {
      return [];
    }
    return pane.lines
      .filter((line) => line.text.toLowerCase().includes(query))
      .map((line) => line.id);
  });

  private lastCols = 120;
  private lastRows = 32;

  constructor() {
    void this.initialize();

    effect(() => {
      this.activeCwdChanged.emit(this.activeCwd());
    });

    effect((onCleanup) => {
      const hostEl = this.viewportHost()?.nativeElement;
      if (!hostEl || typeof ResizeObserver === 'undefined') {
        return;
      }
      const observer = new ResizeObserver((entries) => {
        const rect = entries[0]?.contentRect;
        if (!rect || rect.width <= 0 || rect.height <= 0) {
          return;
        }
        const cols = Math.max(20, Math.floor((rect.width - 20) / 8));
        const rows = Math.max(6, Math.floor((rect.height - 40) / 19));
        if (cols === this.lastCols && rows === this.lastRows) {
          return;
        }
        this.lastCols = cols;
        this.lastRows = rows;
        void this.resizeAllSessions(cols, rows);
      });
      observer.observe(hostEl);
      onCleanup(() => observer.disconnect());
    });

    this.destroyRef.onDestroy(() => {
      for (const tab of this.tabs()) {
        void this.backend.closeSession(tab.primary.sessionId);
        if (tab.secondary) {
          void this.backend.closeSession(tab.secondary.sessionId);
        }
      }
    });
  }

  async openDefaultTab(): Promise<void> {
    const defaultShell =
      this.shellProfiles().find((p) => p.available) ?? this.shellProfiles()[0] ?? null;
    await this.spawnNewTab(defaultShell ?? undefined);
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

  async runCommandInActiveTab(command: string, cwd?: string): Promise<void> {
    if (this.tabs().length === 0) {
      const defaultShell =
        this.shellProfiles().find((p) => p.available) ?? this.shellProfiles()[0] ?? undefined;
      await this.spawnNewTab(defaultShell, cwd);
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
    this.updatePane(current.id, current.focusedPane, (pane) => ({
      ...pane,
      inputDraft: command,
    }));
    this.aiPromptOpen.set(false);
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
      return;
    }

    const inheritCwd = this.activeCwd();
    const defaultShell = this.shellProfiles().find((p) => p.available);
    const pane = await this.createPaneSession(defaultShell, inheritCwd);
    this.updateTab(current.id, (tab) => ({
      ...tab,
      splitMode: mode,
      secondary: pane,
      focusedPane: 'secondary',
    }));
  }

  async closeSplitPane(): Promise<void> {
    const current = this.activeTab();
    if (!current?.secondary) {
      return;
    }
    const closingSessionId = current.secondary.sessionId;
    this.updateTab(current.id, (tab) => ({
      ...tab,
      splitMode: 'none',
      secondary: undefined,
      focusedPane: 'primary',
    }));
    await this.backend.closeSession(closingSessionId);
  }

  selectTab(tabId: string): void {
    this.activeTabId.set(tabId);
    this.activeMatchIndex.set(0);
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

  onRenameInput(event: Event): void {
    this.renameDraft.set(this.inputValue(event));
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
    const updated = await this.backend.detectProfiles(nextCustom);
    this.profiles.set(updated);
    this.customFormOpen.set(false);

    const created = updated.find((p) => p.id === spec.id);
    if (created) {
      await this.launchProfile(created);
    }
  }

  toggleSearch(): void {
    this.searchOpen.update((open) => !open);
    this.activeMatchIndex.set(0);
  }

  onSearchQueryInput(event: Event): void {
    this.searchQuery.set(this.inputValue(event));
    this.activeMatchIndex.set(0);
  }

  nextSearchMatch(): void {
    const matches = this.searchMatches();
    if (matches.length === 0) {
      return;
    }
    this.activeMatchIndex.set((this.activeMatchIndex() + 1) % matches.length);
  }

  prevSearchMatch(): void {
    const matches = this.searchMatches();
    if (matches.length === 0) {
      return;
    }
    this.activeMatchIndex.set((this.activeMatchIndex() - 1 + matches.length) % matches.length);
  }

  isSearchHit(lineId: number): boolean {
    return this.searchOpen() && this.searchMatches().includes(lineId);
  }

  isActiveSearchMatch(lineId: number): boolean {
    if (!this.searchOpen()) {
      return false;
    }
    const matches = this.searchMatches();
    return matches.length > 0 && matches[this.activeMatchIndex()] === lineId;
  }

  clearFocusedPane(): void {
    const current = this.activeTab();
    if (!current) {
      return;
    }
    this.updatePane(current.id, current.focusedPane, (pane) => ({
      ...pane,
      lines: [],
    }));
  }

  async interruptFocusedPane(): Promise<void> {
    const pane = this.focusedPaneState();
    if (!pane || pane.exited) {
      return;
    }
    await this.backend.sendSignal(pane.sessionId, 'interrupt');
  }

  onPaneInputDraft(which: 'primary' | 'secondary', event: Event): void {
    const current = this.activeTab();
    if (!current) {
      return;
    }
    const value = this.inputValue(event);
    this.updatePane(current.id, which, (pane) => ({ ...pane, inputDraft: value }));
  }

  async onPaneInputKeydown(which: 'primary' | 'secondary', event: KeyboardEvent): Promise<void> {
    const current = this.activeTab();
    if (!current) {
      return;
    }
    const pane = which === 'secondary' ? current.secondary : current.primary;
    if (!pane) {
      return;
    }

    if (event.ctrlKey && !event.metaKey && event.key.toLowerCase() === 'c') {
      event.preventDefault();
      await this.backend.sendSignal(pane.sessionId, 'interrupt');
      return;
    }

    if (event.ctrlKey && !event.metaKey && event.key.toLowerCase() === 'l') {
      event.preventDefault();
      this.clearFocusedPane();
      return;
    }

    if (event.key === 'ArrowUp') {
      if (pane.history.length === 0) {
        return;
      }
      event.preventDefault();
      const nextIdx = Math.max(0, pane.historyIndex - 1);
      this.updatePane(current.id, which, (p) => ({
        ...p,
        historyIndex: nextIdx,
        inputDraft: p.history[nextIdx] ?? '',
      }));
      return;
    }

    if (event.key === 'ArrowDown') {
      if (pane.history.length === 0) {
        return;
      }
      event.preventDefault();
      const nextIdx = Math.min(pane.history.length, pane.historyIndex + 1);
      this.updatePane(current.id, which, (p) => ({
        ...p,
        historyIndex: nextIdx,
        inputDraft: p.history[nextIdx] ?? '',
      }));
      return;
    }

    if (event.key === 'Enter') {
      event.preventDefault();
      const commandText = pane.inputDraft;
      const nextHistory =
        commandText.trim().length > 0 ? [...pane.history, commandText] : [...pane.history];
      this.errorBannerDismissed.set(false);
      this.updatePane(current.id, which, (p) => ({
        ...p,
        inputDraft: '',
        lastCommand: commandText.trim() ? commandText : p.lastCommand,
        lastExitCode: undefined,
        history: nextHistory,
        historyIndex: nextHistory.length,
      }));
      await this.backend.writeInput(pane.sessionId, `${commandText}\r`);
    }
  }

  onFileLinkClick(link: DetectedLink, cwd: string): void {
    this.fileLinkClicked.emit({
      target: link.target,
      line: link.line,
      column: link.column,
      cwd,
    });
  }

  onUrlLinkClick(url: string): void {
    this.urlLinkClicked.emit(url);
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
    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'i') {
      event.preventDefault();
      this.toggleAiPrompt();
      return;
    }
    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'f') {
      event.preventDefault();
      this.searchOpen.set(true);
      return;
    }
    if (event.key === 'Escape') {
      this.profileMenuOpen.set(false);
      this.aiMenuOpen.set(false);
      this.customFormOpen.set(false);
      this.aiPromptOpen.set(false);
    }
  }

  shortCwd(cwd: string): string {
    const clean = cwd.replace(/[/\\]+$/, '');
    const parts = clean.split(/[/\\]/);
    return parts[parts.length - 1] || cwd || '~';
  }

  inputValue(event: Event): string {
    return (event.target as HTMLInputElement).value;
  }

  private async initialize(): Promise<void> {
    const detected = await this.backend.detectProfiles(this.customProfiles());
    this.profiles.set(detected);
    if (this.autoStart() && this.tabs().length === 0) {
      await this.openDefaultTab();
    }
  }

  private async spawnNewTab(profile?: ShellProfile, cwdOverride?: string): Promise<void> {
    const cwd = cwdOverride ?? this.activeCwd();
    const pane = await this.createPaneSession(profile, cwd);
    const id = `term-tab-${nextTabSeq++}`;
    const existingLocalCount = this.tabs().filter((t) => t.kind === 'shell').length;
    const defaultTitle =
      profile?.kind === 'aiAgent'
        ? profile.label
        : existingLocalCount === 0
          ? 'Local'
          : `Local (${existingLocalCount + 1})`;

    const tab: TerminalTabState = {
      id,
      title: defaultTitle,
      customTitle: false,
      kind: profile?.kind ?? 'shell',
      primary: pane,
      splitMode: 'none',
      focusedPane: 'primary',
    };

    this.tabs.update((list) => [...list, tab]);
    this.activeTabId.set(id);
  }

  private async createPaneSession(
    profile: ShellProfile | undefined,
    cwd: string,
  ): Promise<TerminalPaneState> {
    const bufferedChunks: ShellOutputChunk[] = [];
    let registeredSessionId: string | null = null;

    const info = await this.backend.spawnSession(
      {
        profileId: profile?.id,
        command: profile?.command,
        args: profile?.args,
        cwd,
        cols: this.lastCols,
        rows: this.lastRows,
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

    registeredSessionId = info.sessionId;
    let pane: TerminalPaneState = {
      sessionId: info.sessionId,
      profileId: info.profileId,
      cwd: info.cwd,
      lines: [],
      history: [],
      historyIndex: 0,
      inputDraft: '',
      exited: false,
    };

    for (const chunk of bufferedChunks) {
      pane = applyChunkToPane(pane, chunk);
    }
    return pane;
  }

  private applyChunkToSession(chunk: ShellOutputChunk): void {
    if (chunk.exitCode !== undefined && chunk.exitCode !== 0) {
      this.errorBannerDismissed.set(false);
    }
    this.tabs.update((list) =>
      list.map((tab) => {
        if (tab.primary.sessionId === chunk.sessionId) {
          const updatedPrimary = applyChunkToPane(tab.primary, chunk);
          const nextTitle =
            !tab.customTitle && chunk.detectedTitle && tab.kind === 'aiAgent'
              ? chunk.detectedTitle
              : tab.title;
          return { ...tab, title: nextTitle, primary: updatedPrimary };
        }
        if (tab.secondary?.sessionId === chunk.sessionId) {
          return { ...tab, secondary: applyChunkToPane(tab.secondary, chunk) };
        }
        return tab;
      }),
    );
  }

  private async resizeAllSessions(cols: number, rows: number): Promise<void> {
    for (const tab of this.tabs()) {
      await this.backend.resizeSession(tab.primary.sessionId, cols, rows);
      if (tab.secondary) {
        await this.backend.resizeSession(tab.secondary.sessionId, cols, rows);
      }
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

function applyChunkToPane(pane: TerminalPaneState, chunk: ShellOutputChunk): TerminalPaneState {
  const clearRequested = chunk.raw.includes('\x1b[2J');
  const nextLines = clearRequested ? [] : [...pane.lines];

  if (chunk.spans.length > 0) {
    appendSpansToLines(nextLines, chunk.spans);
  }

  const trimmedLines =
    nextLines.length > MAX_SCROLLBACK_LINES
      ? nextLines.slice(nextLines.length - MAX_SCROLLBACK_LINES)
      : nextLines;

  return {
    ...pane,
    cwd: chunk.detectedCwd ?? pane.cwd,
    lines: trimmedLines,
    exited: pane.exited || chunk.exited,
    exitCode: chunk.exitCode ?? pane.exitCode,
    lastExitCode: chunk.exitCode !== undefined ? chunk.exitCode : pane.lastExitCode,
  };
}

function appendSpansToLines(lines: TerminalLine[], spans: readonly AnsiSpan[]): void {
  if (lines.length === 0) {
    lines.push(buildTerminalLine([]));
  }

  for (const span of spans) {
    const parts = span.text.split('\n');
    for (let i = 0; i < parts.length; i++) {
      const part = parts[i];
      if (part.length > 0) {
        const lastIdx = lines.length - 1;
        const nextSpans: AnsiSpan[] = [...lines[lastIdx].spans, { ...span, text: part }];
        lines[lastIdx] = buildTerminalLine(nextSpans, lines[lastIdx].id);
      }
      if (i < parts.length - 1) {
        lines.push(buildTerminalLine([]));
      }
    }
  }
}

function buildTerminalLine(spans: readonly AnsiSpan[], existingId?: number): TerminalLine {
  const text = spans.map((s) => s.text).join('');
  const links = detectTerminalLinks(text);
  const segments = buildRenderedSegments(spans, links);
  return {
    id: existingId ?? nextLineSeq++,
    text,
    spans,
    segments,
  };
}

function buildRenderedSegments(
  spans: readonly AnsiSpan[],
  links: readonly DetectedLink[],
): RenderedSegment[] {
  const segments: RenderedSegment[] = [];
  let cursor = 0;

  for (const span of spans) {
    const spanStart = cursor;
    const spanEnd = spanStart + span.text.length;
    cursor = spanEnd;

    const overlapping = links.filter((link) => link.start < spanEnd && link.end > spanStart);
    if (overlapping.length === 0) {
      segments.push(makeRenderedSegment(span, span.text));
      continue;
    }

    let localPos = spanStart;
    for (const link of overlapping) {
      const segStart = Math.max(localPos, link.start);
      const segEnd = Math.min(spanEnd, link.end);
      if (segStart > localPos) {
        const before = span.text.slice(localPos - spanStart, segStart - spanStart);
        segments.push(makeRenderedSegment(span, before));
      }
      if (segEnd > segStart) {
        const linkText = span.text.slice(segStart - spanStart, segEnd - spanStart);
        segments.push(makeRenderedSegment(span, linkText, link));
      }
      localPos = Math.max(localPos, segEnd);
    }
    if (localPos < spanEnd) {
      const after = span.text.slice(localPos - spanStart);
      segments.push(makeRenderedSegment(span, after));
    }
  }

  return segments;
}

function makeRenderedSegment(span: AnsiSpan, text: string, link?: DetectedLink): RenderedSegment {
  return {
    id: nextSegmentSeq++,
    text,
    fg: ansiColorToCss(span.fg),
    bg: ansiColorToCss(span.bg),
    bold: Boolean(span.bold),
    dim: Boolean(span.dim),
    italic: Boolean(span.italic),
    underline: Boolean(span.underline),
    inverse: Boolean(span.inverse),
    strikethrough: Boolean(span.strikethrough),
    link,
  };
}
