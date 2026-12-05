import { TestBed } from '@angular/core/testing';
import { FileCompareComponent } from '@dev-commander/file-compare';
import { GitAdvancedPanelsComponent } from '@dev-commander/git-browser';
import {
  BrowserDebugBackendFake,
  BrowserExtensionsFake,
  BrowserHttpClientFake,
  BrowserTestBackendFake,
  DEBUG_BACKEND_API,
  DebugPanelComponent,
  DebugService,
  EXTENSIONS_BACKEND_API,
  ExtensionsPanelComponent,
  ExtensionsService,
  HTTP_CLIENT_BACKEND_API,
  HttpClientPanelComponent,
  HttpClientService,
  PowerToolsPanelComponent,
  ProductivityService,
  RecentLocationsComponent,
  ServicesPanelComponent,
  SwitcherModalComponent,
  TEST_BACKEND_API,
  TestExplorerComponent,
  TestRunnerService,
  WorkbenchServicesStore,
  convertVscodeSnippetsJson,
  convertVscodeThemeJson,
  convertWebstormLiveTemplatesXml,
  parseCurlCommand,
} from '@dev-commander/ide-workbench';

describe('Wave-2 IDE Modules Integration (Prompts 025 - 032)', () => {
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
        DebugPanelComponent,
        TestExplorerComponent,
        HttpClientPanelComponent,
        ExtensionsPanelComponent,
        PowerToolsPanelComponent,
        ServicesPanelComponent,
        SwitcherModalComponent,
        RecentLocationsComponent,
        GitAdvancedPanelsComponent,
        FileCompareComponent,
      ],
      providers: [
        { provide: DEBUG_BACKEND_API, useFactory: () => new BrowserDebugBackendFake() },
        { provide: TEST_BACKEND_API, useFactory: () => new BrowserTestBackendFake() },
        { provide: HTTP_CLIENT_BACKEND_API, useFactory: () => new BrowserHttpClientFake() },
        { provide: EXTENSIONS_BACKEND_API, useFactory: () => new BrowserExtensionsFake() },
      ],
    });
  });

  it('runs a full DAP debug session with breakpoints, inline values, and REPL (Prompt 025)', async () => {
    const debug = TestBed.inject(DebugService);
    await debug.initialize('/workspace/dev-commander');
    expect(debug.launchConfigs().length).toBeGreaterThan(0);

    await debug.start();
    expect(debug.sessionState()).toBe('paused');
    expect(debug.stackFrames().length).toBeGreaterThan(0);
    expect(debug.inlineValues().length).toBeGreaterThan(0);

    const firstVar = debug.inlineValues()[0]?.name ?? 'items';
    const evalRes = await debug.evaluateRepl(firstVar);
    expect(evalRes).not.toBeNull();
    expect(evalRes?.isError).toBe(false);

    debug.createBreakpointGroup('Checkout', 'Payment checks');
    await debug.toggleBreakpoint('/workspace/src/checkout.ts', 42, 'Checkout');
    expect(debug.breakpointsForFile('/workspace/src/checkout.ts').length).toBeGreaterThan(0);

    await debug.stepOver();
    expect(debug.sessionState()).toBe('paused');

    const fixture = TestBed.createComponent(DebugPanelComponent);
    fixture.detectChanges();
    expect(fixture.nativeElement.textContent).toContain('Variables');
    await debug.stop();
  });

  it('discovers Vitest & Cargo tests, runs Live Unit Testing, and computes coverage (Prompt 026)', async () => {
    const runner = TestBed.inject(TestRunnerService);
    await runner.discover('/workspace/dev-commander');
    expect(runner.roots().length).toBeGreaterThan(0);

    const summary = await runner.runAll(true);
    expect(summary).not.toBeNull();
    expect((summary?.total ?? 0) > 0).toBe(true);
    expect(runner.coverageRows().length).toBeGreaterThan(0);

    runner.toggleLiveTesting();
    expect(runner.liveTestingEnabled()).toBe(true);
    const plan = await runner.notifyFilesChanged(['src/math.ts']);
    expect(plan).not.toBeNull();

    const fixture = TestBed.createComponent(TestExplorerComponent);
    fixture.detectChanges();
    expect(fixture.nativeElement.textContent).toContain('Coverage');
  });

  it('executes HTTP/GraphQL requests, imports cURL, and renders inspector (Prompt 027)', async () => {
    const http = TestBed.inject(HttpClientService);
    await http.initialize();
    const response = await http.sendRequest();
    expect(response).not.toBeNull();
    expect(response?.status).toBeGreaterThanOrEqual(200);
    expect(http.history().length).toBeGreaterThan(0);

    const parsed = parseCurlCommand(
      `curl -X POST https://api.example.com/v1/items -H "Authorization: Bearer secret-tok" -d '{"ok":true}'`,
    );
    expect(parsed.method).toBe('POST');
    expect(parsed.url).toContain('api.example.com/v1/items');
    expect(parsed.auth.kind).toBe('bearer');
    expect(parsed.auth.bearerToken).toBe('secret-tok');

    const snippet = await http.generateSnippet('rustReqwest');
    expect(snippet).toContain('reqwest');

    const fixture = TestBed.createComponent(HttpClientPanelComponent);
    fixture.detectChanges();
    expect(fixture.nativeElement.textContent).toContain('Send');
  });

  it('supports Scratches, Structural Search & Replace, TODOs, Timeline, Macros, and Zen/Switcher (Prompts 028-029)', () => {
    const prod = TestBed.inject(ProductivityService);

    const scratch = prod.createScratch('typescript', 'scratch-demo', 'const x = 1;');
    expect(prod.scratches().some((s) => s.id === scratch.id)).toBe(true);

    const matches = prod.structuralSearch('console.log($ARG$)', 'logger.debug($ARG$)');
    expect(matches.length).toBeGreaterThan(0);

    expect(prod.filteredTodos().length).toBeGreaterThan(0);
    expect(prod.callHierarchy().length).toBeGreaterThan(0);
    expect(prod.filteredTimelineEntries().length).toBeGreaterThan(0);

    prod.toggleViewMode('screencastMode');
    const hud = prod.pushKeystroke('Cmd+Shift+P', 'Command Palette');
    expect(hud?.keys).toBe('Cmd+Shift+P');
    prod.toggleViewMode('screencastMode');

    const panel = TestBed.createComponent(PowerToolsPanelComponent);
    panel.detectChanges();
    expect(panel.nativeElement.textContent).toContain('Power Tools');

    const switcher = TestBed.createComponent(SwitcherModalComponent);
    switcher.componentRef.setInput('open', true);
    switcher.detectChanges();
    expect(switcher.nativeElement.textContent).toContain('Tool Windows');

    const recent = TestBed.createComponent(RecentLocationsComponent);
    recent.componentRef.setInput('open', true);
    recent.detectChanges();
    expect(recent.nativeElement.textContent).toContain('Recent Locations');
  });

  it('manages Services/Tasks, Listening Ports, IDE Profiles, and Notifications (Prompt 030)', () => {
    const store = TestBed.inject(WorkbenchServicesStore);
    expect(store.tasks().length).toBeGreaterThan(0);
    expect(store.ports().length).toBeGreaterThan(0);
    expect(store.profiles().length).toBeGreaterThan(0);

    const beforeUnread = store.unreadCount();
    store.pushNotification({
      title: 'Build Completed',
      message: 'Wave-2 IDE bundle verified',
      severity: 'success',
      source: 'Build',
    });
    expect(store.unreadCount()).toBe(beforeUnread + 1);
    store.markAllRead();
    expect(store.unreadCount()).toBe(0);

    const fixture = TestBed.createComponent(ServicesPanelComponent);
    fixture.detectChanges();
    expect(fixture.nativeElement.textContent).toContain('Services & Tasks');

    const emittedActions: string[] = [];
    fixture.componentInstance.notificationAction.subscribe((record) => {
      emittedActions.push(record.actionCommandId ?? '');
    });
    fixture.componentInstance.activeTab.set('notifications');
    fixture.detectChanges();

    const openBrowserBtn = Array.from(
      (fixture.nativeElement as HTMLElement).querySelectorAll('button'),
    ).find((btn) => btn.textContent?.includes('Open Browser'));
    expect(openBrowserBtn).toBeTruthy();
    openBrowserBtn?.click();
    expect(emittedActions).toEqual(['services.openPort.1460']);
  });

  it('renders Git Changelists/Shelf, Interactive Rebase, PRs, and 3-way merge checkboxes (Prompt 031)', async () => {
    const advFixture = TestBed.createComponent(GitAdvancedPanelsComponent);
    advFixture.componentRef.setInput('panel', 'changelists');
    advFixture.detectChanges();
    expect(advFixture.nativeElement.textContent).toContain('Changelist');

    advFixture.componentRef.setInput('panel', 'rebase');
    advFixture.detectChanges();
    expect(advFixture.nativeElement.textContent).toContain('Rebase');

    advFixture.componentRef.setInput('panel', 'prs');
    advFixture.detectChanges();
    expect(advFixture.nativeElement.textContent).toContain('Pull Request');

    const diffFixture = TestBed.createComponent(FileCompareComponent);
    diffFixture.componentRef.setInput('mode', 'merge');
    diffFixture.detectChanges();
    await new Promise((resolve) => setTimeout(resolve, 15));
    diffFixture.detectChanges();
    expect(diffFixture.nativeElement.textContent).toContain('Current');
    expect(diffFixture.nativeElement.textContent).toContain('Incoming');
  });

  it('discovers built-in extensions and converts VS Code Themes, Snippets & WebStorm XML (Prompt 032)', async () => {
    const ext = TestBed.inject(ExtensionsService);
    await ext.initialize();
    expect(
      ext.extensions().some((e) => e.manifest.id === 'dev-commander.sample-language-pack'),
    ).toBe(true);

    const theme = convertVscodeThemeJson(
      JSON.stringify({
        name: 'Test Dark',
        type: 'dark',
        colors: {
          'editor.background': '#1e1e1e',
          'editor.foreground': '#d4d4d4',
          'sideBar.background': '#252526',
          foreground: '#cccccc',
        },
        tokenColors: [{ scope: 'keyword', settings: { foreground: '#569cd6' } }],
      }),
    );
    expect(theme.editorTokens['--ed-bg']).toBe('#1e1e1e');
    expect(theme.syntaxTokens['--syn-keyword']).toBe('#569cd6');

    const snippets = convertVscodeSnippetsJson(
      JSON.stringify({
        Log: { prefix: 'lg', body: ['console.log($1);'], description: 'Log helper' },
      }),
    );
    expect(snippets.length).toBe(1);
    expect(snippets[0].prefix).toBe('lg');

    const wsTemplates = convertWebstormLiveTemplatesXml(
      `<templateSet group="TypeScript"><template name="comp" value="export class $NAME$ { $END$ }" description="Class" toReformat="true" /></templateSet>`,
    );
    expect(wsTemplates.length).toBe(1);
    expect(wsTemplates[0].prefix).toBe('comp');

    const fixture = TestBed.createComponent(ExtensionsPanelComponent);
    fixture.detectChanges();
    expect(fixture.nativeElement.textContent).toContain('Extensions');
  });
});
