import {
  ColorTokenStyleOverride,
  FileStatusColorOverrides,
  VCS_FILE_STATUS_COLORS,
  VcsFileStatusColorKey,
} from './settings.models';

export function clamp(value: number, min: number, max: number): number {
  if (!Number.isFinite(value)) {
    return min;
  }
  return Math.min(max, Math.max(min, value));
}

export function sanitizeHexColor(value: string | null | undefined): string | null {
  if (!value) {
    return null;
  }
  const trimmed = value.trim();
  return /^#[0-9a-fA-F]{6}$/.test(trimmed) ? trimmed : null;
}

export function sanitizeTokenStyle(raw: Partial<ColorTokenStyleOverride>): ColorTokenStyleOverride {
  return {
    foreground: sanitizeHexColor(raw.foreground),
    background: sanitizeHexColor(raw.background),
    bold: Boolean(raw.bold),
    italic: Boolean(raw.italic),
    underwaved: Boolean(raw.underwaved),
    strikethrough: Boolean(raw.strikethrough),
    errorStripe: sanitizeHexColor(raw.errorStripe),
  };
}

export function sanitizeFileStatusColors(
  raw: FileStatusColorOverrides | undefined,
): FileStatusColorOverrides {
  if (!raw || typeof raw !== 'object') {
    return {};
  }
  const clean: Partial<Record<VcsFileStatusColorKey, string>> = {};
  for (const desc of VCS_FILE_STATUS_COLORS) {
    const val = sanitizeHexColor(raw[desc.key]);
    if (val) {
      clean[desc.key] = val;
    }
  }
  return clean;
}
