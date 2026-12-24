import { I18nCatalog } from '../i18n.models';
import { FR_ACTIONS_CATALOG } from './fr-actions';
import { FR_BOOKMARKS_CATALOG } from './fr-bookmarks';
import { FR_CLONE_CATALOG } from './fr-clone';
import { FR_COMPARE_CATALOG } from './fr-compare';
import { FR_CORE_CATALOG } from './fr-core';
import { FR_GIT_CATALOG } from './fr-git';
import { FR_HOSTING_CATALOG } from './fr-hosting';
import { FR_NOTEBOOK_CATALOG } from './fr-notebook';
import { FR_SETTINGS_CATALOG } from './fr-settings';
import { FR_THEME_STUDIO_CATALOG } from './fr-theme-studio';
import { FR_WORKBENCH_CATALOG } from './fr-workbench';

export const FR_CATALOG: I18nCatalog = {
  ...FR_CORE_CATALOG,
  ...FR_ACTIONS_CATALOG,
  ...FR_BOOKMARKS_CATALOG,
  ...FR_WORKBENCH_CATALOG,
  ...FR_GIT_CATALOG,
  ...FR_CLONE_CATALOG,
  ...FR_HOSTING_CATALOG,
  ...FR_COMPARE_CATALOG,
  ...FR_NOTEBOOK_CATALOG,
  ...FR_SETTINGS_CATALOG,
  ...FR_THEME_STUDIO_CATALOG,
};
