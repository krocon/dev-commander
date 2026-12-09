import { TestBed } from '@angular/core/testing';
import { InstalledExtension, MigrationImportReport } from './extensions.models';
import { ExtensionsPanelComponent } from './extensions-panel.component';
import {
  BrowserExtensionsFake,
  ExtensionsService,
  SAMPLE_MIGRATION_INPUTS,
  convertVscodeKeybindingsJson,
  convertVscodeSnippetsJson,
  convertVscodeThemeJson,
  convertWebstormLiveTemplatesXml,
} from './extensions.service';
import { EXTENSIONS_BACKEND_API } from './extensions.models';

describe('Extensions & Plugins Manager + VS Code / WebStorm Importer (Prompt 032)', () => {
  it('converts VS Code theme JSON, JSONC snippets, keybindings, and WebStorm XML live templates', () => {
    const theme = convertVscodeThemeJson(SAMPLE_MIGRATION_INPUTS.vscodeTheme);
    expect(theme.name).toBe('Midnight Tokyo');
    expect(theme.mode).toBe('dark');
    expect(theme.allTokens['--ed-bg']).toBe('#1a1b26');
    expect(theme.allTokens['--syn-keyword']).toBe('#bb9af7');
    expect(theme.contrastChecks.length).toBeGreaterThan(0);

    const snippets = convertVscodeSnippetsJson(SAMPLE_MIGRATION_INPUTS.vscodeSnippets);
    expect(snippets.length).toBe(1);
    expect(snippets[0]?.prefix).toBe('ngsigcomp');
    expect(snippets[0]?.language).toBe('typescript');

    const keybindings = convertVscodeKeybindingsJson(SAMPLE_MIGRATION_INPUTS.vscodeKeybindings);
    expect(keybindings.bindings.length).toBe(4);
    expect(keybindings.bindings[0]?.actionId).toBe('commandPalette.open');
    expect(keybindings.bindings[0]?.shortcut).toBe('Mod+Shift+P');

    const templates = convertWebstormLiveTemplatesXml(
      SAMPLE_MIGRATION_INPUTS.webstormLiveTemplates,
    );
    expect(templates.length).toBe(2);
    expect(templates[0]?.prefix).toBe('rsig');
    expect(templates[0]?.language).toBe('typescript');
    expect(templates[0]?.body.join('\n')).toContain('${1:state}');
    expect(templates[0]?.body.join('\n')).toContain('$0');
  });

  it('scopes enable/disable state per profile and validates local folder installs', async () => {
    const fake = new BrowserExtensionsFake();
    const defaultList = await fake.listExtensions('default');
    expect(defaultList.some((e) => e.manifest.id === 'dev-commander.sample-language-pack')).toBe(
      true,
    );

    await fake.setExtensionEnabled('dev-commander.sample-language-pack', false, 'rust-systems');
    const rustList = await fake.listExtensions('rust-systems');
    const stillDefault = await fake.listExtensions('default');

    expect(
      rustList.find((e) => e.manifest.id === 'dev-commander.sample-language-pack')?.enabled,
    ).toBe(false);
    expect(
      stillDefault.find((e) => e.manifest.id === 'dev-commander.sample-language-pack')?.enabled,
    ).toBe(true);

    const invalidPreview = await fake.previewLocalFolderInstall('../outside/pack');
    expect(invalidPreview.valid).toBe(false);
    expect(invalidPreview.issues[0]?.code).toBe('unsafePath');

    const validPreview = await fake.previewLocalFolderInstall('.dev-commander/extensions/team-kit');
    expect(validPreview.valid).toBe(true);
    const installed = await fake.installFromFolder('.dev-commander/extensions/team-kit');
    expect(installed.manifest.id).toBe('local.team-kit');
  });

  it('renders <dc-extensions-panel>, filters extensions, and applies VS Code / WebStorm migration', async () => {
    TestBed.configureTestingModule({
      imports: [ExtensionsPanelComponent],
      providers: [{ provide: EXTENSIONS_BACKEND_API, useValue: new BrowserExtensionsFake() }],
    });

    const fixture = TestBed.createComponent(ExtensionsPanelComponent);
    const service = TestBed.inject(ExtensionsService);
    const appliedEvents: {
      readonly extension: InstalledExtension;
      readonly report: MigrationImportReport;
    }[] = [];
    fixture.componentInstance.migrationApplied.subscribe((evt) => {
      appliedEvents.push(evt);
    });

    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();

    expect(service.extensions().length).toBeGreaterThanOrEqual(5);
    expect(fixture.nativeElement.textContent).toContain('Sample Language Pack');

    service.setFilter('builtIn');
    fixture.detectChanges();
    expect(service.filteredExtensions().length).toBe(1);

    service.setFilter('all');
    fixture.componentInstance.toggleMigrationDrawer();
    fixture.detectChanges();
    await fixture.componentInstance.previewPastedMigration();
    fixture.detectChanges();

    expect(service.migrationReport()?.themes.length).toBe(1);

    await fixture.componentInstance.applyMigration();
    fixture.detectChanges();

    expect(appliedEvents.length).toBe(1);
    expect(appliedEvents[0]?.extension.manifest.id).toBe('user.migrated-settings-pack');
    expect(fixture.nativeElement.textContent).toContain('Midnight Tokyo');
  });
});
