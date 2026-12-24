import { TestBed } from '@angular/core/testing';
import { SettingsDialogComponent, SettingsStoreService } from '@dev-commander/ide-workbench';
import { RelayEvent, STUDIO_WINDOW_NAME } from '@dev-commander/ide-workbench/theme-studio-api';
import { ActionCatalogService } from '@dev-commander/ui-kit';
import { WorkbenchThemeStudioService } from './workbench/services/workbench-theme-studio.service';

describe('live color editor in the app', () => {
  it('opens from its action, in a window of its own', async () => {
    const popup = { closed: false, focus: vi.fn() } as unknown as Window;
    const open = vi.spyOn(window, 'open').mockReturnValue(popup);
    const heard: RelayEvent[] = [];
    const studio = new BroadcastChannel('dc-theme-studio');
    studio.onmessage = ({ data }: MessageEvent<{ event?: RelayEvent }>) =>
      data.event && heard.push(data.event);
    try {
      const catalog = TestBed.inject(ActionCatalogService);
      TestBed.inject(WorkbenchThemeStudioService).registerActions(catalog);
      catalog.execute('view.themeStudio');
      await vi.waitFor(() =>
        expect(open).toHaveBeenCalledWith(
          expect.any(String),
          STUDIO_WINDOW_NAME,
          expect.stringContaining('popup'),
        ),
      );
      studio.postMessage({ to: 'main', event: { type: 'peerReady' } });
      await vi.waitFor(() =>
        expect(heard).toContainEqual({
          type: 'host',
          msg: expect.objectContaining({ type: 'init' }),
        }),
      );
      studio.postMessage({ to: 'main', event: { type: 'peerClosed' } });
    } finally {
      studio.close();
      open.mockRestore();
    }
  });

  it('belongs to the main window: a detached editor window does not offer it', () => {
    const g = globalThis as Record<string, unknown>;
    g['__TAURI_INTERNALS__'] = { metadata: { currentWindow: { label: 'editor-tab-1' } } };
    try {
      const catalog = TestBed.inject(ActionCatalogService);
      TestBed.inject(WorkbenchThemeStudioService).registerActions(catalog);
      expect(catalog.isEnabled('view.themeStudio')).toBe(false);
      expect(catalog.isEnabled('view.themeStudioPick')).toBe(false);
    } finally {
      delete g['__TAURI_INTERNALS__'];
    }
  });

  describe('from the settings', () => {
    const openDialog = (offered = true) => {
      if (offered) {
        TestBed.inject(ActionCatalogService).registerHandler('view.themeStudio', () => undefined);
      }
      const fixture = TestBed.createComponent(SettingsDialogComponent);
      fixture.componentRef.setInput('open', true);
      fixture.componentRef.setInput('initialPage', 'appearance');
      fixture.detectChanges();
      const events: string[] = [];
      fixture.componentInstance.closed.subscribe(() => events.push('closed'));
      fixture.componentInstance.openThemeStudioRequested.subscribe(() => events.push('open'));
      const button = (fixture.nativeElement as HTMLElement).querySelector<HTMLButtonElement>(
        '[data-testid=dc-settings-open-theme-studio]',
      )!;
      return { events, button };
    };

    it('has no button where the color editor cannot be opened', () => {
      expect(openDialog(false).button).toBeNull();
    });

    it('makes room for the colors of the main window', () => {
      const { events, button } = openDialog();
      button.click();
      expect(events).toEqual(['closed', 'open']);
    });

    it('keeps the dialog while it has changes that are not applied', () => {
      const { events, button } = openDialog();
      const store = TestBed.inject(SettingsStoreService);
      store.patchAppearance({ compactMode: !store.draft().appearance.compactMode });
      button.click();
      expect(events).toEqual(['open']);
      store.cancel();
    });
  });
});
