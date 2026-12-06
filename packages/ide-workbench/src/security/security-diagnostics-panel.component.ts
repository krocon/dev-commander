import { Component, computed, effect, inject, input, output, signal } from '@angular/core';
import { DataGridComponent, DcIconComponent, DcIconName } from '@dev-commander/ui-kit';
import {
  ColumnDef,
  SelectionModel,
  TableFactory,
  TableModelIf,
  TableOptions,
  px100,
  px120,
  px180,
  px220,
  px70,
  px80,
  px90,
} from '@guiexpert/table';
import {
  BuildTargetRow,
  DiagnosticsExportEvent,
  EnvVarRow,
  HotExitMode,
  LogLevel,
  LogSubsystem,
  ProcessSnapshotRow,
  RecoveryBufferItem,
  SecretAlertItem,
  SecurityLocationEvent,
  SecurityPanelTab,
  SecuritySeverity,
  SettingsScope,
  VulnerabilityRow,
} from './security.models';
import { SecurityCenterService } from './security-center.service';

interface SecurityTabDescriptor {
  readonly id: SecurityPanelTab;
  readonly label: string;
  readonly icon: DcIconName;
}

const SECURITY_TABS: readonly SecurityTabDescriptor[] = [
  { id: 'trust-security', label: 'Trust', icon: 'shield' },
  { id: 'recovery-backups', label: 'Recovery', icon: 'history' },
  { id: 'processes-logs', label: 'Processes', icon: 'activity' },
  { id: 'env-workspaces', label: '.env & WS', icon: 'layers' },
];

const SEVERITY_FILTERS: readonly ('all' | SecuritySeverity)[] = [
  'all',
  'critical',
  'high',
  'moderate',
  'low',
];

const LOG_LEVELS: readonly ('ALL' | LogLevel)[] = ['ALL', 'ERROR', 'WARN', 'INFO', 'DEBUG'];

const LOG_SUBSYSTEMS: readonly ('all' | LogSubsystem)[] = [
  'all',
  'core',
  'editor',
  'lsp',
  'git',
  'debug',
  'ai',
  'ext',
];

const SETTINGS_SCOPES: readonly SettingsScope[] = ['user', 'workspace', 'folder'];
const HOT_EXIT_MODES: readonly HotExitMode[] = ['onExit', 'onExitAndWindowClose', 'off'];

@Component({
  selector: 'dc-security-diagnostics-panel',
  imports: [DataGridComponent, DcIconComponent],
  host: {
    class: 'dc-sec-panel-host',
  },
  template: `
    <section class="dc-sec-panel" aria-label="Security and Diagnostics">
      <header class="dc-sec-header">
        <div class="dc-sec-title">
          <dc-icon
            [name]="store.restrictedMode() ? 'shield-alert' : 'shield'"
            [tone]="store.restrictedMode() ? 'warning' : 'success'"
            [size]="14"
          />
          <span>Security</span>
          <span
            class="dc-sec-pill"
            [class.dc-sec-pill-warn]="store.restrictedMode()"
            [class.dc-sec-pill-ok]="!store.restrictedMode()"
          >
            {{ store.restrictedMode() ? 'Restricted' : 'Trusted' }}
          </span>
        </div>

        <div class="dc-sec-row">
          <button
            type="button"
            class="dc-sec-btn"
            title="Export Sanitized Diagnostics Bundle"
            (click)="triggerExportDiagnostics()"
          >
            <dc-icon name="download" [size]="12" />
            <span>Export</span>
          </button>
        </div>
      </header>

      <div class="dc-sec-tabs" role="tablist" aria-label="Security and diagnostics sections">
        @for (tab of tabs; track tab.id) {
          <button
            type="button"
            role="tab"
            class="dc-sec-tab"
            [id]="'dc-sec-tab-' + tab.id"
            [class.active]="activeTab() === tab.id"
            [attr.aria-selected]="activeTab() === tab.id"
            [attr.aria-controls]="'dc-sec-panel-' + tab.id"
            (click)="activeTab.set(tab.id)"
            (keydown)="onTabsKeydown($event)"
          >
            <dc-icon [name]="tab.icon" [size]="13" />
            <span>{{ tab.label }}</span>
            <span class="dc-sec-badge">{{ tabBadge(tab.id) }}</span>
          </button>
        }
      </div>

      <div
        class="dc-sec-body"
        role="tabpanel"
        [id]="'dc-sec-panel-' + activeTab()"
        [attr.aria-labelledby]="'dc-sec-tab-' + activeTab()"
      >
        @switch (activeTab()) {
          @case ('trust-security') {
            <div
              class="dc-sec-banner"
              [class.dc-sec-banner-warn]="store.restrictedMode()"
              [class.dc-sec-banner-ok]="!store.restrictedMode()"
              [attr.role]="store.restrictedMode() ? 'alert' : 'status'"
            >
              <dc-icon
                [name]="store.restrictedMode() ? 'lock' : 'unlock'"
                [tone]="store.restrictedMode() ? 'warning' : 'success'"
                [size]="15"
              />
              <div class="dc-sec-banner-copy">
                <strong>{{
                  store.restrictedMode()
                    ? 'Restricted Mode Active - Automatic tasks, LSP binaries, Git hooks, and AI shell are blocked.'
                    : 'Workspace Trusted: ' + store.currentWorkspacePath()
                }}</strong>
                <span class="dc-sec-muted">
                  Trusted folders: {{ store.trustedFolders().length }}
                </span>
              </div>
              <div class="dc-sec-row">
                @if (store.restrictedMode()) {
                  <button
                    type="button"
                    class="dc-sec-btn dc-sec-btn-accent"
                    (click)="store.trustCurrentFolder()"
                  >
                    <dc-icon name="shield" [size]="12" />
                    <span>Trust Folder</span>
                  </button>
                } @else {
                  <button
                    type="button"
                    class="dc-sec-btn dc-sec-btn-danger"
                    (click)="store.enterRestrictedMode()"
                  >
                    <dc-icon name="lock" [size]="12" />
                    <span>Switch to Restricted Mode</span>
                  </button>
                }
              </div>
            </div>

            <div class="dc-sec-split">
              <div class="dc-sec-pane">
                <div class="dc-sec-toolbar dc-sec-wrap">
                  <span class="dc-sec-subhead">
                    <dc-icon name="shield-alert" [size]="13" tone="danger" />
                    <span>Secrets ({{ store.activeSecretAlertCount() }})</span>
                  </span>
                  <div class="dc-sec-row">
                    <button type="button" class="dc-sec-btn" (click)="runSecretScan()">
                      <dc-icon name="search" [size]="12" />
                      <span>Scan</span>
                    </button>
                    @if (selectedSecret(); as secret) {
                      <button
                        type="button"
                        class="dc-sec-btn"
                        (click)="
                          openLocation.emit({
                            filePath: secret.filePath,
                            line: secret.line,
                            column: secret.column,
                          })
                        "
                      >
                        <dc-icon name="file-code" [size]="12" />
                        <span>Open</span>
                      </button>
                      <button
                        type="button"
                        class="dc-sec-btn"
                        (click)="store.toggleIgnoreSecretAlert(secret.id)"
                      >
                        <span>{{ secret.ignored ? 'Unignore' : 'Ignore' }}</span>
                      </button>
                    }
                  </div>
                </div>
                <div class="dc-sec-grid-wrap">
                  <dc-data-grid
                    [tableModel]="secretsTableModel()"
                    [tableOptions]="secretsTableOptions"
                    ariaLabel="Detected secret and credential alerts"
                  />
                </div>
              </div>

              <div class="dc-sec-pane">
                <div class="dc-sec-toolbar dc-sec-wrap">
                  <span class="dc-sec-subhead">
                    <dc-icon name="package" [size]="13" tone="warning" />
                    <span>Dependency CVEs</span>
                  </span>
                  <div
                    class="dc-sec-row"
                    role="group"
                    aria-label="Filter vulnerabilities by severity"
                  >
                    @for (sev of severityFilters; track sev) {
                      <button
                        type="button"
                        class="dc-sec-chip"
                        [class.active]="store.vulnerabilitySeverityFilter() === sev"
                        [attr.aria-pressed]="store.vulnerabilitySeverityFilter() === sev"
                        (click)="onSeverityFilter(sev)"
                      >
                        {{ sev === 'all' ? 'All' : sev.toUpperCase() }}
                      </button>
                    }
                  </div>
                  @if (selectedVulnerability(); as vuln) {
                    <button
                      type="button"
                      class="dc-sec-btn"
                      (click)="
                        openLocation.emit({ filePath: vuln.manifestPath, line: vuln.manifestLine })
                      "
                    >
                      <dc-icon name="file-code" [size]="12" />
                      <span>Open Manifest</span>
                    </button>
                    @if (vuln.fixVersion) {
                      <button
                        type="button"
                        class="dc-sec-btn dc-sec-btn-accent"
                        (click)="applySelectedVulnFix(vuln)"
                      >
                        <dc-icon name="check" [size]="12" />
                        <span>Patch -> {{ vuln.fixVersion }}</span>
                      </button>
                    }
                  }
                </div>
                <div class="dc-sec-grid-wrap">
                  <dc-data-grid
                    [tableModel]="vulnsTableModel()"
                    [tableOptions]="vulnsTableOptions"
                    ariaLabel="Dependency vulnerabilities table"
                  />
                </div>
              </div>
            </div>
          }

          @case ('recovery-backups') {
            <div class="dc-sec-toolbar dc-sec-wrap">
              <span class="dc-sec-subhead">
                <dc-icon name="history" [size]="13" tone="accent" />
                <span>Hot Exit:</span>
              </span>
              <div class="dc-sec-row" role="group" aria-label="Hot exit mode">
                @for (mode of hotExitModes; track mode) {
                  <button
                    type="button"
                    class="dc-sec-chip"
                    [class.active]="store.hotExitMode() === mode"
                    [attr.aria-pressed]="store.hotExitMode() === mode"
                    (click)="store.setHotExitMode(mode)"
                  >
                    {{ mode }}
                  </button>
                }
              </div>
              <div class="dc-sec-row dc-sec-push-right">
                <button
                  type="button"
                  class="dc-sec-btn dc-sec-btn-accent"
                  [disabled]="store.selectedRecoveryCount() === 0"
                  (click)="store.recoverSelected()"
                >
                  <dc-icon name="check" [size]="12" />
                  <span>Recover Selected ({{ store.selectedRecoveryCount() }})</span>
                </button>
                <button
                  type="button"
                  class="dc-sec-btn dc-sec-btn-danger"
                  [disabled]="store.recoverableBuffers().length === 0"
                  (click)="store.discardAll()"
                >
                  <dc-icon name="trash" [size]="12" />
                  <span>Discard All</span>
                </button>
              </div>
            </div>

            <div class="dc-sec-scroll">
              @if (store.uncleanShutdownDetected()) {
                <div class="dc-sec-banner dc-sec-banner-warn" role="alert">
                  <dc-icon name="warning" [size]="15" tone="warning" />
                  <div class="dc-sec-banner-copy">
                    <strong>Unclean shutdown detected:</strong> Select unsaved buffers below to
                    restore or compare with disk before recovering.
                  </div>
                </div>
              }

              <div class="dc-sec-section">
                <h2 class="dc-sec-h2">Recoverable Dirty Buffers</h2>
                @for (buf of store.recoverableBuffers(); track buf.id) {
                  <div class="dc-sec-card">
                    <label class="dc-sec-check" [for]="'rec-chk-' + buf.id">
                      <input
                        [id]="'rec-chk-' + buf.id"
                        type="checkbox"
                        [checked]="buf.selected"
                        (change)="store.toggleBufferSelection(buf.id)"
                      />
                      <span class="dc-sec-card-title">{{ buf.displayName }}</span>
                    </label>
                    <span class="dc-sec-mono dc-sec-muted">{{ buf.filePath }}</span>
                    <span class="dc-sec-pill">{{ buf.lineCount }} lines</span>
                    <button
                      type="button"
                      class="dc-sec-btn"
                      (click)="compareRecoveryWithDisk.emit(buf)"
                    >
                      <dc-icon name="git-diff" [size]="12" />
                      <span>Compare with Disk</span>
                    </button>
                  </div>
                } @empty {
                  <div class="dc-sec-empty">No pending crash-recovery buffers.</div>
                }
              </div>

              <div class="dc-sec-section">
                <div class="dc-sec-section-head">
                  <h2 class="dc-sec-h2">Automatic Backup Generations</h2>
                  <button type="button" class="dc-sec-btn" (click)="store.createBackup()">
                    <dc-icon name="plus" [size]="12" />
                    <span>Create Backup Now</span>
                  </button>
                </div>
                @for (bak of store.backupGenerations(); track bak.id) {
                  <div class="dc-sec-card">
                    <dc-icon name="history" [size]="13" tone="muted" />
                    <div class="dc-sec-banner-copy">
                      <span class="dc-sec-card-title">{{ bak.label }}</span>
                      <span class="dc-sec-mono dc-sec-muted">
                        {{ bak.scope }} | {{ bak.itemCount }} items | {{ bak.sizeKb }} KB |
                        {{ bak.createdAtIso }}
                      </span>
                    </div>
                    @if (store.lastRestoredBackupId() === bak.id) {
                      <span class="dc-sec-pill dc-sec-pill-ok">Restored</span>
                    }
                    <button type="button" class="dc-sec-btn" (click)="store.restoreBackup(bak.id)">
                      <dc-icon name="refresh" [size]="12" />
                      <span>Restore</span>
                    </button>
                  </div>
                }
              </div>
            </div>
          }

          @case ('processes-logs') {
            <div class="dc-sec-split">
              <div class="dc-sec-pane">
                <div class="dc-sec-toolbar">
                  <span class="dc-sec-subhead">
                    <dc-icon name="cpu" [size]="13" tone="accent" />
                    <span>Process Explorer</span>
                  </span>
                  <button type="button" class="dc-sec-btn" (click)="store.refreshProcesses()">
                    <dc-icon name="refresh" [size]="12" />
                    <span>Refresh</span>
                  </button>
                  @if (selectedProcess(); as proc) {
                    <button
                      type="button"
                      class="dc-sec-btn"
                      [disabled]="!proc.restartable"
                      (click)="store.restartProcess(proc.id)"
                    >
                      <dc-icon name="refresh" [size]="12" />
                      <span>Restart</span>
                    </button>
                    <button
                      type="button"
                      class="dc-sec-btn dc-sec-btn-danger"
                      [disabled]="!proc.restartable || proc.status === 'stopped'"
                      (click)="store.killProcess(proc.id)"
                    >
                      <dc-icon name="stop" [size]="12" />
                      <span>Kill</span>
                    </button>
                  }
                </div>
                <div class="dc-sec-grid-wrap">
                  <dc-data-grid
                    [tableModel]="processesTableModel()"
                    [tableOptions]="processesTableOptions"
                    ariaLabel="IDE process and resource monitor table"
                  />
                </div>
              </div>

              <div class="dc-sec-pane">
                <div class="dc-sec-toolbar dc-sec-wrap">
                  <span class="dc-sec-subhead">
                    <dc-icon name="terminal" [size]="13" tone="accent" />
                    <span>Log Viewer</span>
                  </span>
                  <select
                    class="dc-sec-select"
                    aria-label="Filter logs by level"
                    [value]="store.levelFilter()"
                    (change)="onLogLevelChange($event)"
                  >
                    @for (lvl of logLevels; track lvl) {
                      <option [value]="lvl">{{ lvl }}</option>
                    }
                  </select>
                  <select
                    class="dc-sec-select"
                    aria-label="Filter logs by subsystem"
                    [value]="store.subsystemFilter()"
                    (change)="onLogSubsystemChange($event)"
                  >
                    @for (sub of logSubsystems; track sub) {
                      <option [value]="sub">{{ sub }}</option>
                    }
                  </select>
                  <input
                    type="search"
                    class="dc-sec-input"
                    placeholder="Filter log messages..."
                    aria-label="Filter log messages"
                    [value]="store.logSearchQuery()"
                    (input)="onLogSearchInput($event)"
                  />
                  <button
                    type="button"
                    class="dc-sec-chip"
                    [class.active]="store.liveFollow()"
                    [attr.aria-pressed]="store.liveFollow()"
                    (click)="store.toggleLiveFollow()"
                  >
                    <dc-icon name="activity" [size]="12" />
                    <span>Live Follow</span>
                  </button>
                </div>
                <div class="dc-sec-grid-wrap">
                  <dc-data-grid
                    [tableModel]="logsTableModel()"
                    ariaLabel="Rotating structured IDE log viewer"
                  />
                </div>
              </div>
            </div>
          }

          @case ('env-workspaces') {
            <div class="dc-sec-toolbar dc-sec-wrap">
              <span class="dc-sec-subhead">
                <dc-icon name="settings" [size]="13" tone="accent" />
                <span>Layered Settings Scope:</span>
              </span>
              <div class="dc-sec-row" role="group" aria-label="Layered settings scope">
                @for (scope of settingsScopes; track scope) {
                  <button
                    type="button"
                    class="dc-sec-chip"
                    [class.active]="store.activeSettingsScope() === scope"
                    [attr.aria-pressed]="store.activeSettingsScope() === scope"
                    (click)="store.setActiveSettingsScope(scope)"
                  >
                    {{ scope }}
                  </button>
                }
              </div>

              <span class="dc-sec-subhead dc-sec-push-right">
                <dc-icon name="lock" [size]="13" tone="warning" />
                <span>.env Profile:</span>
              </span>
              <div class="dc-sec-row" role="group" aria-label="Environment profile selector">
                @for (profile of store.envProfiles(); track profile) {
                  <button
                    type="button"
                    class="dc-sec-chip"
                    [class.active]="store.activeEnvProfile() === profile"
                    [attr.aria-pressed]="store.activeEnvProfile() === profile"
                    (click)="onEnvProfileSelect(profile)"
                  >
                    {{ profile }}
                  </button>
                }
              </div>
            </div>

            <div class="dc-sec-split">
              <div class="dc-sec-pane">
                <div class="dc-sec-toolbar dc-sec-wrap">
                  <span class="dc-sec-subhead">
                    <dc-icon name="lock" [size]="13" tone="warning" />
                    <span>.env Variables (secrets masked by default)</span>
                  </span>
                  @if (selectedEnvVar(); as envRow) {
                    @if (envRow.sensitive) {
                      <button
                        type="button"
                        class="dc-sec-btn"
                        (click)="store.toggleEnvReveal(envRow.id)"
                      >
                        <dc-icon [name]="envRow.revealed ? 'eye-off' : 'eye'" [size]="12" />
                        <span>{{ envRow.revealed ? 'Mask' : 'Reveal' }} {{ envRow.key }}</span>
                      </button>
                    }
                  }
                  <button type="button" class="dc-sec-btn" (click)="store.hideAllEnvSecrets()">
                    <dc-icon name="eye-off" [size]="12" />
                    <span>Hide All</span>
                  </button>
                </div>
                <div class="dc-sec-grid-wrap">
                  <dc-data-grid
                    [tableModel]="envTableModel()"
                    [tableOptions]="envTableOptions"
                    ariaLabel="Environment variables table with secret masking"
                  />
                </div>
              </div>

              <div class="dc-sec-pane dc-sec-scroll">
                <div class="dc-sec-section">
                  <div class="dc-sec-section-head">
                    <h2 class="dc-sec-h2">Multi-Root .dc-workspace Folders</h2>
                    <span class="dc-sec-muted">Scope: {{ store.activeSettingsScope() }}</span>
                  </div>
                  @for (folder of store.workspaceFolders(); track folder.id) {
                    <div class="dc-sec-card">
                      <dc-icon name="folder" [size]="14" tone="accent" />
                      <div class="dc-sec-banner-copy">
                        <span class="dc-sec-card-title">{{ folder.name }}</span>
                        <span class="dc-sec-mono dc-sec-muted">{{ folder.path }}</span>
                      </div>
                      <span
                        class="dc-sec-pill"
                        [class.dc-sec-pill-ok]="folder.trusted"
                        [class.dc-sec-pill-warn]="!folder.trusted"
                      >
                        {{ folder.trusted ? 'Trusted' : 'Restricted' }}
                      </span>
                      @if (!folder.trusted) {
                        <button
                          type="button"
                          class="dc-sec-btn"
                          (click)="store.trustFolder(folder.path)"
                        >
                          Trust
                        </button>
                      }
                    </div>
                  }
                </div>

                <div class="dc-sec-section">
                  <h2 class="dc-sec-h2">Multi-Build-System Targets</h2>
                  @for (target of store.buildTargets(); track target.id) {
                    <div class="dc-sec-card">
                      <span class="dc-sec-pill">{{ target.buildSystem }}</span>
                      <div class="dc-sec-banner-copy">
                        <span class="dc-sec-card-title">{{ target.name }}</span>
                        <span class="dc-sec-mono dc-sec-muted">
                          {{ target.sourceFile }}:{{ target.line }} - {{ target.command }}
                        </span>
                      </div>
                      <button
                        type="button"
                        class="dc-sec-btn dc-sec-btn-accent"
                        (click)="runBuildTarget.emit(target)"
                      >
                        <dc-icon name="play" [size]="12" />
                        <span>Run</span>
                      </button>
                    </div>
                  }
                </div>
              </div>
            </div>
          }
        }
      </div>
    </section>
  `,
  styles: `
    :host {
      display: block;
      width: 100%;
      height: 100%;
      min-width: 0;
      min-height: 0;
    }

    .dc-sec-panel {
      display: flex;
      flex-direction: column;
      height: 100%;
      background: var(--dc-bg-toolwindow);
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: var(--dc-font-size-ui);
      overflow: hidden;
      container-type: inline-size;
    }

    .dc-sec-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 6px;
      padding: 5px 8px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-wrap: nowrap;
      flex-shrink: 0;
    }

    .dc-sec-title,
    .dc-sec-row,
    .dc-sec-subhead {
      display: flex;
      align-items: center;
      gap: 6px;
      flex-wrap: wrap;
    }

    .dc-sec-title,
    .dc-sec-subhead {
      font-weight: 600;
      font-size: 12px;
    }

    .dc-sec-pill {
      display: inline-flex;
      align-items: center;
      padding: 1px 7px;
      border-radius: 999px;
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface);
      color: var(--dc-text-muted);
      font-family: var(--dc-font-mono);
      font-size: 10px;
      font-weight: 600;
    }

    .dc-sec-pill-ok {
      border-color: var(--dc-success);
      background: color-mix(in oklab, var(--dc-success) 16%, var(--dc-bg-surface));
      color: var(--dc-success);
    }

    .dc-sec-pill-warn {
      border-color: var(--dc-warning);
      background: color-mix(in oklab, var(--dc-warning) 18%, var(--dc-bg-surface));
      color: var(--dc-warning);
    }

    .dc-sec-tabs {
      display: flex;
      align-items: center;
      gap: 2px;
      padding: 3px 6px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
      overflow-x: auto;
      scrollbar-width: none;
      flex-shrink: 0;
    }

    .dc-sec-tab {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      padding: 3px 7px;
      border: 1px solid transparent;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text-muted);
      font-size: 11px;
      font-weight: 500;
      cursor: pointer;
      white-space: nowrap;
      flex-shrink: 0;
    }

    .dc-sec-tab:hover {
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }

    .dc-sec-tab.active {
      background: var(--dc-bg-selected);
      color: var(--dc-accent);
      border-color: transparent;
      font-weight: 600;
    }

    .dc-sec-badge {
      padding: 0 5px;
      border-radius: 999px;
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text-muted);
      font-family: var(--dc-font-mono);
      font-size: 10px;
    }

    .dc-sec-body {
      flex: 1;
      min-height: 0;
      display: flex;
      flex-direction: column;
      overflow: hidden;
    }

    .dc-sec-banner {
      display: flex;
      flex-direction: column;
      align-items: stretch;
      gap: 6px;
      padding: 7px 8px;
      border-bottom: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      font-size: 11.5px;
      flex-shrink: 0;
    }

    @container (min-width: 480px) {
      .dc-sec-banner {
        flex-direction: row;
        align-items: center;
      }
    }

    .dc-sec-banner-warn {
      background: color-mix(in oklab, var(--dc-warning) 14%, var(--dc-bg-surface));
      border-bottom-color: var(--dc-warning);
    }

    .dc-sec-banner-ok {
      background: color-mix(in oklab, var(--dc-success) 10%, var(--dc-bg-surface));
    }

    .dc-sec-banner-copy {
      flex: 1;
      min-width: 0;
      display: flex;
      flex-direction: column;
      gap: 2px;
      overflow-wrap: anywhere;
    }

    .dc-sec-split {
      flex: 1;
      min-height: 0;
      display: grid;
      grid-template-rows: minmax(0, 1fr) minmax(0, 1fr);
      overflow: hidden;
    }

    .dc-sec-pane {
      display: flex;
      flex-direction: column;
      min-height: 0;
      min-width: 0;
      overflow: hidden;
      border-bottom: 1px solid var(--dc-border-subtle);
    }

    .dc-sec-pane.dc-sec-scroll {
      overflow-y: auto;
    }

    .dc-sec-toolbar {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 4px;
      padding: 4px 8px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
      min-width: 0;
    }

    .dc-sec-wrap {
      flex-wrap: wrap;
    }

    .dc-sec-push-right {
      margin-left: auto;
    }

    .dc-sec-grid-wrap {
      flex: 1;
      min-height: 0;
      overflow: hidden;
    }

    .dc-sec-scroll {
      flex: 1;
      min-height: 0;
      overflow-y: auto;
      padding: 8px 10px;
      display: flex;
      flex-direction: column;
      gap: 10px;
    }

    .dc-sec-section {
      display: flex;
      flex-direction: column;
      gap: 6px;
    }

    .dc-sec-section-head {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
    }

    .dc-sec-h2 {
      margin: 0;
      font-size: 11px;
      font-weight: 600;
      text-transform: uppercase;
      letter-spacing: 0.04em;
      color: var(--dc-text-muted);
    }

    .dc-sec-card {
      display: flex;
      align-items: center;
      gap: 8px;
      padding: 7px 10px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      flex-wrap: wrap;
    }

    .dc-sec-card-title {
      font-weight: 600;
      font-size: 12px;
    }

    .dc-sec-check {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      cursor: pointer;
    }

    .dc-sec-input,
    .dc-sec-select {
      height: 24px;
      padding: 2px 7px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 11px;
    }

    .dc-sec-input {
      min-width: 150px;
      flex: 1;
    }

    .dc-sec-btn,
    .dc-sec-chip {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      min-height: 24px;
      padding: 0 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 11px;
      cursor: pointer;
      white-space: nowrap;
    }

    .dc-sec-chip {
      color: var(--dc-text-muted);
    }

    .dc-sec-chip.active {
      background: var(--dc-bg-selected);
      border-color: var(--dc-accent);
      color: var(--dc-text);
      font-weight: 600;
    }

    .dc-sec-btn-accent {
      background: var(--dc-accent);
      border-color: var(--dc-accent);
      color: var(--dc-accent-fg);
      font-weight: 600;
    }

    .dc-sec-btn-danger {
      border-color: var(--dc-danger);
      color: var(--dc-danger);
    }

    .dc-sec-btn:hover:not(:disabled),
    .dc-sec-chip:hover {
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }

    .dc-sec-btn-accent:hover:not(:disabled) {
      background: var(--dc-accent);
      color: var(--dc-accent-fg);
      filter: brightness(1.06);
    }

    .dc-sec-btn:disabled {
      opacity: 0.45;
      cursor: not-allowed;
    }

    .dc-sec-tab:focus-visible,
    .dc-sec-btn:focus-visible,
    .dc-sec-chip:focus-visible,
    .dc-sec-input:focus-visible,
    .dc-sec-select:focus-visible {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }

    .dc-sec-mono {
      font-family: var(--dc-font-mono);
      font-size: 11px;
    }

    .dc-sec-muted {
      color: var(--dc-text-muted);
      font-size: 11px;
    }

    .dc-sec-empty {
      padding: 16px;
      text-align: center;
      color: var(--dc-text-muted);
      font-size: 12px;
    }
  `,
})
export class SecurityDiagnosticsPanelComponent {
  readonly store = inject(SecurityCenterService);

  readonly initialTab = input<SecurityPanelTab>('trust-security');
  readonly activeFilePath = input<string>('');
  readonly activeFileContent = input<string>('');

  readonly openLocation = output<SecurityLocationEvent>();
  readonly compareRecoveryWithDisk = output<RecoveryBufferItem>();
  readonly runBuildTarget = output<BuildTargetRow>();
  readonly exportDiagnostics = output<DiagnosticsExportEvent>();

  readonly tabs = SECURITY_TABS;
  readonly severityFilters = SEVERITY_FILTERS;
  readonly logLevels = LOG_LEVELS;
  readonly logSubsystems = LOG_SUBSYSTEMS;
  readonly settingsScopes = SETTINGS_SCOPES;
  readonly hotExitModes = HOT_EXIT_MODES;

  readonly activeTab = signal<SecurityPanelTab>('trust-security');
  readonly selectedSecretIndex = signal<number>(0);
  readonly selectedVulnIndex = signal<number>(0);
  readonly selectedProcessIndex = signal<number>(0);
  readonly selectedEnvIndex = signal<number>(0);

  readonly selectedSecret = computed<SecretAlertItem | null>(() => {
    const list = this.store.secretAlerts();
    return list[this.selectedSecretIndex()] ?? list[0] ?? null;
  });

  readonly selectedVulnerability = computed<VulnerabilityRow | null>(() => {
    const list = this.store.filteredVulnerabilities();
    return list[this.selectedVulnIndex()] ?? list[0] ?? null;
  });

  readonly selectedProcess = computed<ProcessSnapshotRow | null>(() => {
    const list = this.store.processes();
    return list[this.selectedProcessIndex()] ?? list[0] ?? null;
  });

  readonly selectedEnvVar = computed<EnvVarRow | null>(() => {
    const list = this.store.filteredEnvVars();
    return list[this.selectedEnvIndex()] ?? list[0] ?? null;
  });

  readonly secretsTableOptions: Partial<TableOptions> = this.createRowSelectionOptions((idx) => {
    this.selectedSecretIndex.set(idx);
  });

  readonly secretsTableModel = computed<TableModelIf>(() => {
    const rows = this.store.secretAlerts().map((item) => ({
      severity: item.severity.toUpperCase(),
      kind: item.kind,
      source: item.source,
      location: `${item.filePath.split('/').pop() ?? item.filePath}:${item.line}`,
      preview: item.redactedPreview,
      state: item.ignored ? 'Ignored' : 'Active',
    }));

    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'severity', headerLabel: 'Severity', width: px90 }),
        ColumnDef.create({ property: 'kind', headerLabel: 'Secret Type', width: px180 }),
        ColumnDef.create({ property: 'source', headerLabel: 'Gate', width: px90 }),
        ColumnDef.create({ property: 'location', headerLabel: 'Location', width: px180 }),
        ColumnDef.create({ property: 'preview', headerLabel: 'Redacted Match', width: px180 }),
        ColumnDef.create({ property: 'state', headerLabel: 'State', width: px80 }),
      ],
    });
  });

  readonly vulnsTableOptions: Partial<TableOptions> = this.createRowSelectionOptions((idx) => {
    this.selectedVulnIndex.set(idx);
  });

  readonly vulnsTableModel = computed<TableModelIf>(() => {
    const rows = this.store.filteredVulnerabilities().map((item) => ({
      severity: item.severity.toUpperCase(),
      pkg: `${item.packageName}@${item.installedVersion}`,
      advisory: item.advisoryId,
      ecosystem: item.ecosystem,
      license: item.license,
      fix: item.fixVersion ?? '-',
    }));

    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'severity', headerLabel: 'Severity', width: px90 }),
        ColumnDef.create({ property: 'pkg', headerLabel: 'Package', width: px180 }),
        ColumnDef.create({ property: 'advisory', headerLabel: 'CVE / GHSA', width: px180 }),
        ColumnDef.create({ property: 'ecosystem', headerLabel: 'Source', width: px80 }),
        ColumnDef.create({ property: 'license', headerLabel: 'License', width: px100 }),
        ColumnDef.create({ property: 'fix', headerLabel: 'Fix Version', width: px100 }),
      ],
    });
  });

  readonly processesTableOptions: Partial<TableOptions> = this.createRowSelectionOptions((idx) => {
    this.selectedProcessIndex.set(idx);
  });

  readonly processesTableModel = computed<TableModelIf>(() => {
    const rows = this.store.processes().map((proc) => ({
      pid: String(proc.pid),
      name: proc.name,
      subsystem: proc.subsystem,
      status: proc.status.toUpperCase(),
      cpu: `${proc.cpuPct.toFixed(1)}%`,
      ram: `${proc.ramMb} MB`,
      uptime: `${Math.floor(proc.uptimeSec / 60)}m`,
    }));

    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'pid', headerLabel: 'PID', width: px70 }),
        ColumnDef.create({ property: 'name', headerLabel: 'Process / Subsystem', width: px220 }),
        ColumnDef.create({ property: 'subsystem', headerLabel: 'Type', width: px100 }),
        ColumnDef.create({ property: 'status', headerLabel: 'Status', width: px90 }),
        ColumnDef.create({ property: 'cpu', headerLabel: 'CPU', width: px70 }),
        ColumnDef.create({ property: 'ram', headerLabel: 'RAM', width: px80 }),
        ColumnDef.create({ property: 'uptime', headerLabel: 'Uptime', width: px70 }),
      ],
    });
  });

  readonly logsTableModel = computed<TableModelIf>(() => {
    const rows = this.store.filteredLogEntries().map((entry) => ({
      time: entry.timestampIso.slice(11, 19),
      level: entry.level,
      subsystem: entry.subsystem,
      message: entry.message,
    }));

    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'time', headerLabel: 'Time', width: px80 }),
        ColumnDef.create({ property: 'level', headerLabel: 'Level', width: px70 }),
        ColumnDef.create({ property: 'subsystem', headerLabel: 'Subsystem', width: px90 }),
        ColumnDef.create({ property: 'message', headerLabel: 'Message (Sanitized)', width: px220 }),
      ],
    });
  });

  readonly envTableOptions: Partial<TableOptions> = this.createRowSelectionOptions((idx) => {
    this.selectedEnvIndex.set(idx);
  });

  readonly envTableModel = computed<TableModelIf>(() => {
    const rows = this.store.filteredEnvVars().map((row) => ({
      key: row.key,
      value: this.store.getDisplayEnvValue(row),
      sourceFile: row.sourceFile,
      visibility: row.sensitive ? (row.revealed ? 'Revealed' : 'Masked') : 'Plain',
    }));

    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'key', headerLabel: 'Variable Key', width: px180 }),
        ColumnDef.create({ property: 'value', headerLabel: 'Value', width: px220 }),
        ColumnDef.create({ property: 'sourceFile', headerLabel: 'File', width: px120 }),
        ColumnDef.create({ property: 'visibility', headerLabel: 'Sensitivity', width: px100 }),
      ],
    });
  });

  constructor() {
    effect(() => {
      this.activeTab.set(this.initialTab());
    });
  }

  tabBadge(tab: SecurityPanelTab): number {
    switch (tab) {
      case 'trust-security':
        return this.store.activeSecretAlertCount() + this.store.vulnerabilities().length;
      case 'recovery-backups':
        return this.store.recoverableBuffers().length;
      case 'processes-logs':
        return this.store.filteredLogEntries().length;
      case 'env-workspaces':
        return this.store.filteredEnvVars().length;
    }
  }

  onTabsKeydown(event: KeyboardEvent): void {
    const idx = this.tabs.findIndex((t) => t.id === this.activeTab());
    if (event.key === 'ArrowRight') {
      event.preventDefault();
      this.activeTab.set(this.tabs[(idx + 1) % this.tabs.length].id);
    } else if (event.key === 'ArrowLeft') {
      event.preventDefault();
      this.activeTab.set(this.tabs[(idx - 1 + this.tabs.length) % this.tabs.length].id);
    }
  }

  onSeverityFilter(sev: 'all' | SecuritySeverity): void {
    this.store.setVulnerabilitySeverityFilter(sev);
    this.selectedVulnIndex.set(0);
  }

  applySelectedVulnFix(vuln: VulnerabilityRow): void {
    this.store.applyVulnerabilityFix(vuln.id);
    this.selectedVulnIndex.set(0);
  }

  runSecretScan(): void {
    if (this.store.isDesktopBacked) {
      void this.store.scanWorkspaceSecrets();
      return;
    }
    const content = this.activeFileContent();
    const path = this.activeFilePath().trim();
    if (content && path) {
      this.store.scanSampleContent(content, path, 'editor');
    } else {
      this.store.appendLog(
        'INFO',
        'core',
        'Workspace secret scan completed in browser preview (0 new secrets in active buffer).',
      );
    }
  }

  onLogLevelChange(event: Event): void {
    const el = event.target as HTMLSelectElement;
    this.store.setLevelFilter(el.value as 'ALL' | LogLevel);
  }

  onLogSubsystemChange(event: Event): void {
    const el = event.target as HTMLSelectElement;
    this.store.setSubsystemFilter(el.value as 'all' | LogSubsystem);
  }

  onLogSearchInput(event: Event): void {
    const el = event.target as HTMLInputElement;
    this.store.setLogSearchQuery(el.value);
  }

  onEnvProfileSelect(profile: string): void {
    this.store.setActiveEnvProfile(profile);
    this.selectedEnvIndex.set(0);
  }

  triggerExportDiagnostics(): void {
    const sanitizedJson = this.store.exportSanitizedDiagnosticsBundle();
    this.exportDiagnostics.emit({
      filename: `dev-commander-diagnostics-${Date.now()}.json`,
      sanitizedJson,
    });
  }

  private createRowSelectionOptions(
    onRowSelected: (rowIndex: number) => void,
  ): Partial<TableOptions> {
    const selectionModel = new SelectionModel('row', 'single');
    selectionModel.addEventSelectionChangedListener({
      onSelectionChanged: () => {
        const indices = selectionModel.getMergedRowIndices();
        if (indices.length > 0) {
          onRowSelected(indices[0]);
        }
      },
    });
    return {
      getSelectionModel: () => selectionModel,
    };
  }
}
