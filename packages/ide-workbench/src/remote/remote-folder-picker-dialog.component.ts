import {
  Component,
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
  DevContainerItem,
  RemoteConnectWorkspaceRequest,
  RemoteDirItem,
  RemoteRecentProjectItem,
  RemoteTargetSpecItem,
  SshHostItem,
  buildRemoteTrustUriPreview,
} from './remote.models';
import { RemoteSessionService } from './remote-session.service';

type PickerTargetTab = 'ssh' | 'devContainer' | 'wsl' | 'directStdio';

@Component({
  selector: 'dc-remote-folder-picker-dialog',
  imports: [DcIconComponent],
  template: `
    <dialog
      #dialogEl
      class="dc-rfp-dialog"
      aria-labelledby="dc-rfp-title"
      (cancel)="onNativeCancel($event)"
      (close)="onNativeClose()"
    >
      <header class="dc-rfp-header">
        <div class="dc-rfp-title-row">
          <dc-icon name="cloud" [size]="15" tone="accent" />
          <h2 id="dc-rfp-title">Open Folder on Host</h2>
        </div>
        <button
          type="button"
          class="dc-rfp-icon-btn"
          aria-label="Close Open Folder on Host dialog"
          (click)="requestClose()"
        >
          <dc-icon name="close" [size]="14" />
        </button>
      </header>

      <div class="dc-rfp-body">
        <nav class="dc-rfp-tabs" role="tablist" aria-label="Remote target type">
          <button
            type="button"
            role="tab"
            class="dc-rfp-tab"
            [class.active]="targetTab() === 'ssh'"
            [attr.aria-selected]="targetTab() === 'ssh'"
            (click)="setTargetTab('ssh')"
          >
            SSH Host
          </button>
          <button
            type="button"
            role="tab"
            class="dc-rfp-tab"
            [class.active]="targetTab() === 'devContainer'"
            [attr.aria-selected]="targetTab() === 'devContainer'"
            (click)="setTargetTab('devContainer')"
          >
            Dev Container
          </button>
          <button
            type="button"
            role="tab"
            class="dc-rfp-tab"
            [class.active]="targetTab() === 'wsl'"
            [attr.aria-selected]="targetTab() === 'wsl'"
            (click)="setTargetTab('wsl')"
          >
            WSL
          </button>
          <button
            type="button"
            role="tab"
            class="dc-rfp-tab"
            [class.active]="targetTab() === 'directStdio'"
            [attr.aria-selected]="targetTab() === 'directStdio'"
            (click)="setTargetTab('directStdio')"
          >
            Local dc-server
          </button>
        </nav>

        <div class="dc-rfp-form">
          @switch (targetTab()) {
            @case ('ssh') {
              <div class="dc-rfp-grid">
                <label class="dc-rfp-field">
                  <span>SSH Host Alias (~/.ssh/config)</span>
                  <input
                    type="text"
                    class="dc-rfp-input"
                    list="dc-rfp-ssh-hosts"
                    autofocus
                    placeholder="e.g. devbox"
                    [value]="sshHostAlias()"
                    (input)="onSshHostAliasInput($any($event.target).value)"
                  />
                  <datalist id="dc-rfp-ssh-hosts">
                    @for (h of sshHosts(); track h.id) {
                      <option [value]="h.alias">
                        {{ h.user }}&#64;{{ h.hostName }}:{{ h.port }}
                      </option>
                    }
                  </datalist>
                </label>
                <label class="dc-rfp-field">
                  <span>User (optional)</span>
                  <input
                    type="text"
                    class="dc-rfp-input"
                    placeholder="from ssh config"
                    [value]="sshUser()"
                    (input)="sshUser.set($any($event.target).value)"
                  />
                </label>
                <label class="dc-rfp-field">
                  <span>ProxyJump (optional)</span>
                  <input
                    type="text"
                    class="dc-rfp-input"
                    placeholder="bastion.internal"
                    [value]="sshProxyJump()"
                    (input)="sshProxyJump.set($any($event.target).value)"
                  />
                </label>
                <label class="dc-rfp-checkbox">
                  <input
                    type="checkbox"
                    [checked]="sshForwardAgent()"
                    (change)="sshForwardAgent.set($any($event.target).checked)"
                  />
                  <span>Forward SSH Agent (-A)</span>
                </label>
              </div>
            }
            @case ('devContainer') {
              <div class="dc-rfp-grid">
                <label class="dc-rfp-field">
                  <span>Dev Container Name</span>
                  <input
                    type="text"
                    class="dc-rfp-input"
                    autofocus
                    placeholder="e.g. node-workspace"
                    [value]="devContainerName()"
                    (input)="devContainerName.set($any($event.target).value)"
                  />
                </label>
                <label class="dc-rfp-field">
                  <span>Running Container ID / Name</span>
                  <input
                    type="text"
                    class="dc-rfp-input"
                    placeholder="docker container id or name"
                    [value]="devContainerId()"
                    (input)="devContainerId.set($any($event.target).value)"
                  />
                </label>
              </div>
              @if (devContainers().length > 0) {
                <div class="dc-rfp-chips">
                  @for (dc of devContainers(); track dc.id) {
                    <button type="button" class="dc-rfp-chip" (click)="selectDevContainer(dc)">
                      {{ dc.name }} ({{ dc.workspaceFolder }})
                    </button>
                  }
                </div>
              }
            }
            @case ('wsl') {
              @if (remoteSession.wslDistros().length === 0) {
                <p class="dc-rfp-empty">
                  No WSL distributions detected on this machine. WSL targets are available on
                  Windows with WSL installed.
                </p>
              } @else {
                <div class="dc-rfp-chips">
                  @for (d of remoteSession.wslDistros(); track d.name) {
                    <button
                      type="button"
                      class="dc-rfp-chip"
                      [class.active]="wslDistro() === d.name"
                      (click)="wslDistro.set(d.name)"
                    >
                      {{ d.name }} (WSL {{ d.wslVersion }} · {{ d.state }})
                    </button>
                  }
                </div>
              }
              <label class="dc-rfp-field">
                <span>WSL Distribution Name</span>
                <input
                  type="text"
                  class="dc-rfp-input"
                  autofocus
                  placeholder="Ubuntu-24.04"
                  [value]="wslDistro()"
                  (input)="wslDistro.set($any($event.target).value)"
                />
              </label>
            }
            @case ('directStdio') {
              <div class="dc-rfp-grid">
                <label class="dc-rfp-field">
                  <span>Label</span>
                  <input
                    type="text"
                    class="dc-rfp-input"
                    autofocus
                    placeholder="local-server"
                    [value]="directLabel()"
                    (input)="directLabel.set($any($event.target).value)"
                  />
                </label>
                <label class="dc-rfp-field">
                  <span>dc-server Binary (optional override)</span>
                  <input
                    type="text"
                    class="dc-rfp-input"
                    placeholder="auto-detected"
                    [value]="directServerBinary()"
                    (input)="directServerBinary.set($any($event.target).value)"
                  />
                </label>
              </div>
            }
          }

          <div class="dc-rfp-path-row">
            <label class="dc-rfp-field dc-rfp-grow">
              <span>Remote Workspace Path</span>
              <input
                type="text"
                class="dc-rfp-input"
                placeholder="/workspaces/project"
                [value]="remotePath()"
                (input)="remotePath.set($any($event.target).value)"
              />
            </label>
            <button
              type="button"
              class="dc-rfp-btn"
              [disabled]="browsing()"
              (click)="browseCurrentPath()"
            >
              {{ browsing() ? 'Browsing...' : 'Browse Host' }}
            </button>
          </div>

          <div class="dc-rfp-trust-box">
            <dc-icon name="shield" [size]="13" tone="accent" />
            <span class="dc-rfp-trust-uri"
              >Trust scope: <code>{{ trustUriPreview() }}</code></span
            >
          </div>

          @if (browseEntries().length > 0) {
            <div class="dc-rfp-browser" aria-label="Remote host directories">
              <div class="dc-rfp-browser-head">
                <span>Directories on host</span>
                <button type="button" class="dc-rfp-link-btn" (click)="navigateUp()">
                  Parent (..)
                </button>
              </div>
              <ul class="dc-rfp-dir-list">
                @for (entry of browseEntries(); track entry.path) {
                  @if (entry.isDir) {
                    <li>
                      <button type="button" class="dc-rfp-dir-item" (click)="enterDirectory(entry)">
                        <dc-icon name="folder" [size]="13" />
                        <span>{{ entry.name }}</span>
                      </button>
                    </li>
                  }
                }
              </ul>
            </div>
          }

          @if (errorMessage(); as err) {
            <div class="dc-rfp-error" role="alert">
              <dc-icon name="shield-alert" [size]="13" tone="warning" />
              <span>{{ err }}</span>
            </div>
          }
        </div>

        <section class="dc-rfp-recent" aria-label="Recent Remote Projects">
          <h3>Recent Remote Projects</h3>
          @if (remoteSession.recentProjects().length === 0) {
            <p class="dc-rfp-empty">No recent remote projects yet.</p>
          } @else {
            <ul class="dc-rfp-recent-list">
              @for (item of remoteSession.recentProjects(); track item.id) {
                <li class="dc-rfp-recent-row">
                  <button type="button" class="dc-rfp-recent-open" (click)="openRecent(item)">
                    <strong>{{ item.name }}</strong>
                    <span>{{ item.label }} · {{ item.remotePath }}</span>
                  </button>
                  <button
                    type="button"
                    class="dc-rfp-icon-btn"
                    aria-label="Remove recent remote project"
                    (click)="remoteSession.removeRecentProject(item.id)"
                  >
                    <dc-icon name="close" [size]="12" />
                  </button>
                </li>
              }
            </ul>
          }
        </section>
      </div>

      <footer class="dc-rfp-footer">
        <button type="button" class="dc-rfp-btn" (click)="requestClose()">Cancel</button>
        <button
          type="button"
          class="dc-rfp-btn-primary"
          [disabled]="!canConnect() || remoteSession.connecting()"
          (click)="submitConnect()"
        >
          {{ remoteSession.connecting() ? 'Connecting...' : 'Open Remote Workspace' }}
        </button>
      </footer>
    </dialog>
  `,
  styles: `
    .dc-rfp-dialog {
      width: min(680px, calc(100vw - 32px));
      max-height: calc(100vh - 48px);
      padding: 0;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-md);
      background: var(--dc-bg-elevated);
      color: var(--dc-text);
      box-shadow: var(--dc-shadow-popover);
      overflow: hidden;
    }
    .dc-rfp-dialog[open] {
      display: flex;
      flex-direction: column;
    }
    .dc-rfp-dialog:modal {
      overscroll-behavior: contain;
    }
    .dc-rfp-dialog::backdrop {
      background: var(--dc-backdrop);
      overflow: hidden;
      overscroll-behavior: contain;
    }
    .dc-rfp-header,
    .dc-rfp-footer {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding: 10px 14px;
      border-bottom: 1px solid var(--dc-border-subtle);
    }
    .dc-rfp-footer {
      border-bottom: 0;
      border-top: 1px solid var(--dc-border-subtle);
      justify-content: flex-end;
    }
    .dc-rfp-title-row {
      display: flex;
      align-items: center;
      gap: 8px;
    }
    .dc-rfp-title-row h2 {
      margin: 0;
      font-size: 13px;
      font-weight: 600;
    }
    .dc-rfp-body {
      padding: 12px 14px;
      overflow-y: auto;
      display: flex;
      flex-direction: column;
      gap: 12px;
    }
    .dc-rfp-tabs {
      display: flex;
      gap: 4px;
      border-bottom: 1px solid var(--dc-border-subtle);
      padding-bottom: 6px;
    }
    .dc-rfp-tab,
    .dc-rfp-btn,
    .dc-rfp-btn-primary,
    .dc-rfp-chip,
    .dc-rfp-icon-btn,
    .dc-rfp-link-btn {
      font: inherit;
      font-size: 12px;
      border-radius: var(--dc-radius-sm);
      cursor: pointer;
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      padding: 4px 10px;
    }
    .dc-rfp-tab.active,
    .dc-rfp-chip.active {
      border-color: var(--dc-accent);
      background: var(--dc-bg-active);
      color: var(--dc-text);
    }
    .dc-rfp-btn-primary {
      background: var(--dc-accent);
      border-color: var(--dc-accent);
      color: var(--dc-accent-fg);
    }
    .dc-rfp-btn-primary:disabled,
    .dc-rfp-btn:disabled {
      opacity: 0.5;
      cursor: not-allowed;
    }
    .dc-rfp-icon-btn {
      padding: 4px;
      border-color: transparent;
      background: transparent;
      display: inline-flex;
      align-items: center;
    }
    .dc-rfp-form {
      display: flex;
      flex-direction: column;
      gap: 10px;
    }
    .dc-rfp-grid {
      display: grid;
      grid-template-columns: repeat(auto-fit, minmax(180px, 1fr));
      gap: 8px;
    }
    .dc-rfp-field {
      display: flex;
      flex-direction: column;
      gap: 4px;
      font-size: 11px;
      color: var(--dc-text-muted);
    }
    .dc-rfp-checkbox {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      font-size: 12px;
      color: var(--dc-text);
      grid-column: 1 / -1;
      cursor: pointer;
    }
    .dc-rfp-grow {
      flex: 1;
    }
    .dc-rfp-input {
      font: inherit;
      font-size: 12px;
      padding: 5px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-control);
      color: var(--dc-text);
    }
    .dc-rfp-path-row {
      display: flex;
      align-items: flex-end;
      gap: 8px;
    }
    .dc-rfp-trust-box {
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 6px 8px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
      border: 1px solid var(--dc-border-subtle);
      font-size: 11px;
      color: var(--dc-text-muted);
    }
    .dc-rfp-trust-uri code {
      color: var(--dc-text);
      font-family: var(--dc-font-mono);
    }
    .dc-rfp-chips {
      display: flex;
      flex-wrap: wrap;
      gap: 6px;
    }
    .dc-rfp-browser {
      border: 1px solid var(--dc-border-subtle);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
      max-height: 150px;
      overflow-y: auto;
    }
    .dc-rfp-browser-head {
      display: flex;
      justify-content: space-between;
      align-items: center;
      padding: 4px 8px;
      font-size: 11px;
      color: var(--dc-text-muted);
      border-bottom: 1px solid var(--dc-border-subtle);
    }
    .dc-rfp-dir-list,
    .dc-rfp-recent-list {
      list-style: none;
      margin: 0;
      padding: 4px;
      display: flex;
      flex-direction: column;
      gap: 2px;
    }
    .dc-rfp-dir-item,
    .dc-rfp-recent-open {
      width: 100%;
      text-align: left;
      background: transparent;
      border: 0;
      color: var(--dc-text);
      padding: 4px 6px;
      border-radius: var(--dc-radius-sm);
      cursor: pointer;
      display: flex;
      align-items: center;
      gap: 6px;
      font: inherit;
      font-size: 12px;
    }
    .dc-rfp-dir-item:hover,
    .dc-rfp-recent-open:hover {
      background: var(--dc-bg-hover);
    }
    .dc-rfp-recent h3 {
      margin: 0 0 6px;
      font-size: 12px;
      font-weight: 600;
      color: var(--dc-text-muted);
    }
    .dc-rfp-recent-row {
      display: flex;
      align-items: center;
      gap: 4px;
    }
    .dc-rfp-recent-open {
      flex-direction: column;
      align-items: flex-start;
      gap: 1px;
    }
    .dc-rfp-recent-open span,
    .dc-rfp-empty {
      font-size: 11px;
      color: var(--dc-text-muted);
      margin: 0;
    }
    .dc-rfp-error {
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 6px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-warning);
      background: var(--dc-bg-surface);
      font-size: 12px;
      color: var(--dc-text);
    }
  `,
})
export class RemoteFolderPickerDialogComponent {
  readonly remoteSession = inject(RemoteSessionService);

  readonly open = input<boolean>(false);
  readonly sshHosts = input<readonly SshHostItem[]>([]);
  readonly devContainers = input<readonly DevContainerItem[]>([]);
  readonly initialTarget = input<RemoteTargetSpecItem | null>(null);
  readonly localWorkspaceRoot = input<string | null>(null);

  readonly connectRequested = output<RemoteConnectWorkspaceRequest>();
  readonly closed = output<void>();

  private readonly dialogRef = viewChild<ElementRef<HTMLDialogElement>>('dialogEl');

  readonly targetTab = signal<PickerTargetTab>('ssh');
  readonly sshHostAlias = signal<string>('');
  readonly sshHostName = signal<string | null>(null);
  readonly sshUser = signal<string>('');
  readonly sshPort = signal<number | null>(null);
  readonly sshIdentityFile = signal<string | null>(null);
  readonly sshProxyJump = signal<string>('');
  readonly sshForwardAgent = signal<boolean>(false);
  readonly sshConfigFile = signal<string | null>(null);
  readonly sshRemoteServerPath = signal<string | null>(null);
  readonly devContainerName = signal<string>('');
  readonly devContainerId = signal<string>('');
  readonly devContainerConfigPath = signal<string | null>(null);
  readonly devContainerLocalWorkspaceRoot = signal<string | null>(null);
  readonly devContainerImage = signal<string | null>(null);
  readonly devContainerRemoteUser = signal<string | null>(null);
  readonly devContainerRemoteServerPath = signal<string | null>(null);
  readonly wslDistro = signal<string>('');
  readonly wslUser = signal<string | null>(null);
  readonly wslRemoteServerPath = signal<string | null>(null);
  readonly directLabel = signal<string>('local-server');
  readonly directServerBinary = signal<string>('');
  readonly remotePath = signal<string>('/');

  readonly browsing = signal<boolean>(false);
  readonly browseEntries = signal<readonly RemoteDirItem[]>([]);
  readonly localError = signal<string | null>(null);

  readonly errorMessage = computed<string | null>(
    () => this.localError() ?? this.remoteSession.lastError(),
  );

  readonly currentTarget = computed<RemoteTargetSpecItem>(() => {
    switch (this.targetTab()) {
      case 'ssh':
        return {
          kind: 'ssh',
          hostAlias: this.sshHostAlias().trim() || 'host',
          hostName: this.sshHostName()?.trim() || null,
          user: this.sshUser().trim() || null,
          port: this.sshPort(),
          identityFile: this.sshIdentityFile()?.trim() || null,
          proxyJump: this.sshProxyJump().trim() || null,
          forwardAgent: this.sshForwardAgent(),
          sshConfigFile: this.sshConfigFile()?.trim() || null,
          remoteServerPath: this.sshRemoteServerPath()?.trim() || null,
        };
      case 'devContainer':
        return {
          kind: 'devContainer',
          name: this.devContainerName().trim() || 'devcontainer',
          containerId: this.devContainerId().trim() || null,
          configPath: this.devContainerConfigPath(),
          localWorkspaceRoot: this.devContainerLocalWorkspaceRoot(),
          image: this.devContainerImage(),
          remoteUser: this.devContainerRemoteUser(),
          remoteServerPath: this.devContainerRemoteServerPath(),
        };
      case 'wsl':
        return {
          kind: 'wsl',
          distro: this.wslDistro().trim() || 'Ubuntu',
          user: this.wslUser(),
          remoteServerPath: this.wslRemoteServerPath(),
        };
      case 'directStdio':
        return {
          kind: 'directStdio',
          label: this.directLabel().trim() || 'local-server',
          serverBinary: this.directServerBinary().trim() || null,
          extraArgs: [],
        };
    }
  });

  readonly trustUriPreview = computed<string>(() =>
    buildRemoteTrustUriPreview(this.currentTarget(), this.remotePath() || '/'),
  );

  readonly canConnect = computed<boolean>(() => {
    const path = this.remotePath().trim();
    if (!path) {
      return false;
    }
    switch (this.targetTab()) {
      case 'ssh':
        return this.sshHostAlias().trim().length > 0;
      case 'devContainer':
        return this.devContainerName().trim().length > 0;
      case 'wsl':
        return this.wslDistro().trim().length > 0;
      case 'directStdio':
        return true;
    }
  });

  constructor() {
    effect(() => {
      const dialog = this.dialogRef()?.nativeElement;
      if (!dialog) {
        return;
      }
      if (this.open()) {
        this.applyInitialTarget(
          this.initialTarget() ?? this.remoteSession.folderPickerInitialTarget(),
          this.remoteSession.folderPickerInitialPath(),
        );
        if (!dialog.open) {
          dialog.returnValue = '';
          if (typeof dialog.showModal === 'function') {
            dialog.showModal();
          } else {
            dialog.setAttribute('open', '');
          }
        }
      } else if (dialog.open) {
        dialog.close();
      }
    });
  }

  setTargetTab(tab: PickerTargetTab): void {
    this.targetTab.set(tab);
    this.browseEntries.set([]);
    this.localError.set(null);
  }

  onSshHostAliasInput(value: string): void {
    this.sshHostAlias.set(value);
    const trimmed = value.trim();
    const matched = this.sshHosts().find((h) => h.alias === trimmed);
    if (matched) {
      this.sshHostName.set(matched.hostName || null);
      this.sshUser.set(matched.user || '');
      this.sshPort.set(matched.port || null);
      this.sshIdentityFile.set(matched.identityFile || null);
      this.sshProxyJump.set(matched.proxyJump ?? '');
      this.sshForwardAgent.set(matched.authMethod === 'ssh-agent');
      this.sshConfigFile.set(null);
      this.sshRemoteServerPath.set(null);
    } else {
      this.sshHostName.set(null);
      this.sshPort.set(null);
      this.sshIdentityFile.set(null);
      this.sshConfigFile.set(null);
      this.sshRemoteServerPath.set(null);
      this.sshForwardAgent.set(false);
    }
  }

  selectDevContainer(dc: DevContainerItem): void {
    this.devContainerName.set(dc.name);
    this.devContainerId.set('');
    this.devContainerConfigPath.set(dc.configPath || null);
    this.devContainerImage.set(dc.sourceKind === 'image' ? dc.imageOrService || null : null);
    this.devContainerRemoteUser.set(null);
    this.devContainerRemoteServerPath.set(null);
    const localRoot = this.localWorkspaceRoot()?.trim() || null;
    this.devContainerLocalWorkspaceRoot.set(localRoot && localRoot !== '.' ? localRoot : null);
    if (dc.workspaceFolder) {
      this.remotePath.set(dc.workspaceFolder);
    }
  }

  async browseCurrentPath(): Promise<void> {
    this.localError.set(null);
    this.browsing.set(true);
    try {
      const entries = await this.remoteSession.browseHostDirs(
        this.currentTarget(),
        this.remotePath().trim() || '/',
      );
      this.browseEntries.set(entries);
    } catch (err) {
      this.localError.set(err instanceof Error ? err.message : String(err));
    } finally {
      this.browsing.set(false);
    }
  }

  enterDirectory(entry: RemoteDirItem): void {
    this.remotePath.set(entry.path);
    void this.browseCurrentPath();
  }

  navigateUp(): void {
    const cur = this.remotePath().trim().replace(/\/+$/, '');
    const idx = cur.lastIndexOf('/');
    this.remotePath.set(idx > 0 ? cur.slice(0, idx) : '/');
    void this.browseCurrentPath();
  }

  openRecent(item: RemoteRecentProjectItem): void {
    this.localError.set(null);
    this.connectRequested.emit({
      target: item.target,
      remotePath: item.remotePath,
      autoBootstrap: true,
      allowVersionUpgrade: true,
      autoForwardPorts: true,
    });
  }

  submitConnect(): void {
    if (!this.canConnect()) {
      return;
    }
    this.localError.set(null);
    this.connectRequested.emit({
      target: this.currentTarget(),
      remotePath: this.remotePath().trim(),
      autoBootstrap: true,
      allowVersionUpgrade: true,
      autoForwardPorts: true,
    });
  }

  requestClose(): void {
    const dialog = this.dialogRef()?.nativeElement;
    if (dialog?.open) {
      dialog.close('cancel');
    } else {
      this.closed.emit();
    }
  }

  onNativeCancel(event: Event): void {
    event.preventDefault();
    this.requestClose();
  }

  onNativeClose(): void {
    const dialog = this.dialogRef()?.nativeElement;
    if (dialog) {
      dialog.returnValue = '';
    }
    this.closed.emit();
  }

  private applyInitialTarget(
    target: RemoteTargetSpecItem | null,
    initialPath: string | null = null,
  ): void {
    if (initialPath && initialPath.trim()) {
      this.remotePath.set(initialPath.trim());
    }
    if (!target) {
      if (!this.sshHostAlias() && this.sshHosts().length > 0) {
        this.sshHostAlias.set(this.sshHosts()[0]?.alias ?? '');
      }
      if (!this.wslDistro() && this.remoteSession.wslDistros().length > 0) {
        this.wslDistro.set(this.remoteSession.wslDistros()[0]?.name ?? '');
      }
      return;
    }
    this.targetTab.set(target.kind);
    switch (target.kind) {
      case 'ssh':
        this.sshHostAlias.set(target.hostAlias);
        this.sshHostName.set(target.hostName ?? null);
        this.sshUser.set(target.user ?? '');
        this.sshPort.set(target.port ?? null);
        this.sshIdentityFile.set(target.identityFile ?? null);
        this.sshProxyJump.set(target.proxyJump ?? '');
        this.sshForwardAgent.set(Boolean(target.forwardAgent));
        this.sshConfigFile.set(target.sshConfigFile ?? null);
        this.sshRemoteServerPath.set(target.remoteServerPath ?? null);
        break;
      case 'devContainer':
        this.devContainerName.set(target.name);
        this.devContainerId.set(target.containerId ?? '');
        this.devContainerConfigPath.set(target.configPath ?? null);
        this.devContainerLocalWorkspaceRoot.set(target.localWorkspaceRoot ?? null);
        this.devContainerImage.set(target.image ?? null);
        this.devContainerRemoteUser.set(target.remoteUser ?? null);
        this.devContainerRemoteServerPath.set(target.remoteServerPath ?? null);
        break;
      case 'wsl':
        this.wslDistro.set(target.distro);
        this.wslUser.set(target.user ?? null);
        this.wslRemoteServerPath.set(target.remoteServerPath ?? null);
        break;
      case 'directStdio':
        this.directLabel.set(target.label ?? 'local-server');
        this.directServerBinary.set(target.serverBinary ?? '');
        break;
    }
  }
}
