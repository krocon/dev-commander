import {
  ApplicationConfig,
  inject,
  provideAppInitializer,
  provideBrowserGlobalErrorListeners,
} from '@angular/core';
import { DIFF_BACKEND_API } from '@dev-commander/file-compare/backend';
import { GIT_BACKEND_API } from '@dev-commander/git-browser/backend';
import {
  AGENT_SESSIONS_BACKEND_API,
  AI_AGENT_BACKEND_API,
  AI_BACKEND_API,
  ARCHITECTURE_BACKEND_API,
  CODE_ANALYSIS_BACKEND_API,
  COLLAB_BACKEND_API,
  DATABASE_BACKEND_API,
  DEBUG_BACKEND_API,
  DOCKER_BACKEND_API,
  EXTENSIONS_BACKEND_API,
  HTTP_CLIENT_BACKEND_API,
  IdeSettingsDocument,
  LSP_BACKEND_API,
  MARKETPLACE_BACKEND_API,
  PRODUCTIVITY_BACKEND_API,
  PROFILER_BACKEND_API,
  REMOTE_K8S_BACKEND_API,
  SECURITY_CENTER_BACKEND_API,
  SETTINGS_PERSISTENCE,
  SettingsPersistenceAdapter,
  SettingsStoreService,
  TEST_BACKEND_API,
  WEB_STUDIO_BACKEND_API,
  WORKBENCH_SERVICES_BACKEND_API,
  WORKSPACE_BACKEND_API,
  WORKSPACE_PACKAGES_API,
  WORKSPACE_SEARCH_API,
} from '@dev-commander/ide-workbench/tokens';
import { SHELL_BACKEND_API } from '@dev-commander/shell-console/backend';
import { EDITOR_BACKEND_API, EDITOR_INTELLIGENCE_PROVIDER } from '@dev-commander/super-editor';
import {
  APPEARANCE_PERSISTENCE,
  AppearancePersistenceAdapter,
  KEYMAP_PERSISTENCE,
  KeymapPersistenceAdapter,
  LAYOUT_PERSISTENCE,
  LayoutPersistenceAdapter,
} from '@dev-commander/ui-kit';
import { IdeBackendApi } from './core/backend/ide-backend.api';
import { LspEditorIntelligenceProvider } from './core/backend/lsp-intelligence.provider';
import {
  createAgentSessionsBackend,
  createAiAgentBackend,
  createAiBackend,
  createArchitectureBackend,
  createCodeAnalysisBackend,
  createCollabBackend,
  createDatabaseBackend,
  createDebugBackend,
  createDiffBackend,
  createDockerBackend,
  createEditorBackend,
  createExtensionsBackend,
  createGitBackend,
  createHttpClientBackend,
  createLspBackend,
  createMarketplaceBackend,
  createProductivityBackend,
  createProfilerBackend,
  createRemoteK8sBackend,
  createSecurityCenterBackend,
  createShellBackend,
  createTestBackend,
  createWebStudioBackend,
  createWorkbenchServicesBackend,
  createWorkspaceBackend,
  createWorkspacePackagesBackend,
  createWorkspaceSearchBackend,
} from './core/backend/tauri-domain-backends';

export const appConfig: ApplicationConfig = {
  providers: [
    provideBrowserGlobalErrorListeners(),
    provideAppInitializer(() => {
      // Instantiate and await SettingsStoreService hydration during bootstrap so saved
      // UI & Editor themes, DOM attributes, keymap overrides, and syntax tokens apply
      // deterministically on startup without a save/load race.
      const store = inject(SettingsStoreService);
      return store.hydrationComplete.catch(() => undefined);
    }),
    {
      provide: APPEARANCE_PERSISTENCE,
      useFactory: (): AppearancePersistenceAdapter => {
        const api = inject(IdeBackendApi);
        return {
          load: async () => (api.isDesktop ? api.loadAppearanceSettings() : null),
          save: async (prefs) => {
            if (api.isDesktop) {
              await api.saveAppearanceSettings(prefs);
            }
          },
        };
      },
    },
    {
      provide: LAYOUT_PERSISTENCE,
      useFactory: (): LayoutPersistenceAdapter => {
        const api = inject(IdeBackendApi);
        return {
          load: async () => (api.isDesktop ? api.loadWorkspaceLayout() : null),
          save: async (layout) => {
            if (api.isDesktop) {
              await api.saveWorkspaceLayout(layout);
            }
          },
        };
      },
    },
    {
      provide: KEYMAP_PERSISTENCE,
      useFactory: (): KeymapPersistenceAdapter => {
        const api = inject(IdeBackendApi);
        return {
          load: async () => (api.isDesktop ? api.loadKeymapConfig() : null),
          save: async (cfg) => {
            if (api.isDesktop) {
              await api.saveKeymapConfig(cfg);
            }
          },
        };
      },
    },
    {
      provide: SETTINGS_PERSISTENCE,
      useFactory: (): SettingsPersistenceAdapter => {
        const api = inject(IdeBackendApi);
        return {
          load: async () => {
            if (!api.isDesktop) {
              return null;
            }
            const raw = await api.loadIdeSettingsDoc();
            if (!raw) {
              return null;
            }
            try {
              return JSON.parse(raw) as Partial<IdeSettingsDocument>;
            } catch {
              return null;
            }
          },
          save: async (settings) => {
            if (api.isDesktop) {
              await api.saveIdeSettingsDoc(JSON.stringify(settings, null, 2));
            }
          },
        };
      },
    },
    { provide: WORKSPACE_BACKEND_API, useFactory: createWorkspaceBackend },
    { provide: EDITOR_BACKEND_API, useFactory: createEditorBackend },
    { provide: EDITOR_INTELLIGENCE_PROVIDER, useClass: LspEditorIntelligenceProvider },
    { provide: GIT_BACKEND_API, useFactory: createGitBackend },
    { provide: SHELL_BACKEND_API, useFactory: createShellBackend },
    { provide: DIFF_BACKEND_API, useFactory: createDiffBackend },
    { provide: WORKSPACE_SEARCH_API, useFactory: createWorkspaceSearchBackend },
    { provide: WORKSPACE_PACKAGES_API, useFactory: createWorkspacePackagesBackend },
    { provide: DOCKER_BACKEND_API, useFactory: createDockerBackend },
    { provide: LSP_BACKEND_API, useFactory: createLspBackend },
    { provide: DATABASE_BACKEND_API, useFactory: createDatabaseBackend },
    { provide: AI_BACKEND_API, useFactory: createAiBackend },
    { provide: AI_AGENT_BACKEND_API, useFactory: createAiAgentBackend },
    { provide: AGENT_SESSIONS_BACKEND_API, useFactory: createAgentSessionsBackend },
    { provide: DEBUG_BACKEND_API, useFactory: createDebugBackend },
    { provide: TEST_BACKEND_API, useFactory: createTestBackend },
    { provide: HTTP_CLIENT_BACKEND_API, useFactory: createHttpClientBackend },
    { provide: EXTENSIONS_BACKEND_API, useFactory: createExtensionsBackend },
    { provide: SECURITY_CENTER_BACKEND_API, useFactory: createSecurityCenterBackend },
    { provide: CODE_ANALYSIS_BACKEND_API, useFactory: createCodeAnalysisBackend },
    { provide: ARCHITECTURE_BACKEND_API, useFactory: createArchitectureBackend },
    { provide: PRODUCTIVITY_BACKEND_API, useFactory: createProductivityBackend },
    { provide: WORKBENCH_SERVICES_BACKEND_API, useFactory: createWorkbenchServicesBackend },
    { provide: WEB_STUDIO_BACKEND_API, useFactory: createWebStudioBackend },
    { provide: PROFILER_BACKEND_API, useFactory: createProfilerBackend },
    { provide: MARKETPLACE_BACKEND_API, useFactory: createMarketplaceBackend },
    { provide: REMOTE_K8S_BACKEND_API, useFactory: createRemoteK8sBackend },
    { provide: COLLAB_BACKEND_API, useFactory: createCollabBackend },
  ],
};
