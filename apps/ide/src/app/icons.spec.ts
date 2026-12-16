import { TestBed } from '@angular/core/testing';
import {
  BUILTIN_ICON_THEMES,
  DcFileIconComponent,
  DcIconComponent,
  DcSymbolIconComponent,
  ICON_REGISTRY,
  IconThemeService,
  ThemeService,
  isValidIconName,
  resolveFileIcon,
  resolveSymbolIcon,
} from '@dev-commander/ui-kit';

describe('SVG Icon System and Icon Themes (Prompt 020)', () => {
  beforeEach(() => {
    TestBed.configureTestingModule({
      imports: [DcIconComponent, DcFileIconComponent, DcSymbolIconComponent],
    });
  });

  it('ships at least 80 curated offline SVG icons with valid primitives', () => {
    const names = Object.keys(ICON_REGISTRY);
    expect(names.length).toBeGreaterThanOrEqual(80);
    for (const name of names) {
      expect(isValidIconName(name)).toBe(true);
      const def = ICON_REGISTRY[name as keyof typeof ICON_REGISTRY];
      expect(def.primitives.length).toBeGreaterThan(0);
    }
    expect(isValidIconName('npm')).toBe(true);
    expect(isValidIconName('npm-badge')).toBe(true);
    expect(isValidIconName('non-existent-icon-xyz')).toBe(false);
  });

  it('resolves file, folder, and symbol icons accurately', () => {
    expect(resolveFileIcon('src/app.component.ts').variant).toBe('angular');
    expect(resolveFileIcon('crates/dc-core/src/lib.rs').variant).toBe('rs');
    expect(resolveFileIcon('package.json').icon).toBe('package');
    expect(resolveFileIcon('api/requests.http').icon).toBe('globe');
    expect(resolveFileIcon('src/app.spec.ts').icon).toBe('flask');
    expect(resolveFileIcon('docker-compose.yml').icon).toBe('docker');
    expect(resolveFileIcon('src', true, true).icon).toBe('folder-open');
    expect(resolveFileIcon('node_modules', true, false).variant).toBe('dir-library');

    expect(resolveSymbolIcon('class').icon).toBe('symbol-class');
    expect(resolveSymbolIcon('method').icon).toBe('symbol-method');
    expect(resolveSymbolIcon('table').icon).toBe('table');
    expect(resolveSymbolIcon('heading').icon).toBe('hash');
  });

  it('renders <dc-icon> with proper accessibility attributes', () => {
    const fixture = TestBed.createComponent(DcIconComponent);
    fixture.componentRef.setInput('name', 'git-branch');
    fixture.componentRef.setInput('tone', 'accent');
    fixture.detectChanges();

    const svg = fixture.nativeElement.querySelector('svg') as SVGElement;
    expect(svg).toBeTruthy();
    expect(svg.getAttribute('aria-hidden')).toBe('true');
    expect(svg.getAttribute('role')).toBeNull();

    fixture.componentRef.setInput('label', 'Active Git Branch');
    fixture.detectChanges();
    expect(svg.getAttribute('aria-hidden')).toBeNull();
    expect(svg.getAttribute('role')).toBe('img');
    expect(svg.getAttribute('aria-label')).toBe('Active Git Branch');
  });

  it('renders <dc-file-icon> and <dc-symbol-icon> cleanly', () => {
    const fileFixture = TestBed.createComponent(DcFileIconComponent);
    fileFixture.componentRef.setInput('path', 'Cargo.toml');
    fileFixture.detectChanges();
    expect(fileFixture.nativeElement.querySelector('svg')).toBeTruthy();

    const symFixture = TestBed.createComponent(DcSymbolIconComponent);
    symFixture.componentRef.setInput('kind', 'interface');
    symFixture.detectChanges();
    expect(symFixture.nativeElement.querySelector('svg')).toBeTruthy();
  });

  it('switches among all 4 icon themes and syncs DOM attributes via IconThemeService', () => {
    const iconService = TestBed.inject(IconThemeService);
    const themeService = TestBed.inject(ThemeService);
    expect(BUILTIN_ICON_THEMES.length).toBe(4);

    iconService.setIconTheme('material');
    iconService.setShowIconsInMenus(false);
    iconService.setToolWindowStripeStyle('iconsOnly');
    TestBed.flushEffects();

    expect(themeService.iconThemeId()).toBe('material');
    expect(document.documentElement.getAttribute('data-dc-icon-theme')).toBe('material');
    expect(document.documentElement.getAttribute('data-dc-menu-icons')).toBe('false');
    expect(document.documentElement.getAttribute('data-dc-stripe-style')).toBe('iconsOnly');

    themeService.resetDefaults();
    TestBed.flushEffects();
  });
});
