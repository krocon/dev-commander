import { EnvironmentInjector, Injectable, createEnvironmentInjector, inject } from '@angular/core';
import { THEME_STUDIO_API } from '@dev-commander/ide-workbench/theme-studio-api';
import type { ThemeStudioHost } from '@dev-commander/ide-workbench/theme-studio-host';
import { ActionCatalogService } from '@dev-commander/ui-kit';
import { desktopWindowLabel } from '../../core/backend/ipc';
import { createThemeStudioApi } from '../../core/backend/theme-studio.backend';

/** Opens the live color editor (design 042). Its end in the main window is loaded with it. */
@Injectable({ providedIn: 'root' })
export class WorkbenchThemeStudioService {
  private readonly injector = inject(EnvironmentInjector);
  private host: Promise<ThemeStudioHost> | null = null;

  registerActions(catalog: ActionCatalogService): void {
    if ((desktopWindowLabel() ?? 'main') !== 'main') {
      return; // a detached editor window: the color editor works on the main window
    }
    catalog.registerHandler('view.themeStudio', () => this.open());
    catalog.registerHandler('view.themeStudioPick', () => this.togglePick());
  }

  async open(): Promise<void> {
    await (await this.load()).open();
  }

  async togglePick(): Promise<void> {
    await (await this.load()).togglePick();
  }

  private load(): Promise<ThemeStudioHost> {
    this.host ??= import('@dev-commander/ide-workbench/theme-studio-host').then(
      (module) =>
        createEnvironmentInjector(
          [
            { provide: THEME_STUDIO_API, useFactory: () => createThemeStudioApi('main') },
            module.ThemeStudioHost,
          ],
          this.injector,
        ).get(module.ThemeStudioHost),
      (err: unknown) => {
        this.host = null; // the next click tries again
        throw err;
      },
    );
    return this.host;
  }
}
