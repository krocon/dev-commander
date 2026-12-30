import { InjectionToken } from '@angular/core';
import { KeymapProfileId, normalizeChord, resolveThemeId } from '@dev-commander/ui-kit';
import {
  AppearanceSettings,
  BuildDeploymentSettings,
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
  VersionControlSettings,
  createDefaultIdeSettings,
} from './settings.models';
import {
  clamp,
  sanitizeFileStatusColors,
  sanitizeHexColor,
  sanitizeTokenStyle,
} from './settings-sanitize.helper';

export const SETTINGS_STORAGE_KEY = 'dev-commander.ide-settings.v1';

export interface SettingsPersistenceAdapter {
  load(): Promise<Partial<IdeSettingsDocument> | null>;
  save(settings: IdeSettingsDocument): Promise<void>;
}

export const SETTINGS_PERSISTENCE = new InjectionToken<SettingsPersistenceAdapter>(
  'DC_SETTINGS_PERSISTENCE',
);

export interface SettingsImportResult {
  readonly ok: boolean;
  readonly error?: string;
}

export function mergeWithDefaults(
  partial: Partial<IdeSettingsDocument> | null,
): IdeSettingsDocument {
  const base = createDefaultIdeSettings();
  if (!partial || typeof partial !== 'object') {
    return base;
  }

  const hasExplicitStripeStyle = partial.appearance?.toolWindowStripeStyle !== undefined;
  const hasExplicitWindowNames = partial.appearance?.showToolWindowNames !== undefined;
  let resolvedStripeStyle =
    partial.appearance?.toolWindowStripeStyle ?? base.appearance.toolWindowStripeStyle;
  let resolvedShowToolWindowNames =
    partial.appearance?.showToolWindowNames ?? base.appearance.showToolWindowNames;
  if (hasExplicitStripeStyle && !hasExplicitWindowNames) {
    resolvedShowToolWindowNames = resolvedStripeStyle === 'iconsAndLabels';
  } else if (hasExplicitWindowNames && !hasExplicitStripeStyle) {
    resolvedStripeStyle = resolvedShowToolWindowNames ? 'iconsAndLabels' : 'iconsOnly';
  } else if (!hasExplicitStripeStyle && !hasExplicitWindowNames) {
    resolvedShowToolWindowNames = resolvedStripeStyle === 'iconsAndLabels';
  }

  const rawSrMode = partial.appearance?.screenReaderMode;
  const resolvedScreenReaderMode =
    rawSrMode === 'auto' || rawSrMode === 'on' || rawSrMode === 'off'
      ? rawSrMode
      : partial.appearance?.supportScreenReaders
        ? 'on'
        : base.appearance.screenReaderMode;
  const resolvedSupportScreenReaders =
    partial.appearance?.supportScreenReaders !== undefined && rawSrMode === undefined
      ? Boolean(partial.appearance.supportScreenReaders)
      : resolvedScreenReaderMode === 'on';

  const appearance: AppearanceSettings = {
    ...base.appearance,
    ...(partial.appearance ?? {}),
    toolWindowStripeStyle: resolvedStripeStyle,
    showToolWindowNames: resolvedShowToolWindowNames,
    screenReaderMode: resolvedScreenReaderMode,
    supportScreenReaders: resolvedSupportScreenReaders,
    ideThemeId: resolveThemeId(partial.appearance?.ideThemeId ?? base.appearance.ideThemeId),
    editorSchemeId: resolveThemeId(
      partial.appearance?.editorSchemeId ?? base.appearance.editorSchemeId,
    ),
    uiZoom: Math.round(clamp(partial.appearance?.uiZoom ?? base.appearance.uiZoom, 80, 150)),
    customUiFontSize: Math.round(
      clamp(partial.appearance?.customUiFontSize ?? base.appearance.customUiFontSize, 10, 24),
    ),
    projectAccentColor: sanitizeHexColor(
      partial.appearance?.projectAccentColor ?? base.appearance.projectAccentColor,
    ),
  };

  const rawProfile = partial.keymap?.activeProfile;
  const activeProfile: KeymapProfileId =
    rawProfile === 'webstorm-macos' ||
    rawProfile === 'webstorm-win-linux' ||
    rawProfile === 'vscode'
      ? rawProfile
      : base.keymap.activeProfile;

  const normalizedOverrides: Record<string, string> = {};
  if (partial.keymap?.overrides && typeof partial.keymap.overrides === 'object') {
    for (const [actionId, chord] of Object.entries(partial.keymap.overrides)) {
      if (typeof chord === 'string') {
        normalizedOverrides[actionId] = normalizeChord(chord);
      }
    }
  }

  const keymap: KeymapSettings = {
    ...base.keymap,
    ...(partial.keymap ?? {}),
    activeProfile,
    overrides: normalizedOverrides,
  };

  const rawVimPassthrough = partial.editorGeneral?.vimPassthroughKeys;
  const vimPassthroughKeys = Array.isArray(rawVimPassthrough)
    ? rawVimPassthrough
        .filter((k): k is string => typeof k === 'string' && k.trim().length > 0)
        .map((k) => k.trim())
    : base.editorGeneral.vimPassthroughKeys;

  const editorGeneral: EditorGeneralSettings = {
    ...base.editorGeneral,
    ...(partial.editorGeneral ?? {}),
    tabSize: Math.round(clamp(partial.editorGeneral?.tabSize ?? base.editorGeneral.tabSize, 1, 16)),
    insertSpaces: Boolean(partial.editorGeneral?.insertSpaces ?? base.editorGeneral.insertSpaces),
    detectEditorConfig: Boolean(
      partial.editorGeneral?.detectEditorConfig ?? base.editorGeneral.detectEditorConfig,
    ),
    spellcheckEnabled: Boolean(
      partial.editorGeneral?.spellcheckEnabled ?? base.editorGeneral.spellcheckEnabled,
    ),
    vimModeEnabled: Boolean(
      partial.editorGeneral?.vimModeEnabled ?? base.editorGeneral.vimModeEnabled,
    ),
    vimUseCtrlKeys: Boolean(
      partial.editorGeneral?.vimUseCtrlKeys ?? base.editorGeneral.vimUseCtrlKeys,
    ),
    vimPassthroughKeys,
    softWrapAdditionalIndent: Math.round(
      clamp(
        partial.editorGeneral?.softWrapAdditionalIndent ??
          base.editorGeneral.softWrapAdditionalIndent,
        0,
        16,
      ),
    ),
    scrollOffsetVertical: Math.round(
      clamp(
        partial.editorGeneral?.scrollOffsetVertical ?? base.editorGeneral.scrollOffsetVertical,
        0,
        20,
      ),
    ),
    scrollJumpVertical: Math.round(
      clamp(
        partial.editorGeneral?.scrollJumpVertical ?? base.editorGeneral.scrollJumpVertical,
        0,
        20,
      ),
    ),
    scrollOffsetHorizontal: Math.round(
      clamp(
        partial.editorGeneral?.scrollOffsetHorizontal ?? base.editorGeneral.scrollOffsetHorizontal,
        0,
        40,
      ),
    ),
    scrollJumpHorizontal: Math.round(
      clamp(
        partial.editorGeneral?.scrollJumpHorizontal ?? base.editorGeneral.scrollJumpHorizontal,
        0,
        40,
      ),
    ),
  };

  const editorAppearance: EditorAppearanceSettings = {
    ...base.editorAppearance,
    ...(partial.editorAppearance ?? {}),
    caretBlinkMs: Math.round(
      clamp(
        partial.editorAppearance?.caretBlinkMs ?? base.editorAppearance.caretBlinkMs,
        100,
        2000,
      ),
    ),
    hardWrapColumn: Math.round(
      clamp(
        partial.editorAppearance?.hardWrapColumn ?? base.editorAppearance.hardWrapColumn,
        40,
        240,
      ),
    ),
    tagTreeLevels: Math.round(
      clamp(partial.editorAppearance?.tagTreeLevels ?? base.editorAppearance.tagTreeLevels, 1, 6),
    ),
    tagTreeOpacity: Number(
      clamp(
        partial.editorAppearance?.tagTreeOpacity ?? base.editorAppearance.tagTreeOpacity,
        0.05,
        1,
      ).toFixed(2),
    ),
  };

  const rawOverrides = partial.colorSchemeOverrides?.tokenOverrides;
  const tokenOverrides: Record<string, ColorTokenStyleOverride> = {};
  if (rawOverrides && typeof rawOverrides === 'object') {
    for (const [tokenId, style] of Object.entries(rawOverrides)) {
      if (style && typeof style === 'object') {
        tokenOverrides[tokenId] = sanitizeTokenStyle(style);
      }
    }
  }

  const customSchemes: Record<string, CustomColorScheme> = {};
  const rawSchemes = partial.colorSchemeOverrides?.customSchemes;
  if (rawSchemes && typeof rawSchemes === 'object') {
    for (const [schemeName, scheme] of Object.entries(rawSchemes)) {
      if (!scheme || typeof scheme !== 'object') {
        continue;
      }
      const schemeTokens: Record<string, ColorTokenStyleOverride> = {};
      if (scheme.tokenOverrides && typeof scheme.tokenOverrides === 'object') {
        for (const [tokenId, style] of Object.entries(scheme.tokenOverrides)) {
          if (style && typeof style === 'object') {
            schemeTokens[tokenId] = sanitizeTokenStyle(style);
          }
        }
      }
      const cleanName = (scheme.name || schemeName).trim();
      if (cleanName) {
        customSchemes[cleanName] = {
          name: cleanName,
          baseSchemeId: resolveThemeId(scheme.baseSchemeId ?? appearance.editorSchemeId),
          tokenOverrides: schemeTokens,
        };
      }
    }
  }

  const colorSchemeOverrides: ColorSchemeOverrideDocument = {
    activeSchemeName:
      partial.colorSchemeOverrides?.activeSchemeName?.trim() ||
      base.colorSchemeOverrides.activeSchemeName,
    baseSchemeId: resolveThemeId(
      partial.colorSchemeOverrides?.baseSchemeId ?? appearance.editorSchemeId,
    ),
    customSchemes,
    tokenOverrides,
  };

  const languagesAndTools: LanguagesAndToolsSettings = {
    ...base.languagesAndTools,
    ...(partial.languagesAndTools ?? {}),
  };

  const versionControl: VersionControlSettings = {
    ...base.versionControl,
    ...(partial.versionControl ?? {}),
    autoFetchMinutes: Math.round(
      clamp(
        partial.versionControl?.autoFetchMinutes ?? base.versionControl.autoFetchMinutes,
        0,
        120,
      ),
    ),
    enableFileStatusColors:
      partial.versionControl?.enableFileStatusColors ?? base.versionControl.enableFileStatusColors,
    fileStatusColors: sanitizeFileStatusColors(partial.versionControl?.fileStatusColors),
    defaultCloneDirectory: String(partial.versionControl?.defaultCloneDirectory ?? '').trim(),
    defaultCloneProtocol: partial.versionControl?.defaultCloneProtocol === 'ssh' ? 'ssh' : 'https',
    updateProjectMethod:
      partial.versionControl?.updateProjectMethod === 'rebase' ? 'rebase' : 'merge',
    showUpdateProjectDialog: partial.versionControl?.showUpdateProjectDialog !== false,
  };

  const directories: DirectoriesSettings = {
    ...base.directories,
    ...(partial.directories ?? {}),
  };

  const buildDeployment: BuildDeploymentSettings = {
    ...base.buildDeployment,
    ...(partial.buildDeployment ?? {}),
    parallelJobs: Math.round(
      clamp(partial.buildDeployment?.parallelJobs ?? base.buildDeployment.parallelJobs, 1, 32),
    ),
  };

  const rawCc = partial.codeCompletion;
  const codeCompletion: CodeCompletionSettings = {
    ...base.codeCompletion,
    ...(rawCc ?? {}),
    autoPopupDelayMs: Math.round(
      clamp(rawCc?.autoPopupDelayMs ?? base.codeCompletion.autoPopupDelayMs, 0, 500),
    ),
    caseSensitivity:
      rawCc?.caseSensitivity === 'firstLetter' ||
      rawCc?.caseSensitivity === 'all' ||
      rawCc?.caseSensitivity === 'none'
        ? rawCc.caseSensitivity
        : base.codeCompletion.caseSensitivity,
    tabAcceptMode:
      rawCc?.tabAcceptMode === 'replace' || rawCc?.tabAcceptMode === 'insert'
        ? rawCc.tabAcceptMode
        : base.codeCompletion.tabAcceptMode,
    inlineCompletionMode:
      rawCc?.inlineCompletionMode === 'off' ||
      rawCc?.inlineCompletionMode === 'localFullLine' ||
      rawCc?.inlineCompletionMode === 'localMultiLine' ||
      rawCc?.inlineCompletionMode === 'cloud'
        ? rawCc.inlineCompletionMode
        : base.codeCompletion.inlineCompletionMode,
    inlineCompletionDelayMs: Math.round(
      clamp(
        rawCc?.inlineCompletionDelayMs ?? base.codeCompletion.inlineCompletionDelayMs,
        50,
        1000,
      ),
    ),
    localFimBaseUrl: rawCc?.localFimBaseUrl?.trim() || base.codeCompletion.localFimBaseUrl,
    localFimModel: rawCc?.localFimModel?.trim() ?? base.codeCompletion.localFimModel,
    cloudCompletionConsent: rawCc?.cloudCompletionConsent === true,
    cloudOnboardingDismissed: rawCc?.cloudOnboardingDismissed === true,
    nextEditMode:
      rawCc?.nextEditMode === 'off' ||
      rawCc?.nextEditMode === 'local' ||
      rawCc?.nextEditMode === 'cloud'
        ? rawCc.nextEditMode
        : base.codeCompletion.nextEditMode,
    nextEditModel: rawCc?.nextEditModel?.trim() ?? base.codeCompletion.nextEditModel,
    nextEditBaseUrl: rawCc?.nextEditBaseUrl?.trim() || base.codeCompletion.nextEditBaseUrl,
    postfixExpandKey:
      rawCc?.postfixExpandKey === 'tab' ||
      rawCc?.postfixExpandKey === 'enter' ||
      rawCc?.postfixExpandKey === 'space'
        ? rawCc.postfixExpandKey
        : base.codeCompletion.postfixExpandKey,
    disabledPostfixIds: Array.isArray(rawCc?.disabledPostfixIds)
      ? Array.from(
          new Set(
            rawCc.disabledPostfixIds.filter(
              (id): id is string => typeof id === 'string' && id.trim().length > 0,
            ),
          ),
        )
      : [],
  };

  const rawPy = partial.pythonLanguage;
  const pythonLanguage: PythonLanguageSettings = {
    ...base.pythonLanguage,
    ...(rawPy ?? {}),
    interpreterPath: rawPy?.interpreterPath?.trim() ?? base.pythonLanguage.interpreterPath,
    serverPreference:
      rawPy?.serverPreference === 'auto' ||
      rawPy?.serverPreference === 'basedpyright' ||
      rawPy?.serverPreference === 'pyright' ||
      rawPy?.serverPreference === 'pylsp'
        ? rawPy.serverPreference
        : base.pythonLanguage.serverPreference,
    typeCheckingMode:
      rawPy?.typeCheckingMode === 'off' ||
      rawPy?.typeCheckingMode === 'basic' ||
      rawPy?.typeCheckingMode === 'standard' ||
      rawPy?.typeCheckingMode === 'strict'
        ? rawPy.typeCheckingMode
        : base.pythonLanguage.typeCheckingMode,
  };

  const rawJava = partial.javaLanguage;
  const javaLanguage: JavaLanguageSettings = {
    ...base.javaLanguage,
    ...(rawJava ?? {}),
    javaHome: rawJava?.javaHome?.trim() ?? base.javaLanguage.javaHome,
    jdtlsPath: rawJava?.jdtlsPath?.trim() ?? base.javaLanguage.jdtlsPath,
  };

  return {
    version: 1,
    appearance,
    keymap,
    editorGeneral,
    editorAppearance,
    codeCompletion,
    pythonLanguage,
    javaLanguage,
    colorSchemeOverrides,
    languagesAndTools,
    versionControl,
    directories,
    buildDeployment,
  };
}
