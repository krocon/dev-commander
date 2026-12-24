import { I18nCatalog } from '../i18n.models';
import { DE_ACTIONS_CATALOG } from './de-actions';
import { DE_BOOKMARKS_CATALOG } from './de-bookmarks';
import { DE_CLONE_CATALOG } from './de-clone';
import { DE_COMPARE_CATALOG } from './de-compare';
import { DE_CORE_CATALOG } from './de-core';
import { DE_GIT_CATALOG } from './de-git';
import { DE_HOSTING_CATALOG } from './de-hosting';
import { DE_NOTEBOOK_CATALOG } from './de-notebook';
import { DE_SETTINGS_CATALOG } from './de-settings';
import { DE_THEME_STUDIO_CATALOG } from './de-theme-studio';
import { DE_WORKBENCH_CATALOG } from './de-workbench';

export const DE_CATALOG: I18nCatalog = {
  ...DE_CORE_CATALOG,
  ...DE_ACTIONS_CATALOG,
  ...DE_BOOKMARKS_CATALOG,
  ...DE_WORKBENCH_CATALOG,
  ...DE_GIT_CATALOG,
  ...DE_CLONE_CATALOG,
  ...DE_HOSTING_CATALOG,
  ...DE_COMPARE_CATALOG,
  ...DE_NOTEBOOK_CATALOG,
  ...DE_SETTINGS_CATALOG,
  ...DE_THEME_STUDIO_CATALOG,
};
