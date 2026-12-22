import { Component, computed, effect, inject, input, output, signal } from '@angular/core';
import { DcIconComponent } from '@dev-commander/ui-kit';
import { LspRegistryServerStatus, LspServerKind, LspServerStatus } from './lsp.models';
import { LspService } from './lsp.service';

interface LspPopoverRow {
  readonly key: string;
  readonly kind: LspServerKind;
  readonly label: string;
  readonly status: LspServerStatus | null;
  readonly badgeLabel: string;
  readonly badgeTone: 'ready' | 'busy' | 'warn' | 'muted';
  readonly binaryOrEnv: string | null;
  readonly installHint: string;
}

const CORE_LSP_ROWS: readonly {
  readonly kind: LspServerKind;
  readonly label: string;
  readonly defaultHint: string;
  readonly alwaysShow?: boolean;
}[] = [
  {
    kind: 'typeScript',
    label: 'TypeScript / JavaScript',
    defaultHint: 'pnpm add -D @vtsls/language-server typescript',
    alwaysShow: true,
  },
  {
    kind: 'eslint',
    label: 'ESLint',
    defaultHint: 'npm i -g vscode-langservers-extracted',
    alwaysShow: true,
  },
  {
    kind: 'angular',
    label: 'Angular Language Service',
    defaultHint: 'pnpm add -D @angular/language-server',
  },
  {
    kind: 'vue',
    label: 'Vue (Volar)',
    defaultHint: 'pnpm add -D @vue/language-server',
  },
  {
    kind: 'tailwind',
    label: 'Tailwind CSS',
    defaultHint: 'npm i -g @tailwindcss/language-server',
  },
  {
    kind: 'svelte',
    label: 'Svelte',
    defaultHint: 'npm i -g svelte-language-server',
  },
  {
    kind: 'rustAnalyzer',
    label: 'Rust (rust-analyzer)',
    defaultHint: 'rustup component add rust-analyzer',
    alwaysShow: true,
  },
  {
    kind: 'python',
    label: 'Python (basedpyright / pyright)',
    defaultHint: 'pip install basedpyright',
    alwaysShow: true,
  },
  {
    kind: 'pythonRuff',
    label: 'Python Ruff Linter',
    defaultHint: 'pip install ruff',
    alwaysShow: true,
  },
  {
    kind: 'java',
    label: 'Java (Eclipse jdtls)',
    defaultHint: 'brew install jdtls (requires JDK 17+)',
    alwaysShow: true,
  },
  {
    kind: 'html',
    label: 'HTML',
    defaultHint: 'npm i -g vscode-langservers-extracted',
    alwaysShow: true,
  },
  {
    kind: 'css',
    label: 'CSS / SCSS',
    defaultHint: 'npm i -g vscode-langservers-extracted',
    alwaysShow: true,
  },
  {
    kind: 'json',
    label: 'JSON',
    defaultHint: 'npm i -g vscode-langservers-extracted',
    alwaysShow: true,
  },
  {
    kind: 'sql',
    label: 'SQL',
    defaultHint: 'npm i -g sql-language-server',
    alwaysShow: true,
  },
];

@Component({
  selector: 'dc-lsp-status-popover',
  imports: [DcIconComponent],
  host: {
    '(document:keydown.escape)': 'onEscape()',
  },
  template: `
    @if (open()) {
      <div class="lsp-pop-backdrop" aria-hidden="true" (click)="closed.emit()"></div>
      <section
        class="lsp-pop-panel"
        role="dialog"
        aria-label="Language Server Status"
        aria-modal="false"
      >
        <header class="lsp-pop-header">
          <div class="lsp-pop-title">
            <dc-icon name="terminal" [size]="13" tone="accent" />
            <strong>Language Servers</strong>
          </div>
          <div class="lsp-pop-header-actions">
            <button
              type="button"
              class="lsp-pop-btn"
              (click)="openSettingsRequested.emit('languages-frameworks')"
            >
              Settings
            </button>
            <button
              type="button"
              class="lsp-pop-icon-btn"
              aria-label="Close language server status popover"
              (click)="closed.emit()"
            >
              <dc-icon name="close" [size]="12" />
            </button>
          </div>
        </header>

        @if (restrictedMode()) {
          <div class="lsp-pop-restricted" role="status">
            <div class="lsp-pop-restricted-text">
              <dc-icon name="shield-alert" [size]="13" tone="warning" />
              <span>
                Restricted Mode: workspace-local binaries (.venv, node_modules), LSP auto-install,
                project .dc/lsp.json servers, and Maven/Gradle imports are blocked.
              </span>
            </div>
            <button
              type="button"
              class="lsp-pop-btn lsp-pop-btn-primary"
              (click)="trustFolderRequested.emit()"
            >
              Trust Folder
            </button>
          </div>
        }

        @if (pendingInstallServer(); as target) {
          <div
            class="lsp-pop-confirm"
            role="alertdialog"
            aria-label="Confirm LSP server install"
            data-testid="lsp-install-confirm"
          >
            <div class="lsp-pop-confirm-text">
              <strong>
                {{ target.updateAvailable ? 'Update' : 'Install' }} {{ target.displayName }} (v{{
                  target.version
                }})?
              </strong>
              <span>
                Installs isolated into the IDE config directory (strategy:
                {{ target.installStrategy }}, license: {{ target.license }}). Global PATH is never
                modified.
              </span>
            </div>
            <div class="lsp-pop-confirm-actions">
              <button
                type="button"
                class="lsp-pop-btn lsp-pop-btn-primary"
                data-testid="lsp-install-confirm-btn"
                [disabled]="restrictedMode() || lsp.installingServerId() !== null"
                (click)="confirmInstall(target)"
              >
                Confirm Install
              </button>
              <button
                type="button"
                class="lsp-pop-btn"
                data-testid="lsp-install-cancel-btn"
                (click)="pendingInstallServer.set(null)"
              >
                Cancel
              </button>
            </div>
          </div>
        }

        @if (lsp.installProgress(); as prog) {
          @if (lsp.installingServerId()) {
            <div
              class="lsp-pop-progress"
              role="status"
              aria-live="polite"
              data-testid="lsp-install-progress"
            >
              <div class="lsp-pop-progress-head">
                <dc-icon name="spinner" [size]="12" [spin]="true" tone="accent" />
                <span>Installing {{ prog.serverId }} ({{ prog.stage }}): {{ prog.message }}</span>
              </div>
              <div
                class="lsp-pop-progress-bar"
                [class.lsp-pop-progress-bar-indeterminate]="installProgressPercent() === null"
                role="progressbar"
                [attr.aria-valuenow]="installProgressPercent()"
                aria-valuemin="0"
                aria-valuemax="100"
                [attr.aria-label]="'Installing ' + prog.serverId"
              >
                <div
                  class="lsp-pop-progress-fill"
                  [style.width.%]="installProgressPercent() ?? 35"
                ></div>
              </div>
            </div>
          }
        }

        @if (lsp.installError(); as err) {
          <div class="lsp-pop-error" role="alert">
            <span class="lsp-pop-error-text">{{ err }}</span>
            <button
              type="button"
              class="lsp-pop-error-dismiss"
              aria-label="Dismiss install error"
              (click)="lsp.clearInstallError()"
            >
              <dc-icon name="close" [size]="11" />
            </button>
          </div>
        }

        @if (activeFileServerRows().length > 0) {
          <div class="lsp-pop-section-label">Current File</div>
          <div
            class="lsp-pop-list lsp-pop-active-list"
            role="list"
            aria-label="Language servers for active file"
          >
            @for (item of activeFileServerRows(); track item.srv.id) {
              <div class="lsp-pop-row" role="listitem" [attr.data-lsp-registry-id]="item.srv.id">
                <div class="lsp-pop-row-main">
                  <div class="lsp-pop-row-top">
                    <span class="lsp-pop-name">{{ item.srv.displayName }}</span>
                    @if (item.liveBadgeLabel) {
                      <span
                        class="lsp-pop-badge"
                        [attr.data-tone]="item.liveBadgeTone"
                        [attr.data-testid]="'lsp-live-state-' + item.srv.id"
                      >
                        {{ item.liveBadgeLabel }}
                      </span>
                    }
                    <span
                      class="lsp-pop-badge"
                      [attr.data-tone]="item.srv.installed ? 'ready' : 'warn'"
                    >
                      {{
                        item.srv.installed
                          ? item.srv.managedByIde
                            ? 'IDE-Managed'
                            : 'Installed'
                          : 'Not Installed'
                      }}
                    </span>
                    <span class="lsp-pop-badge" data-tone="muted">
                      v{{ item.displayVersion }}
                    </span>
                    @if (item.srv.updateAvailable) {
                      <span class="lsp-pop-badge" data-tone="busy">
                        Update v{{ item.srv.version }}
                      </span>
                    }
                  </div>
                  <div class="lsp-pop-meta" [title]="item.metaLine">
                    {{ item.metaLine }}
                  </div>
                </div>
                <div class="lsp-pop-row-actions">
                  @if (
                    (!item.srv.installed || item.srv.updateAvailable) &&
                    item.srv.supportsAutoInstall
                  ) {
                    <button
                      type="button"
                      class="lsp-pop-btn lsp-pop-btn-primary"
                      [class.lsp-pop-btn-busy]="lsp.installingServerId() === item.srv.id"
                      [attr.data-testid]="'lsp-install-offer-' + item.srv.id"
                      [attr.aria-busy]="lsp.installingServerId() === item.srv.id ? 'true' : null"
                      [disabled]="restrictedMode() || lsp.installingServerId() !== null"
                      [title]="installButtonTitle(item.srv.id)"
                      (click)="requestInstall(item.srv)"
                    >
                      @if (lsp.installingServerId() === item.srv.id) {
                        <dc-icon name="spinner" [size]="11" [spin]="true" />
                        <span>Installing...</span>
                      } @else {
                        <span>{{
                          item.srv.updateAvailable ? 'Update' : 'Install ' + item.srv.id
                        }}</span>
                      }
                    </button>
                  } @else if (item.srv.installed) {
                    <button
                      type="button"
                      class="lsp-pop-btn"
                      (click)="
                        restartServer(
                          item.srv.serverKind,
                          item.liveStatus?.workspaceRoot ?? undefined
                        )
                      "
                    >
                      Restart
                    </button>
                  }
                  <button
                    type="button"
                    class="lsp-pop-btn"
                    (click)="showLogsRequested.emit(item.srv.serverKind)"
                  >
                    Logs
                  </button>
                </div>
              </div>
            }
          </div>
          <div class="lsp-pop-section-label">Configured Servers</div>
        }

        <div class="lsp-pop-list" role="list" aria-label="Configured language servers">
          @for (row of rows(); track row.key) {
            <div class="lsp-pop-row" role="listitem">
              <div class="lsp-pop-row-main">
                <div class="lsp-pop-row-top">
                  <span class="lsp-pop-name">{{ row.label }}</span>
                  <span class="lsp-pop-badge" [attr.data-tone]="row.badgeTone">
                    {{ row.badgeLabel }}
                  </span>
                  @if (row.status?.version; as ver) {
                    <span class="lsp-pop-badge" data-tone="muted">v{{ ver }}</span>
                  }
                  @if (row.status?.positionEncoding; as encoding) {
                    <span class="lsp-pop-badge" data-tone="muted">{{ encoding }}</span>
                  }
                </div>
                @if (row.binaryOrEnv) {
                  <div class="lsp-pop-meta" [title]="row.binaryOrEnv">{{ row.binaryOrEnv }}</div>
                }
                @if (row.badgeLabel === 'Not Found') {
                  <div class="lsp-pop-hint">
                    <code>{{ row.installHint }}</code>
                    <button
                      type="button"
                      class="lsp-pop-copy-btn"
                      [attr.aria-label]="'Copy install command for ' + row.label"
                      (click)="copyHint(row.kind, row.installHint)"
                    >
                      {{ copiedKind() === row.kind ? 'Copied' : 'Copy' }}
                    </button>
                  </div>
                }
              </div>

              <div class="lsp-pop-row-actions">
                @if (
                  row.status?.state === 'ready' ||
                  row.status?.state === 'indexing' ||
                  row.status?.state === 'starting'
                ) {
                  <button
                    type="button"
                    class="lsp-pop-btn"
                    [attr.aria-label]="'Restart ' + row.label"
                    (click)="restartServer(row.kind, row.status?.workspaceRoot ?? undefined)"
                  >
                    Restart
                  </button>
                } @else if (row.badgeLabel !== 'Not Found') {
                  <button
                    type="button"
                    class="lsp-pop-btn"
                    [attr.aria-label]="'Start ' + row.label"
                    (click)="startServer(row.kind, row.status?.workspaceRoot ?? undefined)"
                  >
                    Start
                  </button>
                }
                <button
                  type="button"
                  class="lsp-pop-btn"
                  [attr.aria-label]="'Show logs for ' + row.label"
                  (click)="showLogsRequested.emit(row.kind)"
                >
                  Show Logs
                </button>
              </div>
            </div>
          }
        </div>
      </section>
    }
  `,
  styleUrl: './lsp-status-popover.component.css',
})
export class LspStatusPopoverComponent {
  readonly lsp = inject(LspService);

  readonly open = input(false);
  readonly restrictedMode = input(false);
  readonly activeFilePath = input<string | null>(null);

  readonly closed = output<void>();
  readonly showLogsRequested = output<LspServerKind>();
  readonly trustFolderRequested = output<void>();
  readonly openSettingsRequested = output<'languages-frameworks'>();

  readonly copiedKind = signal<LspServerKind | null>(null);
  readonly pendingInstallServer = signal<LspRegistryServerStatus | null>(null);
  readonly activeFileRegistryServers = computed(() => this.lsp.activeFileRegistryServers());

  readonly installProgressPercent = computed<number | null>(() => {
    const prog = this.lsp.installProgress();
    if (!prog || !prog.totalBytes || prog.totalBytes <= 0) {
      return null;
    }
    return Math.min(100, Math.max(0, Math.round((prog.bytesDownloaded / prog.totalBytes) * 100)));
  });

  installButtonTitle(serverId: string): string {
    if (this.restrictedMode()) {
      return 'Disabled in Restricted Mode';
    }
    const active = this.lsp.installingServerId();
    if (active === serverId) {
      return `Installing ${serverId}...`;
    }
    if (active !== null) {
      return `Wait until ${active} finishes installing`;
    }
    return 'Install into isolated IDE directory';
  }

  readonly activeFileServerRows = computed(() => {
    const liveServers = this.lsp.servers();
    return this.activeFileRegistryServers().map((srv) => {
      const liveStatus =
        liveServers.find((s) => s.serverId === srv.id) ??
        liveServers.find((s) => s.kind === srv.serverKind) ??
        null;
      let liveBadgeLabel: string | null = null;
      let liveBadgeTone: LspPopoverRow['badgeTone'] = 'muted';
      if (liveStatus) {
        if (liveStatus.state === 'ready') {
          liveBadgeLabel = 'Ready';
          liveBadgeTone = 'ready';
        } else if (liveStatus.state === 'indexing') {
          const pct =
            liveStatus.progress?.percentage != null ? ` ${liveStatus.progress.percentage}%` : '';
          liveBadgeLabel = `Indexing${pct}`;
          liveBadgeTone = 'busy';
        } else if (liveStatus.state === 'starting') {
          liveBadgeLabel = 'Starting';
          liveBadgeTone = 'busy';
        } else if (liveStatus.state === 'error') {
          liveBadgeLabel = 'Error';
          liveBadgeTone = 'warn';
        }
      }
      const displayVersion = liveStatus?.version ?? srv.installedVersion ?? srv.version;
      const baseMeta = liveStatus?.binaryPath ?? srv.resolvedCommand ?? srv.description;
      const metaLine = liveStatus?.workspaceRoot
        ? `${baseMeta} | Root: ${liveStatus.workspaceRoot}`
        : baseMeta;
      return {
        srv,
        liveStatus,
        liveBadgeLabel,
        liveBadgeTone,
        displayVersion,
        metaLine,
      };
    });
  });

  constructor() {
    effect(() => {
      const isOpen = this.open();
      const filePath = this.activeFilePath();
      if (isOpen) {
        void this.lsp.refreshRegistry(filePath);
      } else {
        this.pendingInstallServer.set(null);
      }
    });
  }

  requestInstall(server: LspRegistryServerStatus): void {
    if (this.restrictedMode() || this.lsp.installingServerId() !== null) {
      return;
    }
    this.lsp.clearInstallError();
    this.pendingInstallServer.set(server);
  }

  async confirmInstall(server: LspRegistryServerStatus): Promise<void> {
    if (this.restrictedMode()) {
      return;
    }
    this.pendingInstallServer.set(null);
    await this.lsp.installRegistryServer(server.id, true, this.activeFilePath());
  }

  readonly rows = computed<readonly LspPopoverRow[]>(() => {
    const statuses = this.lsp.servers();
    const byKind = new Map<LspServerKind, LspServerStatus[]>();
    for (const s of statuses) {
      const list = byKind.get(s.kind) ?? [];
      list.push(s);
      byKind.set(s.kind, list);
    }
    const pyEnv = this.lsp.pythonEnvironment();
    const javaEnv = this.lsp.javaEnvironment();
    const restricted = this.restrictedMode();

    const buildRow = (
      spec: (typeof CORE_LSP_ROWS)[number],
      st: LspServerStatus | null,
      instanceIndex: number,
      instanceCount: number,
    ): LspPopoverRow => {
      let badgeLabel = 'Stopped';
      let badgeTone: LspPopoverRow['badgeTone'] = 'muted';

      if (!st) {
        badgeLabel = this.lsp.isDesktopLive() ? 'Not Found' : 'Stopped';
        badgeTone = this.lsp.isDesktopLive() ? 'warn' : 'muted';
      } else if (st.state === 'ready') {
        badgeLabel = 'Ready';
        badgeTone = 'ready';
      } else if (st.state === 'indexing') {
        const pct = st.progress?.percentage != null ? ` ${st.progress.percentage}%` : '';
        badgeLabel = `Indexing${pct}`;
        badgeTone = 'busy';
      } else if (st.state === 'starting') {
        badgeLabel = 'Starting';
        badgeTone = 'busy';
      } else if (
        st.state === 'error' &&
        (st.message?.toLowerCase().includes('not found') ||
          st.message?.toLowerCase().includes('not installed') ||
          !st.binaryPath)
      ) {
        badgeLabel = 'Not Found';
        badgeTone = 'warn';
      } else if (st.state === 'error') {
        badgeLabel = restricted ? 'Restricted Mode' : 'Stopped';
        badgeTone = 'warn';
      } else {
        badgeLabel =
          restricted && (spec.kind === 'java' || spec.kind === 'python')
            ? 'Restricted Mode'
            : 'Stopped';
        badgeTone = badgeLabel === 'Restricted Mode' ? 'warn' : 'muted';
      }

      let binaryOrEnv = st?.binaryPath ?? null;
      if (st?.workspaceRoot) {
        binaryOrEnv = binaryOrEnv
          ? `${binaryOrEnv} | Root: ${st.workspaceRoot}`
          : `Root: ${st.workspaceRoot}`;
      }
      if (spec.kind === 'python' && pyEnv?.selected?.pythonPath) {
        binaryOrEnv = binaryOrEnv
          ? `${binaryOrEnv} | Python: ${pyEnv.selected.pythonPath}`
          : `Python: ${pyEnv.selected.pythonPath}`;
      } else if (spec.kind === 'java' && javaEnv?.jdk?.javaHome) {
        const ver = javaEnv.jdk.majorVersion ? ` ${javaEnv.jdk.majorVersion}` : '';
        binaryOrEnv = binaryOrEnv
          ? `${binaryOrEnv} | JDK${ver}: ${javaEnv.jdk.javaHome}`
          : `JDK${ver}: ${javaEnv.jdk.javaHome}`;
      }

      const rootSegment = st?.workspaceRoot
        ? st.workspaceRoot.split(/[\\/]/).filter(Boolean).pop()
        : null;
      const label =
        instanceCount > 1 && rootSegment ? `${spec.label} (${rootSegment})` : spec.label;
      const key = `${spec.kind}::${st?.workspaceRoot ?? 'default'}::${instanceIndex}`;

      return {
        key,
        kind: spec.kind,
        label,
        status: st,
        badgeLabel,
        badgeTone,
        binaryOrEnv,
        installHint: st?.message && badgeLabel === 'Not Found' ? st.message : spec.defaultHint,
      };
    };

    const result: LspPopoverRow[] = [];
    const seenCoreKinds = new Set<LspServerKind>();
    for (const spec of CORE_LSP_ROWS) {
      seenCoreKinds.add(spec.kind);
      const instances = byKind.get(spec.kind) ?? [];
      if (instances.length > 0) {
        instances.forEach((st, idx) => {
          result.push(buildRow(spec, st, idx, instances.length));
        });
      } else if (spec.alwaysShow) {
        result.push(buildRow(spec, null, 0, 1));
      }
    }

    // Dynamically include all active/configured registry server kinds (Go, C/C++, C#, PHP, Ruby,
    // Kotlin, Swift, Bash, YAML, TOML, Dockerfile, Lua, Zig, Terraform, GraphQL, Protobuf) & Custom servers.
    const registryByKind = new Map(this.lsp.registryServers().map((r) => [r.serverKind, r]));
    for (const [kind, instances] of byKind.entries()) {
      if (seenCoreKinds.has(kind)) {
        continue;
      }
      const regEntry = registryByKind.get(kind);
      instances.forEach((st, idx) => {
        const dynamicSpec = {
          kind,
          label: st.name || regEntry?.displayName || st.serverId || kind,
          defaultHint: regEntry?.installHint ?? '',
          alwaysShow: false,
        };
        const row = buildRow(dynamicSpec, st, idx, instances.length);
        result.push({
          ...row,
          key: `${kind}::${st.serverId ?? ''}::${st.workspaceRoot ?? 'default'}::${idx}`,
        });
      });
    }
    return result;
  });

  onEscape(): void {
    if (this.open()) {
      this.closed.emit();
    }
  }

  async startServer(kind: LspServerKind, workspaceRoot?: string): Promise<void> {
    await this.lsp.restartServer(kind, workspaceRoot);
  }

  async restartServer(kind: LspServerKind, workspaceRoot?: string): Promise<void> {
    await this.lsp.restartServer(kind, workspaceRoot);
  }

  async copyHint(kind: LspServerKind, hint: string): Promise<void> {
    try {
      await navigator.clipboard?.writeText(hint);
    } catch {
      // Ignore clipboard unavailability in headless environments
    }
    this.copiedKind.set(kind);
    setTimeout(() => {
      if (this.copiedKind() === kind) {
        this.copiedKind.set(null);
      }
    }, 1500);
  }
}
