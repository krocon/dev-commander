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
  SYNC_ONBOARDING_BACKEND_API,
  TEST_BACKEND_API,
  WEB_STUDIO_BACKEND_API,
  WORKBENCH_SERVICES_BACKEND_API,
  WORKSPACE_BACKEND_API,
  WORKSPACE_PACKAGES_API,
  WORKSPACE_SEARCH_API,
} from '@dev-commander/ide-workbench/tokens';
import { SHELL_BACKEND_API } from '@dev-commander/shell-console/token';
import {
  EDITOR_INTELLIGENCE_PROVIDER,
  EDITOR_SYSTEM_CLIPBOARD,
} from '@dev-commander/super-editor/core';
import { TauriClipboardBackend } from '@dev-commander/tauri-adapters/clipboard';
import { EDITOR_BACKEND_API } from '@dev-commander/super-editor/token';
import { NOTEBOOK_BACKEND_API } from '@dev-commander/super-editor/notebook-token';
import { createEditorBackend } from '@dev-commander/tauri-adapters/editor';
import { isDesktopRuntime, registerIpcErrorFormatter } from '@dev-commander/tauri-adapters/ipc';
import {
  APPEARANCE_PERSISTENCE,
  AppearancePersistenceAdapter,
  I18N_BACKEND_BRIDGE,
  I18nBackendBridge,
  I18nService,
  KEYMAP_PERSISTENCE,
  KeymapPersistenceAdapter,
  LAZY_STYLESHEETS,
  LAYOUT_PERSISTENCE,
  LayoutPersistenceAdapter,
  ThemeService,
  USER_THEMES_PERSISTENCE,
  createLazyBackendProxy,
} from '@dev-commander/ui-kit';
import {
  createWorkspaceBackend,
  createWorkspacePackagesBackend,
  createWorkspaceSearchBackend,
} from './core/backend/domains/workspace-backend';
import { IdeBackendApi } from './core/backend/ide-backend.api';
import { createUserThemesPersistence } from './core/backend/user-themes.persistence';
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
    {
      provide: LAZY_STYLESHEETS,
      useValue: {
        'guiexpert-table': 'guiexpert-table.css',
        xterm: 'xterm.css',
      },
    },
    provideAppInitializer(async () => {
      // Instantiate and await SettingsStoreService hydration + lazy i18n catalog loading
      // during bootstrap so saved themes, keymaps, and active UI language apply before paint.
      const store = inject(SettingsStoreService);
      const themeService = inject(ThemeService);
      const i18n = inject(I18nService);
      registerIpcErrorFormatter((err) => i18n.formatBackendError(err));
      await Promise.all([
        store.hydrationComplete.catch(() => undefined),
        i18n.init().catch(() => undefined),
      ]);
      const savedLocale = themeService.preferences().locale;
      if (savedLocale && savedLocale !== i18n.localePreference()) {
        await i18n.hydratePreference(savedLocale).catch(() => undefined);
      }
    }),
    {
      provide: I18N_BACKEND_BRIDGE,
      useFactory: (): I18nBackendBridge => {
        const themeService = inject(ThemeService);
        return {
          detectOsLocale: async () => {
            const mod = await import('./core/backend/domains/sync-onboarding-backend');
            return mod.createI18nBackendBridge().detectOsLocale();
          },
          setNativeMenuLocale: async (locale) => {
            const mod = await import('./core/backend/domains/sync-onboarding-backend');
            return mod.createI18nBackendBridge().setNativeMenuLocale(locale);
          },
          onLocalePreferenceChanged: (pref) => {
            themeService.setLocale(pref);
          },
        };
      },
    },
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
    { provide: USER_THEMES_PERSISTENCE, useFactory: createUserThemesPersistence },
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
    // Prompt 036: honest clipboard read (native `clipboard_read_text` on desktop).
    { provide: EDITOR_SYSTEM_CLIPBOARD, useFactory: () => new TauriClipboardBackend() },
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
    {
      provide: SYNC_ONBOARDING_BACKEND_API,
      useFactory: () =>
        lazyDesktopBackend(() =>
          import('./core/backend/domains/sync-onboarding-backend').then((m) =>
            m.createSyncOnboardingBackend(),
          ),
        ),
    },
    {
      provide: NOTEBOOK_BACKEND_API,
      useFactory: () =>
        lazyDesktopBackend(
          () =>
            import('./core/backend/domains/notebook-backend').then(
              (m) => new m.TauriNotebookBackend(),
            ),
          { isBrowserFake: false },
        ),
    },
  ],
};
