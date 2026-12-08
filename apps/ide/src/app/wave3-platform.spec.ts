import { TestBed } from '@angular/core/testing';
import {
  CollabService,
  CopyPathDialogComponent,
  CreateGistDialogComponent,
  LocalHistoryLabelDialogComponent,
  SecurityCenterService,
  SecurityDiagnosticsPanelComponent,
  buildCopyReferenceOptions,
  redactSecretsInText,
} from '@dev-commander/ide-workbench';
import {
  classifyTerminalCommandRisk,
  synthesizeTerminalCommand,
} from '@dev-commander/shell-console';
import { EditorSvgPreviewComponent, sanitizeSvgSource } from '@dev-commander/super-editor';
import {
  CommandHistoryService,
  ContextMenuComponent,
  ContextMenuService,
  ICON_REGISTRY,
} from '@dev-commander/ui-kit';
import { App } from './app';

describe('Wave-3 Platform Integration (Prompts 034 - 045)', () => {
  beforeAll(() => {
    if (typeof globalThis.ResizeObserver === 'undefined') {
      class ResizeObserverStub {
        observe(): void {
          /* jsdom stub */
        }
        unobserve(): void {
          /* jsdom stub */
        }
        disconnect(): void {
          /* jsdom stub */
        }
      }
      globalThis.ResizeObserver = ResizeObserverStub as unknown as typeof ResizeObserver;
    }
  });

  beforeEach(() => {
    TestBed.configureTestingModule({
      imports: [
        App,
        ContextMenuComponent,
        CopyPathDialogComponent,
        CreateGistDialogComponent,
        LocalHistoryLabelDialogComponent,
        SecurityDiagnosticsPanelComponent,
        EditorSvgPreviewComponent,
      ],
    });
  });

  it('registers all Wave-3 SVG icons and supports cascading context submenus + Command History (Prompt 034)', () => {
    expect(Object.keys(ICON_REGISTRY).length).toBeGreaterThanOrEqual(136);
    expect(ICON_REGISTRY.shield).toBeTruthy();
    expect(ICON_REGISTRY.flame).toBeTruthy();
    expect(ICON_REGISTRY.bot).toBeTruthy();
    expect(ICON_REGISTRY.store).toBeTruthy();
    expect(ICON_REGISTRY.network).toBeTruthy();

    const menuService = TestBed.inject(ContextMenuService);
    const fixture = TestBed.createComponent(ContextMenuComponent);
    let subInvoked = false;
    const rootMenuItem = {
      id: 'open-in',
      label: 'Open In',
      children: [
        {
          id: 'open-in-term',
          label: 'External Terminal',
          action: () => {
            subInvoked = true;
          },
        },
      ],
    };
    menuService.openAt(80, 80, [rootMenuItem], 'Editor Tab Actions');
    fixture.detectChanges();
    expect(fixture.nativeElement.textContent).toContain('Open In');
    fixture.componentInstance.openSubmenuFor(0, 0, rootMenuItem, null);
    fixture.detectChanges();
    expect(fixture.nativeElement.textContent).toContain('External Terminal');

    const subBtn = Array.from(
      fixture.nativeElement.querySelectorAll('button') as NodeListOf<HTMLButtonElement>,
    ).find((b) => b.textContent?.includes('External Terminal'));
    subBtn?.click();
    expect(subInvoked).toBe(true);

    const history = TestBed.inject(CommandHistoryService);
    history.clear();
    let runCount = 0;
    history.record(
      {
        id: 'custom.wave3.test',
        title: 'Run Wave-3 Diagnostics',
        detail: 'Tools > Security',
        kind: 'action',
      },
      () => {
        runCount += 1;
      },
    );
    expect(history.lastEntry()?.id).toBe('custom.wave3.test');
    expect(history.repeatLastCommand()).toBe(true);
    expect(runCount).toBe(1);
  });

  it('builds 6 Copy Path/Reference formats and enforces Secret-default Gist + Local History Label dialogs (Prompt 034)', () => {
    const opts = buildCopyReferenceOptions({
      filePath: '/workspace/dev-commander/apps/ide/src/app/app.ts',
      workspaceRoot: '/workspace/dev-commander',
      repoRoot: '/workspace/dev-commander',
      line: 42,
      column: 7,
      remoteRepoUrl: 'https://github.com/krocon/dev-commander.git',
      branchOrCommit: 'main',
    });
    expect(opts.length).toBe(6);
    expect(opts[4].value).toBe('apps/ide/src/app/app.ts:42:7');
    expect(opts[5].value).toBe(
      'https://github.com/krocon/dev-commander/blob/main/apps/ide/src/app/app.ts#L42',
    );

    const copyFixture = TestBed.createComponent(CopyPathDialogComponent);
    copyFixture.componentRef.setInput('open', true);
    copyFixture.detectChanges();
    expect(copyFixture.nativeElement.textContent).toContain('Copy Path/Reference');

    const gistFixture = TestBed.createComponent(CreateGistDialogComponent);
    gistFixture.componentRef.setInput('open', true);
    gistFixture.componentRef.setInput('initialFileName', 'app.ts');
    gistFixture.componentRef.setInput('initialContent', 'const ok = true;');
    gistFixture.detectChanges();
    expect(gistFixture.componentInstance.visibility()).toBe('secret');
    expect(gistFixture.nativeElement.textContent).toContain('Secret (Default)');

    const labelFixture = TestBed.createComponent(LocalHistoryLabelDialogComponent);
    labelFixture.componentRef.setInput('open', true);
    labelFixture.componentRef.setInput(
      'filePath',
      '/workspace/dev-commander/apps/ide/src/app/app.ts',
    );
    labelFixture.detectChanges();
    expect(labelFixture.nativeElement.textContent).toContain('Put Local History Label');
  });

  it('enforces Workspace Trust capability gates, secret redaction, and Security panel shell (Prompts 035 - 036)', () => {
    const sec = TestBed.inject(SecurityCenterService);
    expect(sec.workspaceTrusted()).toBe(true);
    expect(sec.isCapabilityAllowed('tasks')).toBe(true);

    sec.enterRestrictedMode();
    expect(sec.restrictedMode()).toBe(true);
    expect(sec.isCapabilityAllowed('tasks')).toBe(false);
    expect(sec.isCapabilityAllowed('mcpServers')).toBe(false);
    expect(sec.isCapabilityAllowed('aiShell')).toBe(false);

    sec.trustCurrentFolder();
    expect(sec.workspaceTrusted()).toBe(true);

    const fakeAws = ['AKIA', 'IOSFODNN7EXAMPLE'].join('');
    const redacted = redactSecretsInText(
      `token=${fakeAws} Authorization: Bearer supersecrettoken123`,
    );
    expect(redacted).not.toContain(fakeAws);
    expect(redacted).toContain('[REDACTED]');

    const fixture = TestBed.createComponent(SecurityDiagnosticsPanelComponent);
    fixture.detectChanges();
    expect(fixture.nativeElement.textContent).toContain('Security');
    expect(
      fixture.nativeElement.querySelector('section[aria-label="Security and Diagnostics"]'),
    ).toBeTruthy();
  });

  it('classifies terminal command risk, sanitizes unsafe SVG, and applies .dccollabignore exclusions (Prompts 038, 039, 044)', () => {
    expect(classifyTerminalCommandRisk('rm -rf /tmp/build')).toBe('destructive');
    expect(classifyTerminalCommandRisk('git status')).toBe('readOnly');
    const suggestion = synthesizeTerminalCommand(
      'find large files',
      'zsh',
      '/workspace/dev-commander',
    );
    expect(suggestion.command.length).toBeGreaterThan(0);

    const unsafeSvg =
      '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><script>alert(1)</script><circle cx="12" cy="12" r="8" onclick="evil()"/></svg>';
    const cleanSvg = sanitizeSvgSource(unsafeSvg);
    expect(cleanSvg).not.toContain('<script');
    expect(cleanSvg).not.toContain('onclick');

    const svgFixture = TestBed.createComponent(EditorSvgPreviewComponent);
    svgFixture.componentRef.setInput('source', unsafeSvg);
    svgFixture.detectChanges();
    expect(svgFixture.componentInstance.sanitizedMarkup()).not.toContain('<script');

    const collab = TestBed.inject(CollabService);
    expect(collab.isFileExcluded('.env')).toBe(true);
    expect(collab.isFileExcluded('certs/prod.pem')).toBe(true);
    expect(collab.isFileExcluded('apps/ide/src/app/app.ts')).toBe(false);
  });

  it('wires all Wave-3 tool windows, status pills, tab actions, and Workspace Trust sync inside App shell (Prompt 045)', () => {
    const fixture = TestBed.createComponent(App);
    const app = fixture.componentInstance;
    fixture.detectChanges();

    // Sync Workspace Trust from Security Center -> AI Agent & Remote Services
    app.securityService.enterRestrictedMode();
    fixture.detectChanges();
    expect(app.aiAgentService.workspaceTrusted()).toBe(false);
    expect(app.remoteService.workspaceTrusted()).toBe(false);

    app.securityService.trustCurrentFolder();
    fixture.detectChanges();
    expect(app.aiAgentService.workspaceTrusted()).toBe(true);

    // Prompt 034 tab actions open modals cleanly
    app.onEditorTabAction({
      action: 'copyPathReference',
      bufferId: 'buf-1',
      title: 'app.ts',
      path: '/workspace/dev-commander/apps/ide/src/app/app.ts',
      line: 12,
      column: 3,
    });
    expect(app.copyPathDialogOpen()).toBe(true);

    app.onEditorTabAction({
      action: 'createGist',
      bufferId: 'buf-1',
      title: 'app.ts',
      path: '/workspace/dev-commander/apps/ide/src/app/app.ts',
    });
    expect(app.createGistDialogOpen()).toBe(true);

    app.onEditorTabAction({
      action: 'localHistoryPutLabel',
      bufferId: 'buf-1',
      title: 'app.ts',
      path: '/workspace/dev-commander/apps/ide/src/app/app.ts',
    });
    expect(app.historyLabelDialogOpen()).toBe(true);

    // Status bar stays honest by default (no fabricated CPU/RAM or Indexed numbers)
    const initialStatusBarText =
      fixture.nativeElement.querySelector('.status-bar')?.textContent ?? '';
    expect(initialStatusBarText).toContain('Trusted');
    expect(initialStatusBarText).not.toContain('CPU');
    expect(initialStatusBarText).not.toContain('Indexed');

    // Once real backend telemetry & index status arrive, status bar exposes them
    app.securityService.hasLiveTelemetry.set(true);
    app.codeAnalysisService.hasLiveIndex.set(true);
    fixture.detectChanges();
    const liveStatusBarText = fixture.nativeElement.querySelector('.status-bar')?.textContent ?? '';
    expect(liveStatusBarText).toContain('CPU');
    expect(liveStatusBarText).toContain('Indexed');
  });
});
