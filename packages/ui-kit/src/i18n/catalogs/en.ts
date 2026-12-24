import { I18nCatalog } from '../i18n.models';
import { EN_ACTIONS_CATALOG } from './en-actions';
import { EN_BOOKMARKS_CATALOG } from './en-bookmarks';
import { EN_CLONE_CATALOG } from './en-clone';
import { EN_COMPARE_CATALOG } from './en-compare';
import { EN_CORE_CATALOG } from './en-core';
import { EN_GIT_CATALOG } from './en-git';
import { EN_HOSTING_CATALOG } from './en-hosting';
import { EN_NOTEBOOK_CATALOG } from './en-notebook';
import { EN_SETTINGS_CATALOG } from './en-settings';
import { EN_THEME_STUDIO_CATALOG } from './en-theme-studio';
import { EN_WORKBENCH_CATALOG } from './en-workbench';

export const EN_CATALOG: I18nCatalog = {
  ...EN_CORE_CATALOG,
  ...EN_ACTIONS_CATALOG,
  ...EN_BOOKMARKS_CATALOG,
  ...EN_WORKBENCH_CATALOG,
  ...EN_GIT_CATALOG,
  ...EN_CLONE_CATALOG,
  ...EN_HOSTING_CATALOG,
  ...EN_COMPARE_CATALOG,
  ...EN_NOTEBOOK_CATALOG,
  ...EN_SETTINGS_CATALOG,
  ...EN_THEME_STUDIO_CATALOG,
};
