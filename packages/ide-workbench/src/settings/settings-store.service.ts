import { DOCUMENT, DestroyRef, Injectable, computed, inject, signal } from '@angular/core';
import {
  KeyboardDispatcherService,
  ThemeService,
  findThemeById,
  resolveThemeId,
  normalizeChord,
} from '@dev-commander/ui-kit';
import {
  AppearanceSettings,
  BuildDeploymentSettings,
  COLOR_SCHEME_TOKEN_CSS_VARS,
  CodeCompletionSettings,
  ColorSchemeOverrideDocument,
  ColorTokenStyleOverride,
  CustomColorScheme,
  DirectoriesSettings,
  EditorAppearanceSettings,
  EditorGeneralSettings,
  IdeSettingsDocument,
  JavaLanguageSettings,
  KeymapSettings,
  LanguagesAndToolsSettings,
  PythonLanguageSettings,
  VCS_FILE_STATUS_COLORS,
  VcsFileStatusColorKey,
  VersionControlSettings,
  areSettingsEqual,
  cloneIdeSettings,
  createDefaultIdeSettings,
} from './settings.models';
import {
  clamp,
  sanitizeFileStatusColors,
  sanitizeHexColor,
  sanitizeTokenStyle,
} from './settings-sanitize.helper';
import {
  SETTINGS_PERSISTENCE,
  SETTINGS_STORAGE_KEY,
  SettingsImportResult,
  SettingsPersistenceAdapter,
  mergeWithDefaults,
} from './settings-merge.helper';

export type { SettingsImportResult, SettingsPersistenceAdapter };
export { SETTINGS_PERSISTENCE };

@Injectable({ providedIn: 'root' })
export class SettingsStoreService {
  private readonly document = inject(DOCUMENT);
  private readonly destroyRef = inject(DestroyRef);
  private readonly themeService = inject(ThemeService);
  private readonly keyboardDispatcher = inject(KeyboardDispatcherService);
  private readonly persistence = inject(SETTINGS_PERSISTENCE, { optional: true });

  private readonly committedState = signal<IdeSettingsDocument>(this.loadInitialDocument());
  private readonly draftState = signal<IdeSettingsDocument>(
    cloneIdeSettings(this.committedState()),
  );
  private readonly editingState = signal<boolean>(false);
  private readonly lastErrorState = signal<string | null>(null);
  private userCommitted = false;
  readonly hydrationComplete: Promise<void>;

  readonly committed = this.committedState.asReadonly();
  readonly draft = this.draftState.asReadonly();
  readonly editing = this.editingState.asReadonly();
  readonly lastError = this.lastErrorState.asReadonly();
  readonly isDirty = computed(() => !areSettingsEqual(this.committedState(), this.draftState()));

  constructor() {
    this.applyDomAndThemeState(this.committedState(), false, false);
    this.hydrationComplete = this.hydrateFromPersistence();

    // Synchronously keep ide_settings.json & committed state aligned whenever ThemeService
    // is mutated directly from the toolbar dropdown, command palette, or shortcuts outside Settings.
    const unsubscribe = this.themeService.onUserMutation(() => {
      if (this.editingState()) {
        return;
      }
      const synced = this.syncCommittedFromRuntimeServices(this.committedState());
      this.userCommitted = true;
      this.committedState.set(synced);
      this.draftState.set(cloneIdeSettings(synced));
      this.persistDocument(synced);
    });
    this.destroyRef.onDestroy(unsubscribe);
  }

  /**
   * Starts a transactional edit session by synchronizing committed state with
   * any external theme/keymap updates and cloning it into the mutable draft.
   */
  beginEdit(): void {
    const syncedCommitted = this.syncCommittedFromRuntimeServices(this.committedState());
    this.committedState.set(syncedCommitted);
    this.draftState.set(cloneIdeSettings(syncedCommitted));
    this.editingState.set(true);
    this.lastErrorState.set(null);
  }

  /**
   * Commits the current draft into the persistent committed snapshot while
   * keeping the dialog open for additional edits.
   */
  apply(): IdeSettingsDocument {
    const nextCommitted = cloneIdeSettings(this.draftState());
    this.userCommitted = true;
    this.committedState.set(nextCommitted);
    this.draftState.set(cloneIdeSettings(nextCommitted));
    this.applyDomAndThemeState(nextCommitted, true, true);
    this.persistDocument(nextCommitted);
    this.lastErrorState.set(null);
    return nextCommitted;
  }

  /**
   * Commits the draft and finishes the editing transaction.
   */
  commitAndClose(): IdeSettingsDocument {
    const committed = this.apply();
    this.editingState.set(false);
    return committed;
  }

  /**
   * Reverts draft and all live runtime previews (ThemeService, DOM tokens,
   * KeyboardDispatcherService) cleanly back to the committed snapshot.
   */
  cancel(): void {
    const baseline = cloneIdeSettings(this.committedState());
    this.draftState.set(baseline);
    this.applyDomAndThemeState(baseline, true, false);
    this.editingState.set(false);
    this.lastErrorState.set(null);
  }

  /**
   * A change that is final at once, also while the settings are open: "Cancel" there keeps it.
   * Used for the themes of the user, which are saved outside of this document.
   */
  commitNow(updater: (prev: IdeSettingsDocument) => IdeSettingsDocument): void {
    const committed = updater(
      this.editingState()
        ? this.committedState()
        : this.syncCommittedFromRuntimeServices(this.committedState()),
    );
    this.userCommitted = true;
    this.committedState.set(committed);
    this.draftState.set(
      this.editingState() ? updater(this.draftState()) : cloneIdeSettings(committed),
    );
    this.applyDomAndThemeState(committed, true, true);
    if (this.editingState()) {
      this.applyDomAndThemeState(this.draftState(), true, false);
    }
    this.persistDocument(committed);
  }

  updateDraft(updater: (prev: IdeSettingsDocument) => IdeSettingsDocument): void {
    const next = updater(this.draftState());
    this.draftState.set(next);
    this.applyDomAndThemeState(next, true, false);
  }

  patchAppearance(patch: Partial<AppearanceSettings>): void {
    this.updateDraft((prev) => {
      const resolvedStripeStyle =
        patch.toolWindowStripeStyle !== undefined
          ? patch.toolWindowStripeStyle
          : patch.showToolWindowNames !== undefined
            ? patch.showToolWindowNames
              ? 'iconsAndLabels'
              : 'iconsOnly'
            : prev.appearance.toolWindowStripeStyle;
      const resolvedShowToolWindowNames =
        patch.showToolWindowNames !== undefined && patch.toolWindowStripeStyle === undefined
          ? patch.showToolWindowNames
          : resolvedStripeStyle === 'iconsAndLabels';
      const merged: AppearanceSettings = {
        ...prev.appearance,
        ...patch,
        toolWindowStripeStyle: resolvedStripeStyle,
        showToolWindowNames: resolvedShowToolWindowNames,
      };
      const resolvedIdeTheme = resolveThemeId(merged.ideThemeId);
      const linkEditor = merged.linkEditorToIdeTheme;
      const resolvedEditorScheme = linkEditor
        ? resolvedIdeTheme
        : resolveThemeId(merged.editorSchemeId);

      const nextAppearance: AppearanceSettings = {
        ...merged,
        ideThemeId: resolvedIdeTheme,
        editorSchemeId: resolvedEditorScheme,
        uiZoom: Math.round(clamp(merged.uiZoom, 80, 150)),
        customUiFontSize: Math.round(clamp(merged.customUiFontSize, 10, 24)),
        projectAccentColor: sanitizeHexColor(merged.projectAccentColor),
      };

      const isCustomActive = Boolean(
        prev.colorSchemeOverrides.customSchemes[prev.colorSchemeOverrides.activeSchemeName],
      );
      const schemeChanged =
        patch.editorSchemeId !== undefined ||
        patch.ideThemeId !== undefined ||
        patch.linkEditorToIdeTheme !== undefined;
      const nextColorScheme: ColorSchemeOverrideDocument = schemeChanged
        ? {
            ...prev.colorSchemeOverrides,
            baseSchemeId: resolvedEditorScheme,
            activeSchemeName: isCustomActive
              ? prev.colorSchemeOverrides.activeSchemeName
              : `${findThemeById(resolvedEditorScheme).name} (Default)`,
          }
        : prev.colorSchemeOverrides;

      return {
        ...prev,
        appearance: nextAppearance,
        colorSchemeOverrides: nextColorScheme,
      };
    });
  }

  patchKeymap(patch: Partial<KeymapSettings>): void {
    this.updateDraft((prev) => ({
      ...prev,
      keymap: {
        ...prev.keymap,
        ...patch,
        overrides: patch.overrides ? { ...patch.overrides } : { ...prev.keymap.overrides },
      },
    }));
  }

  setKeymapOverride(actionId: string, shortcut: string): void {
    const normalized = normalizeChord(shortcut);
    this.updateDraft((prev) => ({
      ...prev,
      keymap: {
        ...prev.keymap,
        overrides: {
          ...prev.keymap.overrides,
          [actionId]: normalized,
        },
      },
    }));
  }

  clearKeymapOverride(actionId: string): void {
    this.updateDraft((prev) => {
      const nextOverrides = { ...prev.keymap.overrides };
      delete nextOverrides[actionId];
      return {
        ...prev,
        keymap: {
          ...prev.keymap,
          overrides: nextOverrides,
        },
      };
    });
  }

  resetKeymapOverrides(): void {
    this.updateDraft((prev) => ({
      ...prev,
      keymap: {
        ...prev.keymap,
        overrides: {},
      },
    }));
  }

  patchEditorGeneral(patch: Partial<EditorGeneralSettings>): void {
    this.updateDraft((prev) => ({
      ...prev,
      editorGeneral: {
        ...prev.editorGeneral,
        ...patch,
        softWrapAdditionalIndent: Math.round(
          clamp(
            patch.softWrapAdditionalIndent ?? prev.editorGeneral.softWrapAdditionalIndent,
            0,
            16,
          ),
        ),
        scrollOffsetVertical: Math.round(
          clamp(patch.scrollOffsetVertical ?? prev.editorGeneral.scrollOffsetVertical, 0, 20),
        ),
        scrollJumpVertical: Math.round(
          clamp(patch.scrollJumpVertical ?? prev.editorGeneral.scrollJumpVertical, 0, 20),
        ),
        scrollOffsetHorizontal: Math.round(
          clamp(patch.scrollOffsetHorizontal ?? prev.editorGeneral.scrollOffsetHorizontal, 0, 40),
        ),
        scrollJumpHorizontal: Math.round(
          clamp(patch.scrollJumpHorizontal ?? prev.editorGeneral.scrollJumpHorizontal, 0, 40),
        ),
      },
    }));
  }

  patchCodeCompletion(patch: Partial<CodeCompletionSettings>): void {
    this.updateDraft((prev) => ({
      ...prev,
      codeCompletion: {
        ...prev.codeCompletion,
        ...patch,
        autoPopupDelayMs: Math.round(
          clamp(patch.autoPopupDelayMs ?? prev.codeCompletion.autoPopupDelayMs, 0, 500),
        ),
        inlineCompletionDelayMs: Math.round(
          clamp(
            patch.inlineCompletionDelayMs ?? prev.codeCompletion.inlineCompletionDelayMs,
            50,
            1000,
          ),
        ),
        localFimBaseUrl:
          (patch.localFimBaseUrl ?? prev.codeCompletion.localFimBaseUrl).trim() ||
          'http://127.0.0.1:11434',
        localFimModel: (patch.localFimModel ?? prev.codeCompletion.localFimModel).trim(),
        disabledPostfixIds: patch.disabledPostfixIds
          ? Array.from(new Set(patch.disabledPostfixIds))
          : prev.codeCompletion.disabledPostfixIds,
      },
    }));
  }

  patchPythonLanguage(patch: Partial<PythonLanguageSettings>): void {
    this.updateDraft((prev) => ({
      ...prev,
      pythonLanguage: {
        ...prev.pythonLanguage,
        ...patch,
        interpreterPath: (patch.interpreterPath ?? prev.pythonLanguage.interpreterPath).trim(),
      },
    }));
  }

  patchJavaLanguage(patch: Partial<JavaLanguageSettings>): void {
    this.updateDraft((prev) => ({
      ...prev,
      javaLanguage: {
        ...prev.javaLanguage,
        ...patch,
        javaHome: (patch.javaHome ?? prev.javaLanguage.javaHome).trim(),
        jdtlsPath: (patch.jdtlsPath ?? prev.javaLanguage.jdtlsPath).trim(),
      },
    }));
  }

  patchEditorAppearance(patch: Partial<EditorAppearanceSettings>): void {
    this.updateDraft((prev) => ({
      ...prev,
      editorAppearance: {
        ...prev.editorAppearance,
        ...patch,
        caretBlinkMs: Math.round(
          clamp(patch.caretBlinkMs ?? prev.editorAppearance.caretBlinkMs, 100, 2000),
        ),
        hardWrapColumn: Math.round(
          clamp(patch.hardWrapColumn ?? prev.editorAppearance.hardWrapColumn, 40, 240),
        ),
        tagTreeLevels: Math.round(
          clamp(patch.tagTreeLevels ?? prev.editorAppearance.tagTreeLevels, 1, 6),
        ),
        tagTreeOpacity: Number(
          clamp(patch.tagTreeOpacity ?? prev.editorAppearance.tagTreeOpacity, 0.05, 1).toFixed(2),
        ),
      },
    }));
  }

  setColorTokenOverride(tokenId: string, style: ColorTokenStyleOverride): void {
    const cleanStyle = sanitizeTokenStyle(style);
    this.updateDraft((prev) => {
      const nextOverrides = {
        ...prev.colorSchemeOverrides.tokenOverrides,
        [tokenId]: cleanStyle,
      };
      const activeName = prev.colorSchemeOverrides.activeSchemeName;
      const customSchemes = { ...prev.colorSchemeOverrides.customSchemes };
      if (customSchemes[activeName]) {
        customSchemes[activeName] = {
          ...customSchemes[activeName],
          tokenOverrides: nextOverrides,
        };
      }
      return {
        ...prev,
        colorSchemeOverrides: {
          ...prev.colorSchemeOverrides,
          customSchemes,
          tokenOverrides: nextOverrides,
        },
      };
    });
  }

  resetColorTokenOverride(tokenId: string): void {
    this.updateDraft((prev) => {
      const nextOverrides = { ...prev.colorSchemeOverrides.tokenOverrides };
      delete nextOverrides[tokenId];
      const activeName = prev.colorSchemeOverrides.activeSchemeName;
      const customSchemes = { ...prev.colorSchemeOverrides.customSchemes };
      if (customSchemes[activeName]) {
        customSchemes[activeName] = {
          ...customSchemes[activeName],
          tokenOverrides: nextOverrides,
        };
      }
      return {
        ...prev,
        colorSchemeOverrides: {
          ...prev.colorSchemeOverrides,
          customSchemes,
          tokenOverrides: nextOverrides,
        },
      };
    });
  }

  duplicateColorScheme(name: string): void {
    const cleanName = name.trim();
    if (!cleanName) {
      return;
    }
    this.updateDraft((prev) => {
      const copyOverrides: Record<string, ColorTokenStyleOverride> = {};
      for (const [k, v] of Object.entries(prev.colorSchemeOverrides.tokenOverrides)) {
        copyOverrides[k] = { ...v };
      }
      const nextCustom: CustomColorScheme = {
        name: cleanName,
        baseSchemeId: prev.colorSchemeOverrides.baseSchemeId,
        tokenOverrides: copyOverrides,
      };
      return {
        ...prev,
        colorSchemeOverrides: {
          ...prev.colorSchemeOverrides,
          activeSchemeName: cleanName,
          customSchemes: {
            ...prev.colorSchemeOverrides.customSchemes,
            [cleanName]: nextCustom,
          },
          tokenOverrides: copyOverrides,
        },
      };
    });
  }

  renameColorScheme(newName: string): void {
    const cleanName = newName.trim();
    if (!cleanName) {
      return;
    }
    this.updateDraft((prev) => {
      const oldName = prev.colorSchemeOverrides.activeSchemeName;
      const nextCustomSchemes = { ...prev.colorSchemeOverrides.customSchemes };
      const existing = nextCustomSchemes[oldName];
      if (existing) {
        delete nextCustomSchemes[oldName];
        nextCustomSchemes[cleanName] = {
          ...existing,
          name: cleanName,
        };
      } else {
        nextCustomSchemes[cleanName] = {
          name: cleanName,
          baseSchemeId: prev.colorSchemeOverrides.baseSchemeId,
          tokenOverrides: { ...prev.colorSchemeOverrides.tokenOverrides },
        };
      }
      return {
        ...prev,
        colorSchemeOverrides: {
          ...prev.colorSchemeOverrides,
          activeSchemeName: cleanName,
          customSchemes: nextCustomSchemes,
        },
      };
    });
  }

  selectColorScheme(schemeIdOrCustomName: string): void {
    this.updateDraft((prev) => {
      const linked = prev.appearance.linkEditorToIdeTheme;
      const custom = prev.colorSchemeOverrides.customSchemes[schemeIdOrCustomName];
      if (custom) {
        return {
          ...prev,
          appearance: {
            ...prev.appearance,
            syncWithOs: linked ? false : prev.appearance.syncWithOs,
            ideThemeId: linked ? custom.baseSchemeId : prev.appearance.ideThemeId,
            editorSchemeId: custom.baseSchemeId,
          },
          colorSchemeOverrides: {
            ...prev.colorSchemeOverrides,
            activeSchemeName: custom.name,
            baseSchemeId: custom.baseSchemeId,
            tokenOverrides: { ...custom.tokenOverrides },
          },
        };
      }
      const builtin = findThemeById(schemeIdOrCustomName);
      return {
        ...prev,
        appearance: {
          ...prev.appearance,
          syncWithOs: linked ? false : prev.appearance.syncWithOs,
          ideThemeId: linked ? builtin.id : prev.appearance.ideThemeId,
          editorSchemeId: builtin.id,
        },
        colorSchemeOverrides: {
          ...prev.colorSchemeOverrides,
          activeSchemeName: `${builtin.name} (Default)`,
          baseSchemeId: builtin.id,
          tokenOverrides: {},
        },
      };
    });
  }

  resetActiveColorScheme(): void {
    this.updateDraft((prev) => {
      const activeName = prev.colorSchemeOverrides.activeSchemeName;
      const customSchemes = { ...prev.colorSchemeOverrides.customSchemes };
      if (customSchemes[activeName]) {
        customSchemes[activeName] = {
          ...customSchemes[activeName],
          tokenOverrides: {},
        };
      }
      return {
        ...prev,
        colorSchemeOverrides: {
          ...prev.colorSchemeOverrides,
          customSchemes,
          tokenOverrides: {},
        },
      };
    });
  }

  patchLanguagesAndTools(patch: Partial<LanguagesAndToolsSettings>): void {
    this.updateDraft((prev) => ({
      ...prev,
      languagesAndTools: {
        ...prev.languagesAndTools,
        ...patch,
      },
    }));
  }

  patchVersionControl(patch: Partial<VersionControlSettings>): void {
    this.updateDraft((prev) => ({
      ...prev,
      versionControl: {
        ...prev.versionControl,
        ...patch,
        autoFetchMinutes: Math.round(
          clamp(patch.autoFetchMinutes ?? prev.versionControl.autoFetchMinutes, 0, 120),
        ),
        fileStatusColors:
          patch.fileStatusColors !== undefined
            ? sanitizeFileStatusColors(patch.fileStatusColors)
            : { ...prev.versionControl.fileStatusColors },
      },
    }));
  }

  setVcsFileStatusColor(key: VcsFileStatusColorKey, hex: string | null): void {
    this.updateDraft((prev) => {
      const nextColors: Partial<Record<VcsFileStatusColorKey, string>> = {
        ...prev.versionControl.fileStatusColors,
      };
      const clean = sanitizeHexColor(hex);
      if (clean) {
        nextColors[key] = clean;
      } else {
        delete nextColors[key];
      }
      return {
        ...prev,
        versionControl: {
          ...prev.versionControl,
          fileStatusColors: nextColors,
        },
      };
    });
  }

  resetVcsFileStatusColors(): void {
    this.patchVersionControl({ fileStatusColors: {} });
  }

  patchDirectories(patch: Partial<DirectoriesSettings>): void {
    this.updateDraft((prev) => ({
      ...prev,
      directories: {
        ...prev.directories,
        ...patch,
      },
    }));
  }

  patchBuildDeployment(patch: Partial<BuildDeploymentSettings>): void {
    this.updateDraft((prev) => ({
      ...prev,
      buildDeployment: {
        ...prev.buildDeployment,
        ...patch,
        parallelJobs: Math.round(
          clamp(patch.parallelJobs ?? prev.buildDeployment.parallelJobs, 1, 32),
        ),
      },
    }));
  }

  resetAllDefaults(): void {
    this.updateDraft(() => createDefaultIdeSettings());
  }

  exportSettingsJson(): string {
    const source = this.editingState() ? this.draftState() : this.committedState();
    return JSON.stringify(source, null, 2);
  }

  importSettingsJson(raw: string): SettingsImportResult {
    try {
      const parsed = JSON.parse(raw) as Partial<IdeSettingsDocument>;
      if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
        const error = 'Settings JSON must be a JSON object.';
        this.lastErrorState.set(error);
        return { ok: false, error };
      }
      const merged = mergeWithDefaults(parsed);
      this.updateDraft(() => merged);
      this.lastErrorState.set(null);
      return { ok: true };
    } catch (err) {
      const error = err instanceof Error ? `Invalid JSON: ${err.message}` : 'Invalid JSON input.';
      this.lastErrorState.set(error);
      return { ok: false, error };
    }
  }

  exportColorSchemeJson(): string {
    const current = this.draftState().colorSchemeOverrides;
    return JSON.stringify(
      {
        name: current.activeSchemeName,
        baseSchemeId: current.baseSchemeId,
        tokenOverrides: current.tokenOverrides,
      },
      null,
      2,
    );
  }

  importColorSchemeJson(raw: string): SettingsImportResult {
    try {
      const parsed = JSON.parse(raw) as Partial<CustomColorScheme>;
      if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
        const error = 'Color scheme JSON must be an object.';
        this.lastErrorState.set(error);
        return { ok: false, error };
      }
      const name = parsed.name?.trim() || 'Imported Scheme';
      const baseSchemeId = resolveThemeId(
        parsed.baseSchemeId ?? this.draftState().appearance.editorSchemeId,
      );
      const overrides: Record<string, ColorTokenStyleOverride> = {};
      if (parsed.tokenOverrides && typeof parsed.tokenOverrides === 'object') {
        for (const [tokenId, style] of Object.entries(parsed.tokenOverrides)) {
          if (style && typeof style === 'object') {
            overrides[tokenId] = sanitizeTokenStyle(style);
          }
        }
      }
      this.updateDraft((prev) => {
        const linked = prev.appearance.linkEditorToIdeTheme;
        return {
          ...prev,
          appearance: {
            ...prev.appearance,
            syncWithOs: linked ? false : prev.appearance.syncWithOs,
            ideThemeId: linked ? baseSchemeId : prev.appearance.ideThemeId,
            editorSchemeId: baseSchemeId,
          },
          colorSchemeOverrides: {
            ...prev.colorSchemeOverrides,
            activeSchemeName: name,
            baseSchemeId,
            customSchemes: {
              ...prev.colorSchemeOverrides.customSchemes,
              [name]: {
                name,
                baseSchemeId,
                tokenOverrides: overrides,
              },
            },
            tokenOverrides: overrides,
          },
        };
      });
      this.lastErrorState.set(null);
      return { ok: true };
    } catch (err) {
      const error =
        err instanceof Error ? `Invalid color scheme JSON: ${err.message}` : 'Invalid JSON.';
      this.lastErrorState.set(error);
      return { ok: false, error };
    }
  }

  private syncCommittedFromRuntimeServices(base: IdeSettingsDocument): IdeSettingsDocument {
    const themePrefs = this.themeService.preferences();
    const keymapCfg = this.keyboardDispatcher.config();
    const effectiveIdeTheme = resolveThemeId(themePrefs.ideThemeId);
    const effectiveEditorScheme = themePrefs.linkEditorToIdeTheme
      ? effectiveIdeTheme
      : resolveThemeId(themePrefs.editorSchemeId);
    const isCustomScheme = Boolean(
      base.colorSchemeOverrides.customSchemes[base.colorSchemeOverrides.activeSchemeName],
    );
    return {
      ...cloneIdeSettings(base),
      appearance: {
        ...base.appearance,
        ...themePrefs,
        ideThemeId: effectiveIdeTheme,
        editorSchemeId: effectiveEditorScheme,
        showToolWindowNames: themePrefs.toolWindowStripeStyle === 'iconsAndLabels',
      },
      colorSchemeOverrides: {
        ...base.colorSchemeOverrides,
        baseSchemeId: isCustomScheme
          ? base.colorSchemeOverrides.baseSchemeId
          : effectiveEditorScheme,
        activeSchemeName: isCustomScheme
          ? base.colorSchemeOverrides.activeSchemeName
          : `${findThemeById(effectiveEditorScheme).name} (Default)`,
      },
      keymap: {
        ...base.keymap,
        activeProfile: keymapCfg.activeProfile,
        overrides: { ...keymapCfg.overrides },
      },
    };
  }

  private applyDomAndThemeState(
    doc: IdeSettingsDocument,
    syncRuntimeServices: boolean,
    persistTheme: boolean,
  ): void {
    if (syncRuntimeServices) {
      this.themeService.applySnapshot(
        {
          ideThemeId: doc.appearance.ideThemeId,
          editorSchemeId: doc.appearance.editorSchemeId,
          linkEditorToIdeTheme: doc.appearance.linkEditorToIdeTheme,
          syncWithOs: doc.appearance.syncWithOs,
          compactMode: doc.appearance.compactMode,
          uiZoom: doc.appearance.uiZoom,
          customUiFont: doc.appearance.customUiFont,
          customUiFontSize: doc.appearance.customUiFontSize,
          differentToolWindowBackground: doc.appearance.differentToolWindowBackground,
          useProjectColorsInMainToolbar: doc.appearance.useProjectColorsInMainToolbar,
          projectAccentColor: doc.appearance.projectAccentColor,
          useContrastScrollbars: doc.appearance.useContrastScrollbars,
          colorVisionDeficiency: doc.appearance.colorVisionDeficiency,
          iconThemeId: doc.appearance.iconThemeId,
          showIconsInMenus: doc.appearance.displayIconsInMenus,
          toolWindowStripeStyle: doc.appearance.toolWindowStripeStyle,
          locale: doc.appearance.locale,
        },
        { persist: persistTheme },
      );
      this.syncKeymapToDispatcher(doc.keymap);
    }

    const root = this.document.documentElement;
    if (!root) {
      return;
    }

    root.setAttribute('data-dc-tree-guides', String(doc.appearance.treeIndentGuides));
    root.setAttribute('data-dc-tree-compact', String(doc.appearance.treeSmallerIndents));
    root.setAttribute('data-dc-smooth-scroll', String(doc.appearance.smoothScrolling));
    root.setAttribute('data-dc-toolwindow-bars', String(doc.appearance.showToolWindowBars));
    root.setAttribute('data-dc-toolwindow-names', String(doc.appearance.showToolWindowNames));
    root.setAttribute('data-dc-stripe-style', doc.appearance.toolWindowStripeStyle);
    root.setAttribute('data-dc-full-path-header', String(doc.appearance.fullPathInWindowHeader));
    root.setAttribute('data-dc-menu-icons', String(doc.appearance.displayIconsInMenus));
    root.setAttribute('data-dc-screen-reader', String(doc.appearance.supportScreenReaders));
    root.setAttribute('data-dc-vcs-file-colors', String(doc.versionControl.enableFileStatusColors));
    for (const desc of VCS_FILE_STATUS_COLORS) {
      const customColor = doc.versionControl.enableFileStatusColors
        ? sanitizeHexColor(doc.versionControl.fileStatusColors[desc.key])
        : null;
      if (customColor) {
        root.style.setProperty(desc.cssVar, customColor);
      } else {
        root.style.removeProperty(desc.cssVar);
      }
    }
    root.style.setProperty('--ed-tag-tree-opacity', String(doc.editorAppearance.tagTreeOpacity));
    root.style.setProperty('--ed-caret-blink-ms', `${doc.editorAppearance.caretBlinkMs}ms`);

    const overrides = doc.colorSchemeOverrides.tokenOverrides;
    for (const token of COLOR_SCHEME_TOKEN_CSS_VARS) {
      if (!token.cssVar) {
        continue;
      }
      const override = overrides[token.id];
      if (override?.foreground) {
        root.style.setProperty(token.cssVar, override.foreground);
      } else {
        root.style.removeProperty(token.cssVar);
      }
      if (override?.background) {
        root.style.setProperty(`${token.cssVar}-bg`, override.background);
      } else {
        root.style.removeProperty(`${token.cssVar}-bg`);
      }
      if (override) {
        root.style.setProperty(`${token.cssVar}-weight`, override.bold ? '700' : 'normal');
        root.style.setProperty(`${token.cssVar}-style`, override.italic ? 'italic' : 'normal');
        const deco = override.underwaved
          ? `underline wavy ${override.errorStripe ?? override.foreground ?? 'currentColor'}`
          : override.strikethrough
            ? 'line-through'
            : 'none';
        root.style.setProperty(`${token.cssVar}-deco`, deco);
      } else {
        root.style.removeProperty(`${token.cssVar}-weight`);
        root.style.removeProperty(`${token.cssVar}-style`);
        root.style.removeProperty(`${token.cssVar}-deco`);
      }
    }
  }

  private syncKeymapToDispatcher(target: KeymapSettings): void {
    const current = this.keyboardDispatcher.config();
    if (current.activeProfile !== target.activeProfile) {
      this.keyboardDispatcher.setProfile(target.activeProfile);
    }

    const currentKeys = Object.keys(current.overrides);
    for (const key of currentKeys) {
      if (!(key in target.overrides)) {
        this.keyboardDispatcher.clearOverride(key);
      }
    }

    for (const [actionId, shortcut] of Object.entries(target.overrides)) {
      if (current.overrides[actionId] !== shortcut) {
        this.keyboardDispatcher.setOverride(actionId, shortcut);
      }
    }
  }

  /** Reloads settings from persistence after external sync/import and refreshes live UI state. */
  async reloadFromPersistence(): Promise<void> {
    await this.hydrateFromPersistence(true);
    await Promise.all([
      this.themeService.reloadFromPersistence(),
      this.keyboardDispatcher.reloadFromPersistence(),
    ]);
    const synced = this.syncCommittedFromRuntimeServices(this.committedState());
    this.committedState.set(synced);
    this.draftState.set(cloneIdeSettings(synced));
  }

  private async hydrateFromPersistence(force = false): Promise<void> {
    if (!force) await this.themeService.hydrationComplete;
    if (!this.persistence) {
      if (force || (!this.userCommitted && !this.editingState())) {
        const synced = this.syncCommittedFromRuntimeServices(this.committedState());
        this.committedState.set(synced);
        this.draftState.set(cloneIdeSettings(synced));
      }
      return;
    }
    try {
      const remote = await this.persistence.load();
      if (!force && (this.userCommitted || this.editingState())) return;
      if (remote) {
        const merged = mergeWithDefaults(remote);
        this.committedState.set(merged);
        this.draftState.set(cloneIdeSettings(merged));
        this.applyDomAndThemeState(merged, true, false);
        try {
          this.document.defaultView?.localStorage?.setItem(
            SETTINGS_STORAGE_KEY,
            JSON.stringify(merged),
          );
        } catch {
          // Ignore storage errors.
        }
      } else {
        const synced = this.syncCommittedFromRuntimeServices(this.committedState());
        this.committedState.set(synced);
        this.draftState.set(cloneIdeSettings(synced));
      }
    } catch {
      // Fallback gracefully to local storage defaults.
    }
  }

  private loadInitialDocument(): IdeSettingsDocument {
    try {
      const raw = this.document.defaultView?.localStorage?.getItem(SETTINGS_STORAGE_KEY);
      if (raw) {
        const parsed = JSON.parse(raw) as Partial<IdeSettingsDocument>;
        return this.syncCommittedFromRuntimeServices(mergeWithDefaults(parsed));
      }
    } catch {
      // Ignore storage read failures in private/headless contexts.
    }
    return this.syncCommittedFromRuntimeServices(createDefaultIdeSettings());
  }

  private persistDocument(doc: IdeSettingsDocument): void {
    try {
      this.document.defaultView?.localStorage?.setItem(SETTINGS_STORAGE_KEY, JSON.stringify(doc));
    } catch {
      // Ignore storage write errors in restricted environments.
    }
    if (this.persistence) {
      void this.persistence.save(doc);
    }
  }
}
