import { Pipe, PipeTransform, inject } from '@angular/core';
import { I18nParams } from './i18n.models';
import { I18nService } from './i18n.service';

/**
 * Signal-reactive translation pipe (`'key' | dcT` or `'key' | dcT:{ count: 3 }`).
 *
 * Uses `pure: false` so Angular 22 zoneless views track `I18nService.activeLocale()` and
 * `catalogVersion()` reads inside `transform()` and update immediately when switching languages.
 */
@Pipe({
  name: 'dcT',
  pure: false,
})
export class DcTranslatePipe implements PipeTransform {
  private readonly i18n = inject(I18nService);

  transform(key: string, params?: I18nParams): string {
    return this.i18n.t(key, params);
  }
}
