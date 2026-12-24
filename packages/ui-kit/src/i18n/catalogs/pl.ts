import { I18nCatalog } from '../i18n.models';
import { PL_ACTIONS_CATALOG } from './pl-actions';
import { PL_BOOKMARKS_CATALOG } from './pl-bookmarks';
import { PL_CLONE_CATALOG } from './pl-clone';
import { PL_COMPARE_CATALOG } from './pl-compare';
import { PL_CORE_CATALOG } from './pl-core';
import { PL_GIT_CATALOG } from './pl-git';
import { PL_HOSTING_CATALOG } from './pl-hosting';
import { PL_NOTEBOOK_CATALOG } from './pl-notebook';
import { PL_SETTINGS_CATALOG } from './pl-settings';
import { PL_THEME_STUDIO_CATALOG } from './pl-theme-studio';
import { PL_WORKBENCH_CATALOG } from './pl-workbench';

export const PL_CATALOG: I18nCatalog = {
  ...PL_CORE_CATALOG,
  ...PL_ACTIONS_CATALOG,
  ...PL_BOOKMARKS_CATALOG,
  ...PL_WORKBENCH_CATALOG,
  ...PL_GIT_CATALOG,
  ...PL_CLONE_CATALOG,
  ...PL_HOSTING_CATALOG,
  ...PL_COMPARE_CATALOG,
  ...PL_NOTEBOOK_CATALOG,
  ...PL_SETTINGS_CATALOG,
  ...PL_THEME_STUDIO_CATALOG,
};
