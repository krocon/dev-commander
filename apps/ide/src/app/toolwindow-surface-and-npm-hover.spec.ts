import { By } from '@angular/platform-browser';
import { TestBed } from '@angular/core/testing';
import { ProjectExplorerService } from '@dev-commander/ide-workbench';
import {
  NpmScriptsPanelComponent,
  WorkspacePackagesService,
} from '@dev-commander/ide-workbench/frameworks';
import { LayoutService } from '@dev-commander/ui-kit';
import { App } from './app';
import { IdeBackendApi } from './core/backend/ide-backend.api';
import { WorkbenchToolbarComponent } from './workbench/workbench-toolbar.component';

function getComponentStyles(cmp: unknown): string {
  return (((cmp as { ɵcmp?: { styles?: string[] } }).ɵcmp?.styles ?? []) as string[])
    .join('\n')
    .replaceAll('--%NS%', '--')
    .replaceAll('[_ngcontent-%COMP%]', '');
}

describe('Tool Window Island Surfaces & npm Panel Hover-Reveal', () => {
  beforeEach(() => {
    localStorage.clear();
    if (typeof globalThis.ResizeObserver === 'undefined') {
      class ResizeObserverStub {
        observe(): void {
          /* no-op */
        }
        unobserve(): void {
          /* no-op */
        }
        disconnect(): void {
          /* no-op */
        }
      }
      globalThis.ResizeObserver = ResizeObserverStub as unknown as typeof ResizeObserver;
    }
  });

  it('styles side tool windows and split left-dock panes as editor-surface island cards', async () => {
    const appCss = getComponentStyles(App);

    expect(appCss).toMatch(
      /\.toolwindow-island\.left-panel,\s*\.toolwindow-island\.right-panel\s*\{[^}]*--dc-bg-header:\s*var\(--dc-bg-toolwindow\)[^}]*background:\s*var\(--dc-bg-toolwindow\)[^}]*border-radius:\s*var\(--dc-radius-island\)[^}]*box-shadow:\s*var\(--dc-shadow\)/,
    );
    expect(appCss).toMatch(
      /\.toolwindow-island\.left-panel\.is-split\s*\{[^}]*background:\s*transparent/,
    );
    expect(appCss).toMatch(
      /\.toolwindow-island\.left-panel\.is-split\s+\.dock-pane\s*\{[^}]*background:\s*var\(--dc-bg-toolwindow\)[^}]*border-radius:\s*var\(--dc-radius-island\)[^}]*box-shadow:\s*var\(--dc-shadow\)/,
    );

    const layout = TestBed.inject(LayoutService);
    layout.resetLayout();

    const fixture = TestBed.createComponent(App);
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();

    const leftDock = fixture.nativeElement.querySelector(
      'dc-workbench-left-dock',
    ) as HTMLElement | null;
    expect(leftDock).toBeTruthy();
    expect(leftDock?.classList.contains('is-split')).toBe(false);

    layout.toggleLeftTool('npm');
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();

    expect(leftDock?.classList.contains('is-split')).toBe(true);
    const splitPanes = leftDock?.querySelectorAll('.dock-pane') ?? [];
    expect(splitPanes.length).toBe(2);

    layout.toggleLeftTool('npm');
    fixture.detectChanges();
    expect(leftDock?.classList.contains('is-split')).toBe(false);
  });

  it('centers left and right tool stripes symmetrically with centered icons and labels', () => {
    const appCss = getComponentStyles(App);

    expect(appCss).toMatch(
      /\.workspace-body\s*\{[^}]*column-gap:\s*var\(--dc-gap-island\)[^}]*padding:\s*var\(--dc-gap-island\)/,
    );
    expect(appCss).toMatch(
      /\.stripe-btn\s*\{[^}]*display:\s*flex[^}]*align-items:\s*center[^}]*justify-content:\s*center[^}]*text-align:\s*center/,
    );
    expect(appCss).toMatch(/\.stripe-label\s*\{[^}]*width:\s*100%[^}]*text-align:\s*center/);
    expect(appCss).toMatch(/\.toolbar\s*\{[^}]*background:\s*var\(--dc-bg-canvas\)/);
    expect(appCss).not.toMatch(/data-dc-project-toolbar[^}]*\.toolbar/);
    expect(appCss).toMatch(/\.branch-pill\s*\{[^}]*background:\s*transparent/);
    expect(appCss).not.toContain('.active-file-chip');
  });

  it('reveals npm package badges, script commands, and row actions only on panel hover or keyboard focus', async () => {
    const npmCss = getComponentStyles(NpmScriptsPanelComponent);

    // Internal bars inherit the unified toolwindow background surface.
    expect(npmCss).toMatch(/\.dc-npm-panel[^{]*\{[^}]*background:\s*var\(--dc-bg-toolwindow\)/);
    expect(npmCss).toMatch(/\.dc-npm-header[^{]*\{[^}]*background:\s*transparent/);
    expect(npmCss).toMatch(/\.dc-npm-filter-bar[^{]*\{[^}]*background:\s*transparent/);
    expect(npmCss).toMatch(/\.dc-npm-pkg-header[^{]*\{[^}]*background:\s*transparent/);
    expect(npmCss).toMatch(/\.dc-npm-footer[^{]*\{[^}]*background:\s*transparent/);

    // Secondary pills, command previews, and action buttons stay hidden when idle.
    expect(npmCss).toMatch(/\.dc-npm-pkg-right[^{]*\{[^}]*opacity:\s*0[^}]*pointer-events:\s*none/);
    expect(npmCss).toMatch(
      /\.dc-npm-script-cmd,\s*\.dc-npm-script-meta[^{]*\{[^}]*opacity:\s*0[^}]*pointer-events:\s*none/,
    );
    expect(npmCss).toMatch(
      /\.dc-npm-row-actions[^{]*\{[^}]*opacity:\s*0[^}]*pointer-events:\s*none/,
    );

    // Panel hover and keyboard focus-visible reveal them; touch devices keep them visible.
    expect(npmCss).toMatch(
      /\.dc-npm-panel:is\(:hover,\s*:has\(:focus-visible\)\)\s+\.dc-npm-pkg-right/,
    );
    expect(npmCss).toMatch(
      /\.dc-npm-panel:is\(:hover,\s*:has\(:focus-visible\)\)\s+\.dc-npm-row-actions/,
    );
    expect(npmCss).toMatch(
      /\.dc-npm-panel:is\(:hover,\s*:has\(:focus-visible\)\)\s+\.dc-npm-script-cmd/,
    );
    expect(npmCss).toMatch(/@media\s*\(hover:\s*none\)/);
    expect(npmCss).toMatch(/@container\s*\(max-width:\s*300px\)/);

    // Controls remain in the DOM with accessible labels for keyboard navigation and clicks.
    const packagesService = TestBed.inject(WorkspacePackagesService);
    await packagesService.refresh('/workspace/demo');

    const fixture = TestBed.createComponent(NpmScriptsPanelComponent);
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();

    const host = fixture.nativeElement as HTMLElement;
    const manifestIcon = host.querySelector('.dc-npm-manifest-icon dc-icon');
    expect(manifestIcon).toBeTruthy();
    expect(manifestIcon?.getAttribute('data-tone')).toBe('danger');
    expect(host.querySelector('.dc-npm-pkg-right .dc-npm-mini-btn')?.textContent?.trim()).toBe(
      'JSON',
    );
    expect(host.querySelector('.dc-npm-script-name')).toBeTruthy();
    expect(host.querySelector('.dc-npm-script-cmd')).toBeTruthy();
    expect(host.querySelector('.dc-npm-row-actions .dc-npm-line-btn')).toBeTruthy();
    expect(host.querySelector('.dc-npm-row-actions button[title="Debug script"]')).toBeTruthy();
  });

  it('aligns editor tabs flush with the top edge of the editor island', async () => {
    const fixture = TestBed.createComponent(App);
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();

    const tabBarDe = fixture.debugElement.query(By.css('dc-editor-tab-bar'));
    expect(tabBarDe).toBeTruthy();
    const tabBarCss = getComponentStyles(tabBarDe.componentInstance.constructor);
    expect(tabBarCss).toMatch(/\.se-tabs[^{]*\{[^}]*padding:\s*0/);
    expect(tabBarCss).toMatch(/\.se-tab[^{]*\{[^}]*height:\s*36px[^}]*border-top:\s*none/);
    expect(tabBarCss).toMatch(/\.se-tab\.active[^{]*\{[^}]*border-top:\s*none/);

    // Project Explorer merges filter input into its compact header row without redundant project title.
    const explorerHeader = fixture.nativeElement.querySelector(
      'dc-project-explorer .dc-explorer-header',
    ) as HTMLElement | null;
    expect(explorerHeader).toBeTruthy();
    expect(explorerHeader?.querySelector('.dc-project-badge')).toBeNull();
    expect(explorerHeader?.querySelector('.dc-explorer-title')).toBeNull();
    expect(explorerHeader?.querySelector('.dc-filter-input')).toBeTruthy();
    expect(explorerHeader?.querySelector('.dc-explorer-actions')).toBeTruthy();
  });

  it('applies macOS overlay titlebar inset and drag region only on desktop macOS outside fullscreen', async () => {
    const appCss = getComponentStyles(App);
    expect(appCss).toMatch(
      /\.toolbar\.macos-overlay-titlebar\s*\{[^}]*padding-inline-start:\s*calc\(78px\s*\/\s*var\(--dc-ui-zoom,\s*1\)\)/,
    );

    // Browser mode: no macOS overlay inset or drag region.
    const browserFixture = TestBed.createComponent(App);
    browserFixture.detectChanges();
    const browserToolbarEl = browserFixture.nativeElement.querySelector(
      'header.toolbar',
    ) as HTMLElement;
    expect(browserToolbarEl.classList.contains('macos-overlay-titlebar')).toBe(false);
    expect(browserToolbarEl.getAttribute('data-tauri-drag-region')).toBeNull();
    browserFixture.destroy();

    // Desktop macOS (windowed vs fullscreen): overlay inset + deep drag region enabled outside fullscreen.
    TestBed.resetTestingModule();
    const backend = TestBed.inject(IdeBackendApi);
    Object.defineProperty(backend, 'isDesktop', { value: true, configurable: true });
    vi.spyOn(backend, 'getAppInfo').mockResolvedValue({
      name: 'Dev Commander',
      version: '1.2.0',
      os: 'macos',
      arch: 'aarch64',
      tauriVersion: '2.12.4',
    });
    vi.spyOn(backend, 'detectShellProfiles').mockResolvedValue([]);
    vi.spyOn(backend, 'loadFileTypeOverrides').mockResolvedValue(null);
    vi.spyOn(backend, 'getCliLaunchContext').mockResolvedValue(null);
    vi.spyOn(backend, 'watchWorkspaceFiles').mockResolvedValue();
    vi.spyOn(backend, 'setUnsavedChangesState').mockResolvedValue();
    vi.spyOn(TestBed.inject(ProjectExplorerService), 'initialize').mockResolvedValue();

    const fixture = TestBed.createComponent(App);
    fixture.componentInstance.wb.appInfo.set({
      name: 'Dev Commander',
      version: '1.2.0',
      os: 'macos',
      arch: 'aarch64',
      tauriVersion: '2.12.4',
    });
    fixture.detectChanges();
    const toolbarEl = fixture.nativeElement.querySelector('header.toolbar') as HTMLElement;
    const toolbarCmp = fixture.debugElement.query(By.directive(WorkbenchToolbarComponent))
      .componentInstance as WorkbenchToolbarComponent;

    expect(toolbarCmp.useMacOverlayTitlebar()).toBe(true);
    expect(toolbarEl.classList.contains('macos-overlay-titlebar')).toBe(true);
    expect(toolbarEl.getAttribute('data-tauri-drag-region')).toBe('deep');

    // Fullscreen macOS: traffic lights hide, so left inset drops automatically.
    toolbarCmp.macFullscreen.set(true);
    fixture.detectChanges();
    expect(toolbarCmp.useMacOverlayTitlebar()).toBe(false);
    expect(toolbarEl.classList.contains('macos-overlay-titlebar')).toBe(false);
    expect(toolbarEl.getAttribute('data-tauri-drag-region')).toBeNull();
  });
});
