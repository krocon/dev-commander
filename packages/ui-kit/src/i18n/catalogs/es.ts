import { I18nCatalog } from '../i18n.models';
import { ES_ACTIONS_CATALOG } from './es-actions';
import { ES_BOOKMARKS_CATALOG } from './es-bookmarks';
import { ES_CLONE_CATALOG } from './es-clone';
import { ES_COMPARE_CATALOG } from './es-compare';
import { ES_CORE_CATALOG } from './es-core';
import { ES_GIT_CATALOG } from './es-git';
import { ES_HOSTING_CATALOG } from './es-hosting';
import { ES_NOTEBOOK_CATALOG } from './es-notebook';
import { ES_SETTINGS_CATALOG } from './es-settings';
import { ES_THEME_STUDIO_CATALOG } from './es-theme-studio';
import { ES_WORKBENCH_CATALOG } from './es-workbench';

export const ES_CATALOG: I18nCatalog = {
  ...ES_CORE_CATALOG,
  ...ES_ACTIONS_CATALOG,
  ...ES_BOOKMARKS_CATALOG,
  ...ES_WORKBENCH_CATALOG,
  ...ES_GIT_CATALOG,
  ...ES_CLONE_CATALOG,
  ...ES_HOSTING_CATALOG,
  ...ES_COMPARE_CATALOG,
  ...ES_NOTEBOOK_CATALOG,
  ...ES_SETTINGS_CATALOG,
  ...ES_THEME_STUDIO_CATALOG,
};
