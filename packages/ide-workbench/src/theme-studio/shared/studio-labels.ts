import { Injectable, inject } from '@angular/core';
import { I18nService, THEME_TOKENS, ThemeTokenGroup, tokenLabelKey } from '@dev-commander/ui-kit';
import { PickItem, PickRole } from '../theme-studio.models';
import { TokenNames } from './studio-logic';

const GROUP_OF = new Map(THEME_TOKENS.map(({ name, group }) => [name, group]));

/** Names of the colors in the language of the user. */
@Injectable({ providedIn: 'root' })
export class StudioLabels implements TokenNames {
  private readonly i18n = inject(I18nService);

  label(token: string): string {
    const { key, params } = tokenLabelKey(token);
    return this.i18n.t(key, params);
  }

  english(token: string): string {
    const { key, params } = tokenLabelKey(token);
    return this.i18n.tEn(key, params);
  }

  group(group: ThemeTokenGroup): string {
    return this.i18n.t(`themeStudio.group.${group}`);
  }

  groupOf(token: string): string {
    const group = GROUP_OF.get(token);
    return group ? this.group(group) : '';
  }

  /** Names like "Text" exist in several groups: without its group, one of them says too little. */
  full(token: string): string {
    return `${this.label(token)} (${this.groupOf(token)})`;
  }

  /** What a color of a spot is there for. */
  role(role: PickRole): string {
    return this.i18n.t(`themeStudio.role.${role}`);
  }

  /** Name and second line of a color of a spot. */
  item(item: PickItem): { readonly label: string; readonly detail: string } {
    const role = this.role(item.role);
    if (item.token === null) {
      return { label: this.i18n.t('themeStudio.noThemeColor'), detail: role };
    }
    const detail = `${role}, ${this.groupOf(item.token)}`;
    return {
      label: this.label(item.token),
      detail: item.mixed ? `${detail} (${this.i18n.t('themeStudio.mixed')})` : detail,
    };
  }
}
