import { Injectable, computed, inject } from '@angular/core';
import { ThemeService } from '../theme.service';
import {
  BUILTIN_ICON_THEMES,
  DcIconThemeDescriptor,
  DcIconThemeId,
  DcToolWindowStripeStyle,
} from './icon-registry';

@Injectable({ providedIn: 'root' })
export class IconThemeService {
  private readonly themeService = inject(ThemeService);

  readonly themes: readonly DcIconThemeDescriptor[] = BUILTIN_ICON_THEMES;

  readonly iconThemeId = computed<DcIconThemeId>(() => this.themeService.iconThemeId());
  readonly showIconsInMenus = computed<boolean>(() => this.themeService.showIconsInMenus());
  readonly toolWindowStripeStyle = computed<DcToolWindowStripeStyle>(() =>
    this.themeService.toolWindowStripeStyle(),
  );

  readonly activeTheme = computed<DcIconThemeDescriptor>(
    () => this.themes.find((t) => t.id === this.iconThemeId()) ?? this.themes[0],
  );

  setIconTheme(id: DcIconThemeId): void {
    this.themeService.setIconTheme(id);
  }

  setShowIconsInMenus(show: boolean): void {
    this.themeService.setShowIconsInMenus(show);
  }

  setToolWindowStripeStyle(style: DcToolWindowStripeStyle): void {
    this.themeService.setToolWindowStripeStyle(style);
  }
}
