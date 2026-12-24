// @ts-expect-error Vitest runs in Node; the app itself has no Node types
import { readFileSync } from 'node:fs';

/** `styles/themes.css` for specs that need the real tokens (run from `apps/ide`). */
export const THEMES_CSS: string = readFileSync('../../packages/ui-kit/styles/themes.css', 'utf8');
