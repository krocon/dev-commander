// @ts-expect-error Vitest runs in Node; the app itself has no Node types
import { readFileSync } from 'node:fs';
import { THEME_TOKENS } from '@dev-commander/ui-kit';
import { DECLARED_ATTR } from './token-probe';

/** Areas that a script paints: the color pointer knows their colors only by this attribute. */
const PAINTED = [
  'shell-console/src/terminal-pane-viewport.component.ts',
  'super-editor/src/editor-minimap.component.ts',
  'ide-workbench/src/architecture/architecture-panel.component.ts',
  'ide-workbench/src/profiler/profiler-panel.component.html',
];

describe('painted areas', () => {
  it('name colors that a theme has', () => {
    const known = THEME_TOKENS.map(({ name }) => name);
    for (const file of PAINTED) {
      const source: string = readFileSync(`../../packages/${file}`, 'utf8');
      const names = new RegExp(`${DECLARED_ATTR}="([^"]+)"`).exec(source)?.[1].split(' ') ?? [];
      expect(names.length, file).toBeGreaterThan(3);
      expect(
        names.filter((name) => !known.includes(name)),
        file,
      ).toEqual([]);
    }
  });
});
