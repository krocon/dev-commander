import { I18nCatalog } from '../i18n.models';
import { RU_ACTIONS_CATALOG } from './ru-actions';
import { RU_BOOKMARKS_CATALOG } from './ru-bookmarks';
import { RU_CLONE_CATALOG } from './ru-clone';
import { RU_COMPARE_CATALOG } from './ru-compare';
import { RU_CORE_CATALOG } from './ru-core';
import { RU_GIT_CATALOG } from './ru-git';
import { RU_HOSTING_CATALOG } from './ru-hosting';
import { RU_NOTEBOOK_CATALOG } from './ru-notebook';
import { RU_SETTINGS_CATALOG } from './ru-settings';
import { RU_THEME_STUDIO_CATALOG } from './ru-theme-studio';
import { RU_WORKBENCH_CATALOG } from './ru-workbench';

export const RU_CATALOG: I18nCatalog = {
  ...RU_CORE_CATALOG,
  ...RU_ACTIONS_CATALOG,
  ...RU_BOOKMARKS_CATALOG,
  ...RU_WORKBENCH_CATALOG,
  ...RU_GIT_CATALOG,
  ...RU_CLONE_CATALOG,
  ...RU_HOSTING_CATALOG,
  ...RU_COMPARE_CATALOG,
  ...RU_NOTEBOOK_CATALOG,
  ...RU_SETTINGS_CATALOG,
  ...RU_THEME_STUDIO_CATALOG,
};
