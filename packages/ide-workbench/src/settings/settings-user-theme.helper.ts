import { UserTheme } from '@dev-commander/ui-kit';
import {
  COLOR_SCHEME_TOKEN_CSS_VARS,
  ColorTokenStyleOverride,
  IdeSettingsDocument,
  VCS_FILE_STATUS_COLORS,
} from './settings.models';

const TOKEN_OF_STYLE = new Map(COLOR_SCHEME_TOKEN_CSS_VARS.map(({ id, cssVar }) => [id, cssVar]));

const defaultSchemeName = (theme: UserTheme): string => `${theme.name} (Default)`;

function isPlain(style: ColorTokenStyleOverride): boolean {
  return (
    !style.foreground &&
    !style.background &&
    !style.bold &&
    !style.italic &&
    !style.underwaved &&
    !style.strikethrough &&
    !style.errorStripe
  );
}

/**
 * The theme becomes IDE theme and editor scheme. The colors of Color Scheme went into its copy,
 * so they must not cover it any longer: bold, italic, and backgrounds of those styles stay, and
 * so do the user's named schemes. A file color of Version Control stays unless it was changed in
 * the color editor (`changed`).
 */
export function withUserTheme(
  doc: IdeSettingsDocument,
  theme: UserTheme,
  changed: ReadonlySet<string>,
): IdeSettingsDocument {
  const tokenOverrides: Record<string, ColorTokenStyleOverride> = {};
  for (const [id, style] of Object.entries(doc.colorSchemeOverrides.tokenOverrides)) {
    const token = TOKEN_OF_STYLE.get(id);
    const next = token && theme.tokens[token] ? { ...style, foreground: null } : style;
    if (!isPlain(next)) {
      tokenOverrides[id] = next;
    }
  }
  const fileStatusColors = { ...doc.versionControl.fileStatusColors };
  for (const { key, cssVar } of VCS_FILE_STATUS_COLORS) {
    if (changed.has(cssVar)) {
      delete fileStatusColors[key];
    }
  }
  return {
    ...doc,
    appearance: {
      ...doc.appearance,
      syncWithOs: false,
      linkEditorToIdeTheme: true,
      ideThemeId: theme.id,
      editorSchemeId: theme.id,
    },
    colorSchemeOverrides: {
      ...doc.colorSchemeOverrides,
      activeSchemeName: defaultSchemeName(theme),
      baseSchemeId: theme.id,
      tokenOverrides,
    },
    versionControl: { ...doc.versionControl, fileStatusColors },
  };
}

/** Before a theme is deleted: whatever uses it goes back to the built-in themes under it. */
export function withoutUserTheme(doc: IdeSettingsDocument, theme: UserTheme): IdeSettingsDocument {
  const { appearance, colorSchemeOverrides } = doc;
  const used = [appearance.ideThemeId, appearance.editorSchemeId].includes(theme.id);
  const scheme = (id: string): string => (id === theme.id ? theme.baseSchemeId : id);
  const ideThemeId = appearance.ideThemeId === theme.id ? theme.baseThemeId : appearance.ideThemeId;
  const editorSchemeId = scheme(appearance.editorSchemeId);
  return {
    ...doc,
    appearance: {
      ...appearance,
      ideThemeId,
      editorSchemeId,
      linkEditorToIdeTheme:
        appearance.linkEditorToIdeTheme && (!used || ideThemeId === editorSchemeId),
    },
    colorSchemeOverrides: {
      ...colorSchemeOverrides,
      baseSchemeId: scheme(colorSchemeOverrides.baseSchemeId),
      customSchemes: Object.fromEntries(
        Object.entries(colorSchemeOverrides.customSchemes).map(([name, custom]) => [
          name,
          { ...custom, baseSchemeId: scheme(custom.baseSchemeId) },
        ]),
      ),
    },
  };
}
