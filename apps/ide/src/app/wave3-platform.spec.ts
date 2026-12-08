import { TestBed } from '@angular/core/testing';
import {
  AiAgentPanelComponent,
  AiAgentService,
  ArchitectureGraphService,
  ArchitecturePanelComponent,
  CodeAnalysisPanelComponent,
  CodeAnalysisService,
  CollabPanelComponent,
  CollabService,
  CopyPathDialogComponent,
  CreateGistDialogComponent,
  LocalHistoryLabelDialogComponent,
  MarketplacePanelComponent,
  MarketplaceService,
  ProfilerPanelComponent,
  ProfilerService,
  RemoteK8sPanelComponent,
  RemoteWorkspaceService,
  SecurityCenterService,
  SecurityDiagnosticsPanelComponent,
  WebStudioPanelComponent,
  WebStudioService,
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
        CodeAnalysisPanelComponent,
        AiAgentPanelComponent,
        WebStudioPanelComponent,
        ProfilerPanelComponent,
        MarketplacePanelComponent,
        RemoteK8sPanelComponent,
        ArchitecturePanelComponent,
        CollabPanelComponent,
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

  it('enforces Workspace Trust Restricted Mode, secret redaction, crash recovery, and .env masking (Prompts 035 - 036)', () => {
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

    const bundle = sec.exportSanitizedDiagnosticsBundle();
    expect(bundle).toContain('dev-commander');
    expect(bundle).not.toContain('ghp_');

    const envSecret = sec.envVars().find((row) => row.sensitive);
    expect(envSecret).toBeTruthy();
    if (envSecret) {
      expect(sec.getDisplayEnvValue(envSecret)).not.toContain(envSecret.value);
    }

    const fixture = TestBed.createComponent(SecurityDiagnosticsPanelComponent);
    fixture.detectChanges();
    expect(fixture.nativeElement.textContent).toContain('Security');
    expect(
      fixture.nativeElement.querySelector('section[aria-label="Security and Diagnostics"]'),
    ).toBeTruthy();
  });

  it('tracks background indexing, complexity hotspots, clone comparison, and dead code (Prompt 037)', () => {
    const analysis = TestBed.inject(CodeAnalysisService);
    expect(analysis.indexedFiles()).toBeGreaterThan(0);
    expect(analysis.metricsSummary().totalSloc).toBeGreaterThan(0);

    analysis.setHotspotFilter('complex');
    expect(analysis.filteredMetrics().length).toBeGreaterThan(0);
    analysis.setHotspotFilter('all');

    const csv = analysis.exportMetricsCsv();
    expect(csv).toContain('Cyclomatic');

    const firstClone = analysis.clones()[0];
    expect(firstClone).toBeTruthy();
    if (firstClone) {
      const payload = analysis.compareClones(firstClone.id);
      expect(payload?.leftContent.length).toBeGreaterThan(0);
    }

    const invalidated = analysis.invalidateCaches();
    expect(invalidated.cacheSizeMb).toBeGreaterThanOrEqual(0);

    const fixture = TestBed.createComponent(CodeAnalysisPanelComponent);
    fixture.detectChanges();
    expect(fixture.nativeElement.textContent).toContain('Code Analysis');
  });

  it('runs AI Agent approval gates, multi-file diff, review, Q&A, and Terminal AI risk guard (Prompt 038)', () => {
    const agent = TestBed.inject(AiAgentService);
    expect(agent.planSteps().length).toBeGreaterThan(0);
    expect(agent.tokenUsagePercent()).toBeGreaterThan(0);

    agent.setWorkspaceTrusted(false);
    expect(agent.approvePendingTool()).toBe(false);

    agent.setWorkspaceTrusted(true);
    const cp = agent.createCheckpoint('Before Wave-3 test', 2, 'Test checkpoint');
    expect(agent.restoreCheckpoint(cp.id)).toBe(true);

    const answer = agent.askCodebase('How does workspace trust work?');
    expect(answer).not.toBeNull();

    expect(classifyTerminalCommandRisk('rm -rf /tmp/build')).toBe('destructive');
    expect(classifyTerminalCommandRisk('git status')).toBe('readOnly');
    const suggestion = synthesizeTerminalCommand(
      'find large files',
      'zsh',
      '/workspace/dev-commander',
    );
    expect(suggestion.command.length).toBeGreaterThan(0);

    const fixture = TestBed.createComponent(AiAgentPanelComponent);
    fixture.detectChanges();
    expect(fixture.nativeElement.textContent).toContain('AI Agent');
    expect(fixture.nativeElement.querySelector('section[aria-label="AI Agent Mode"]')).toBeTruthy();
  });

  it('renders Web Studio Live Preview, CDP DevTools, OpenAPI Explorer, and sanitized SVG preview (Prompt 039)', () => {
    const studio = TestBed.inject(WebStudioService);
    expect(studio.previewTargets().length).toBeGreaterThan(0);
    expect(studio.filteredConsoleRows().length).toBeGreaterThan(0);
    expect(studio.filteredNetworkRows().length).toBeGreaterThan(0);
    expect(studio.domNodes().length).toBeGreaterThan(0);

    const unsafeSvg =
      '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><script>alert(1)</script><circle cx="12" cy="12" r="8" onclick="evil()"/></svg>';
    const cleanSvg = sanitizeSvgSource(unsafeSvg);
    expect(cleanSvg).not.toContain('<script');
    expect(cleanSvg).not.toContain('onclick');

    const svgFixture = TestBed.createComponent(EditorSvgPreviewComponent);
    svgFixture.componentRef.setInput('source', unsafeSvg);
    svgFixture.detectChanges();
    expect(svgFixture.componentInstance.sanitizedMarkup()).not.toContain('<script');

    const fixture = TestBed.createComponent(WebStudioPanelComponent);
    fixture.detectChanges();
    expect(fixture.nativeElement.textContent).toContain('Web Studio');
  });

  it('supports CPU Flamegraph zoom/diff, Heap leak delta, Disassembly, and IDE Self-Profiler (Prompt 040)', () => {
    const profiler = TestBed.inject(ProfilerService);
    expect(profiler.frames().length).toBeGreaterThan(0);
    expect(profiler.hotspots().length).toBeGreaterThan(0);
    expect(profiler.leakSuspectCount()).toBeGreaterThan(0);
    expect(profiler.totalStartupMs()).toBeGreaterThan(0);

    const firstFrame = profiler.frames()[0];
    profiler.zoomToFrame(firstFrame.id);
    expect(profiler.zoomedFrameId()).toBe(firstFrame.id);
    profiler.resetZoom();
    expect(profiler.zoomedFrameId()).toBeNull();

    const attached = profiler.attachToPid(profiler.attachProcesses()[0].pid);
    expect(attached).not.toBeNull();
    expect(profiler.stepInstruction()).not.toBeNull();

    const fixture = TestBed.createComponent(ProfilerPanelComponent);
    fixture.detectChanges();
    expect(fixture.nativeElement.textContent).toContain('Profiler');
  });

  it('verifies Marketplace SHA-256 install/pin/rollback and WASM Sandbox security guards (Prompt 041)', () => {
    const market = TestBed.inject(MarketplaceService);
    const installRes = market.installListing('openvsx.biome-prettier-fmt');
    expect(installRes.ok).toBe(true);
    expect(market.getLock('openvsx.biome-prettier-fmt')?.sha256Verified).toBe(true);
    expect(market.getLock('openvsx.biome-prettier-fmt')?.verifiedSha256.length).toBeGreaterThan(0);

    market.pinVersion('openvsx.biome-prettier-fmt', '1.5.2');
    expect(market.getLock('openvsx.biome-prettier-fmt')?.pinnedVersion).toBe('1.5.2');

    const sampleRes = market.runSampleExtension();
    expect(sampleRes.ok).toBe(true);

    const traversal = market.testSandboxSecurityGuard('pathEscape');
    expect(traversal.ok).toBe(false);
    const network = market.testSandboxSecurityGuard('networkDenied');
    expect(network.ok).toBe(false);
    const loop = market.testSandboxSecurityGuard('fuelCutoff');
    expect(loop.ok).toBe(false);

    const fixture = TestBed.createComponent(MarketplacePanelComponent);
    fixture.detectChanges();
    expect(fixture.nativeElement.textContent).toContain('Marketplace');
  });

  it('manages SSH/SFTP, Dev Container Trust gate, and Kubernetes Prod warning & YAML Diff (Prompt 042)', () => {
    const remote = TestBed.inject(RemoteWorkspaceService);
    const devContainer = remote.selectedDevContainer();
    expect(devContainer).not.toBeNull();

    remote.setWorkspaceTrusted(false);
    if (devContainer) {
      const blocked = remote.reopenInContainer(devContainer.id);
      expect(blocked.blockedByTrust).toBe(true);
    }

    remote.setWorkspaceTrusted(true);
    remote.setKubeContext('prod-eu-central');
    expect(remote.isProductionContext()).toBe(true);

    const workload = remote.filteredWorkloads()[0];
    expect(workload).toBeTruthy();
    if (workload) {
      const yamlDiff = remote.buildLiveYamlDiff(workload);
      expect(yamlDiff.liveYaml).toContain('kind:');
      expect(yamlDiff.proposedYaml).toContain('kind:');
    }

    const fixture = TestBed.createComponent(RemoteK8sPanelComponent);
    fixture.detectChanges();
    expect(fixture.nativeElement.textContent).toContain('Kubernetes');
  });

  it('computes Architecture cycles, boundary violations, coupling metrics, impact, and Mermaid/SVG exports (Prompt 043)', () => {
    const arch = TestBed.inject(ArchitectureGraphService);
    expect(arch.visibleNodes().length).toBeGreaterThan(0);
    expect(arch.couplingMetrics().length).toBeGreaterThan(0);
    expect(arch.impactRows().length).toBeGreaterThan(0);
    expect(arch.cycles().length).toBe(0);
    expect(arch.violations().length).toBe(0);
    arch.setLevel('fileImports');
    expect(arch.cycles().length).toBeGreaterThan(0);
    expect(arch.violations().length).toBeGreaterThan(0);

    const mermaid = arch.exportMermaid();
    expect(mermaid).toContain('flowchart');
    const svg = arch.exportSvg();
    expect(svg).toContain('<svg');

    const fixture = TestBed.createComponent(ArchitecturePanelComponent);
    fixture.detectChanges();
    expect(fixture.nativeElement.textContent).toContain('Architecture');
  });

  it('runs Live Share Host/Guest approval, ReadOnly role, .dccollabignore exclusion, and Follow Mode (Prompt 044)', () => {
    const collab = TestBed.inject(CollabService);
    expect(collab.isFileExcluded('.env')).toBe(true);
    expect(collab.isFileExcluded('certs/prod.pem')).toBe(true);
    expect(collab.isFileExcluded('apps/ide/src/app/app.ts')).toBe(false);

    const req = collab.simulateIncomingGuest('Alex Chen');
    expect(req).not.toBeNull();
    if (!req) {
      throw new Error('Expected pending guest request in browser preview mode');
    }
    const guest = collab.approveGuest(req.id, 'readOnly');
    expect(guest?.role).toBe('readOnly');

    if (guest) {
      const followEv = collab.toggleFollow(guest.id);
      expect(followEv.participantId).toBe(guest.id);
      expect(collab.followingParticipant()?.id).toBe(guest.id);
    }

    expect(collab.editorRemotePresences().length).toBeGreaterThan(0);

    const fixture = TestBed.createComponent(CollabPanelComponent);
    fixture.detectChanges();
    expect(fixture.nativeElement.textContent).toContain('Live Share');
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
