import {
  ApplicationConfig,
  inject,
  provideAppInitializer,
  provideBrowserGlobalErrorListeners,
} from '@angular/core';
import { DIFF_BACKEND_API } from '@dev-commander/file-compare/token';
import { GIT_BACKEND_API } from '@dev-commander/git-browser/token';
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
  EXTENSION_HOST_BACKEND_API,
  EXTENSIONS_BACKEND_API,
  HTTP_CLIENT_BACKEND_API,
  IdeSettingsDocument,
  LSP_BACKEND_API,
  MARKETPLACE_BACKEND_API,
  PRODUCTIVITY_BACKEND_API,
  PROFILER_BACKEND_API,
  RELEASE_TRUST_BACKEND_API,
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
import { SHELL_BACKEND_API } from '@dev-commander/shell-console/token';
import { EDITOR_INTELLIGENCE_PROVIDER } from '@dev-commander/super-editor/core';
import { EDITOR_BACKEND_API } from '@dev-commander/super-editor/token';
import { createEditorBackend } from '@dev-commander/tauri-adapters/editor';
import { isDesktopRuntime } from '@dev-commander/tauri-adapters/ipc';
import {
  APPEARANCE_PERSISTENCE,
  AppearancePersistenceAdapter,
  KEYMAP_PERSISTENCE,
  KeymapPersistenceAdapter,
  LAYOUT_PERSISTENCE,
  LayoutPersistenceAdapter,
  createLazyBackendProxy,
} from '@dev-commander/ui-kit';
import {
  createWorkspaceBackend,
  createWorkspacePackagesBackend,
  createWorkspaceSearchBackend,
} from './core/backend/domains/workspace-backend';
import { IdeBackendApi } from './core/backend/ide-backend.api';
import { LspEditorIntelligenceProvider } from './core/backend/lsp-intelligence.provider';

function lazyDesktopBackend<T extends object>(
  loader: () => Promise<T | null>,
  staticProps?: Partial<Record<keyof T, unknown>>,
): T | null {
  return isDesktopRuntime()
    ? createLazyBackendProxy<T>(() => loader().then((b) => b as T), staticProps)
    : null;
}

function lazyBackend<T extends object>(
  loader: () => Promise<T>,
  staticProps?: Partial<Record<keyof T, unknown>>,
): T {
  return createLazyBackendProxy<T>(loader, staticProps);
}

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
    {
      provide: GIT_BACKEND_API,
      useFactory: () =>
        lazyBackend(
          () => import('@dev-commander/tauri-adapters/git').then((m) => m.createGitBackend()),
          { isDesktopLive: isDesktopRuntime() },
        ),
    },
    {
      provide: SHELL_BACKEND_API,
      useFactory: () =>
        lazyBackend(() =>
          import('@dev-commander/tauri-adapters/shell').then((m) => m.createShellBackend()),
        ),
    },
    {
      provide: DIFF_BACKEND_API,
      useFactory: () =>
        lazyBackend(
          () => import('@dev-commander/tauri-adapters/diff').then((m) => m.createDiffBackend()),
          { isDesktopLive: isDesktopRuntime() },
        ),
    },
    { provide: WORKSPACE_SEARCH_API, useFactory: createWorkspaceSearchBackend },
    { provide: WORKSPACE_PACKAGES_API, useFactory: createWorkspacePackagesBackend },
    {
      provide: DOCKER_BACKEND_API,
      useFactory: () =>
        lazyBackend(
          () =>
            import('./core/backend/domains/docker-backend').then((m) => m.createDockerBackend()),
          { isBrowserFake: !isDesktopRuntime() },
        ),
    },
    {
      provide: LSP_BACKEND_API,
      useFactory: () =>
        lazyBackend(
          () => import('./core/backend/domains/lsp-backend').then((m) => m.createLspBackend()),
          { isDesktopLive: isDesktopRuntime() },
        ),
    },
    {
      provide: DATABASE_BACKEND_API,
      useFactory: () =>
        lazyBackend(
          () =>
            import('./core/backend/domains/database-backend').then((m) =>
              m.createDatabaseBackend(),
            ),
          { isBrowserFake: !isDesktopRuntime() },
        ),
    },
    {
      provide: AI_BACKEND_API,
      useFactory: () =>
        lazyBackend(
          () => import('./core/backend/domains/ai-backend').then((m) => m.createAiBackend()),
          isDesktopRuntime()
            ? undefined
            : {
                saveProviders: undefined,
                startMcpServer: undefined,
                stopMcpServer: undefined,
                listMcpStatuses: undefined,
                listMcpTools: undefined,
                callMcpTool: undefined,
                listMcpResources: undefined,
                readMcpResource: undefined,
                listMcpPrompts: undefined,
                getMcpPrompt: undefined,
                subscribeMcpClientEvents: undefined,
                respondMcpElicitation: undefined,
                startMcpOAuth: undefined,
                logoutMcpOAuth: undefined,
                discoverProjectMcpServers: undefined,
                approveProjectMcpServer: undefined,
                scanExternalMcpImports: undefined,
                importExternalMcpServers: undefined,
                startIdeMcpServer: undefined,
                stopIdeMcpServer: undefined,
                setIdeMcpServerWriteTools: undefined,
                subscribeIdeMcpServerEvents: undefined,
                getIdeMcpServerCallLog: undefined,
                respondIdeMcpApproval: undefined,
              },
        ),
    },
    {
      provide: AI_AGENT_BACKEND_API,
      useFactory: () =>
        lazyDesktopBackend(() =>
          import('./core/backend/domains/ai-agent-backend').then((m) => m.createAiAgentBackend()),
        ),
    },
    {
      provide: AGENT_SESSIONS_BACKEND_API,
      useFactory: () =>
        lazyDesktopBackend(() =>
          import('./core/backend/domains/ai-agent-backend').then((m) =>
            m.createAgentSessionsBackend(),
          ),
        ),
    },
    {
      provide: DEBUG_BACKEND_API,
      useFactory: () =>
        lazyDesktopBackend(
          () => import('./core/backend/domains/debug-backend').then((m) => m.createDebugBackend()),
          { isBrowserFake: false },
        ),
    },
    {
      provide: TEST_BACKEND_API,
      useFactory: () =>
        lazyDesktopBackend(
          () => import('./core/backend/domains/test-backend').then((m) => m.createTestBackend()),
          { isBrowserFake: false },
        ),
    },
    {
      provide: HTTP_CLIENT_BACKEND_API,
      useFactory: () =>
        lazyDesktopBackend(
          () =>
            import('./core/backend/domains/http-client-backend').then((m) =>
              m.createHttpClientBackend(),
            ),
          { isBrowserFake: false },
        ),
    },
    {
      provide: EXTENSION_HOST_BACKEND_API,
      useFactory: () =>
        lazyBackend(() =>
          import('./core/backend/domains/extension-host-backend').then((m) =>
            m.createExtensionHostBackend(),
          ),
        ),
    },
    {
      provide: EXTENSIONS_BACKEND_API,
      useFactory: () =>
        lazyBackend(() =>
          import('./core/backend/domains/extensions-backend').then((m) =>
            m.createExtensionsBackend(),
          ),
        ),
    },
    {
      provide: SECURITY_CENTER_BACKEND_API,
      useFactory: () =>
        lazyDesktopBackend(() =>
          import('./core/backend/domains/security-backend').then((m) =>
            m.createSecurityCenterBackend(),
          ),
        ),
    },
    {
      provide: CODE_ANALYSIS_BACKEND_API,
      useFactory: () =>
        lazyDesktopBackend(() =>
          import('./core/backend/domains/analysis-arch-backend').then((m) =>
            m.createCodeAnalysisBackend(),
          ),
        ),
    },
    {
      provide: ARCHITECTURE_BACKEND_API,
      useFactory: () =>
        lazyDesktopBackend(() =>
          import('./core/backend/domains/analysis-arch-backend').then((m) =>
            m.createArchitectureBackend(),
          ),
        ),
    },
    {
      provide: PRODUCTIVITY_BACKEND_API,
      useFactory: () =>
        lazyDesktopBackend(() =>
          import('./core/backend/domains/productivity-services-backend').then((m) =>
            m.createProductivityBackend(),
          ),
        ),
    },
    {
      provide: WORKBENCH_SERVICES_BACKEND_API,
      useFactory: () =>
        lazyDesktopBackend(() =>
          import('./core/backend/domains/productivity-services-backend').then((m) =>
            m.createWorkbenchServicesBackend(),
          ),
        ),
    },
    {
      provide: WEB_STUDIO_BACKEND_API,
      useFactory: () =>
        lazyDesktopBackend(() =>
          import('./core/backend/domains/web-profiler-backend').then((m) =>
            m.createWebStudioBackend(),
          ),
        ),
    },
    {
      provide: PROFILER_BACKEND_API,
      useFactory: () =>
        lazyDesktopBackend(() =>
          import('./core/backend/domains/web-profiler-backend').then((m) =>
            m.createProfilerBackend(),
          ),
        ),
    },
    {
      provide: MARKETPLACE_BACKEND_API,
      useFactory: () =>
        lazyDesktopBackend(() =>
          import('./core/backend/domains/marketplace-backend').then((m) =>
            m.createMarketplaceBackend(),
          ),
        ),
    },
    {
      provide: REMOTE_K8S_BACKEND_API,
      useFactory: () =>
        lazyDesktopBackend(() =>
          import('./core/backend/domains/remote-k8s-backend').then((m) =>
            m.createRemoteK8sBackend(),
          ),
        ),
    },
    {
      provide: COLLAB_BACKEND_API,
      useFactory: () =>
        lazyDesktopBackend(() =>
          import('./core/backend/domains/collab-backend').then((m) => m.createCollabBackend()),
        ),
    },
    {
      provide: RELEASE_TRUST_BACKEND_API,
      useFactory: () =>
        lazyDesktopBackend(() =>
          import('./core/backend/domains/release-backend').then((m) =>
            m.createReleaseTrustBackend(),
          ),
        ),
    },
  ],
};
