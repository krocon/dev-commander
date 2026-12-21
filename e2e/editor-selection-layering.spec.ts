import { expect, test } from '@playwright/test';

const THEMES = [
  { id: 'islands-light', mode: 'light' },
  { id: 'islands-dark', mode: 'dark' },
  { id: 'high-contrast-dark', mode: 'dark' },
] as const;

test.describe('Super-Editor Selection Layering & Contrast Regression', () => {
  test('renders selected code text strictly above .se-sel-rect with WCAG AA contrast across Light, Dark, High Contrast, unfocused state, and split view', async ({
    page,
  }) => {
    test.setTimeout(90_000);
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/');

    const editorSurface = page.locator('#se-primary-viewport [data-dc-editor-surface="true"]');
    await expect(editorSurface).toBeVisible({ timeout: 15_000 });
    await editorSurface.focus();

    // Select all text in the active buffer so single- and multi-line selections render
    const selectAllKey = process.platform === 'darwin' ? 'Meta+a' : 'Control+a';
    await page.keyboard.press(selectAllKey);

    const firstSelRect = page.locator('#se-primary-viewport .se-sel-rect').first();
    await expect(firstSelRect).toBeVisible({ timeout: 5_000 });

    for (const theme of THEMES) {
      await page.evaluate(
        ({ id, mode }) => {
          document.documentElement.setAttribute('data-dc-theme', id);
          document.documentElement.setAttribute('data-dc-theme-mode', mode);
          document.documentElement.setAttribute('data-ed-scheme', id);
          document.documentElement.setAttribute('data-ed-scheme-mode', mode);
        },
        theme,
      );
      await page.waitForTimeout(100);

      // Verify focused selection layering + real browser stacking via elementsFromPoint + contrast
      const focusedAudit = await page.evaluate(() => {
        function parseRgba(raw: string): { r: number; g: number; b: number; a: number } {
          const m = /rgba?\(\s*([\d.]+)[,\s]+([\d.]+)[,\s]+([\d.]+)(?:[,/\s]+([\d.]+))?\s*\)/.exec(
            raw,
          );
          if (!m) return { r: 0, g: 0, b: 0, a: 1 };
          return {
            r: Number(m[1]),
            g: Number(m[2]),
            b: Number(m[3]),
            a: m[4] === undefined ? 1 : Number(m[4]),
          };
        }
        function composite(
          fg: { r: number; g: number; b: number; a: number },
          bg: { r: number; g: number; b: number; a: number },
        ) {
          const a = fg.a;
          return {
            r: fg.r * a + bg.r * (1 - a),
            g: fg.g * a + bg.g * (1 - a),
            b: fg.b * a + bg.b * (1 - a),
            a: 1,
          };
        }
        function relLum(c: { r: number; g: number; b: number }) {
          const lin = (v: number) => {
            const s = v / 255;
            return s <= 0.03928 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
          };
          return 0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b);
        }
        function contrast(
          a: { r: number; g: number; b: number },
          b: { r: number; g: number; b: number },
        ) {
          const l1 = relLum(a);
          const l2 = relLum(b);
          return (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
        }

        const vp = document.querySelector('#se-primary-viewport') as HTMLElement;
        const row = vp.querySelector('.se-row[data-line]') as HTMLElement;
        const selRect = row.querySelector('.se-sel-rect') as HTMLElement;
        const wrapRow = row.querySelector('.se-wrap-row') as HTMLElement;
        const selStyle = getComputedStyle(selRect);
        const wrapStyle = getComputedStyle(wrapRow);
        const vpStyle = getComputedStyle(vp);

        const rect = selRect.getBoundingClientRect();
        const cx = rect.left + Math.min(rect.width / 2, 24);
        const cy = rect.top + rect.height / 2;
        const stack = document.elementsFromPoint(cx, cy);
        const wrapIdx = stack.findIndex((el) => el === wrapRow || wrapRow.contains(el));
        const selIdx = stack.indexOf(selRect);

        const bg = parseRgba(vpStyle.backgroundColor);
        const selBg = composite(parseRgba(selStyle.backgroundColor), bg);
        const edText = parseRgba(vpStyle.color);

        return {
          unfocused: vp.classList.contains('se-viewport-unfocused'),
          selZ: Number(selStyle.zIndex),
          wrapZ: Number(wrapStyle.zIndex),
          wrapPosition: wrapStyle.position,
          selPointerEvents: selStyle.pointerEvents,
          wrapAboveSelInPaintStack: wrapIdx !== -1 && (selIdx === -1 || wrapIdx < selIdx),
          textContrastOverSelection: contrast(edText, selBg),
          selBgCss: selStyle.backgroundColor,
        };
      });

      expect(focusedAudit.unfocused, `${theme.id}: primary viewport should be focused`).toBe(false);
      expect(focusedAudit.wrapPosition, `${theme.id}: .se-wrap-row must be positioned`).toBe(
        'relative',
      );
      expect(focusedAudit.wrapZ, `${theme.id}: text layer z-index must exceed .se-sel-rect`).toBeGreaterThan(
        focusedAudit.selZ,
      );
      expect(focusedAudit.selPointerEvents).toBe('none');
      expect(
        focusedAudit.wrapAboveSelInPaintStack,
        `${theme.id}: text layer must be above .se-sel-rect in elementsFromPoint`,
      ).toBe(true);
      expect(
        focusedAudit.textContrastOverSelection,
        `${theme.id}: --ed-text contrast over --ed-selection must meet WCAG AA (>= 4.5:1)`,
      ).toBeGreaterThanOrEqual(4.5);
    }

    // Move focus outside the editor (toolbar button) -> inactive selection token must apply
    await page.locator('dc-workbench-toolbar button').first().focus();
    await page.waitForTimeout(80);
    const inactiveAudit = await page.evaluate(() => {
      const vp = document.querySelector('#se-primary-viewport') as HTMLElement;
      const selRect = vp.querySelector('.se-sel-rect') as HTMLElement;
      return {
        unfocused: vp.classList.contains('se-viewport-unfocused'),
        selBg: getComputedStyle(selRect).backgroundColor,
      };
    });
    expect(inactiveAudit.unfocused).toBe(true);
    expect(inactiveAudit.selBg).not.toBe('');

    // Open Split View and verify secondary pane text layer also sits strictly above .se-sel-rect
    await page.locator('dc-editor-tab-bar button[title*="Split"]').first().click();
    const secSurface = page.locator('#se-secondary-viewport [data-dc-editor-surface="true"]');
    await expect(secSurface).toBeVisible({ timeout: 10_000 });
    await secSurface.focus();
    await page.keyboard.press(selectAllKey);
    const secSelRect = page.locator('#se-secondary-viewport .se-sel-rect').first();
    await expect(secSelRect).toBeVisible({ timeout: 5_000 });

    const secondaryAudit = await page.evaluate(() => {
      const vp = document.querySelector('#se-secondary-viewport') as HTMLElement;
      const row = vp.querySelector('.se-row[data-line]') as HTMLElement;
      const selRect = row.querySelector('.se-sel-rect') as HTMLElement;
      const wrapRow = row.querySelector('.se-wrap-row') as HTMLElement;
      const rect = selRect.getBoundingClientRect();
      const stack = document.elementsFromPoint(
        rect.left + Math.min(rect.width / 2, 24),
        rect.top + rect.height / 2,
      );
      const wrapIdx = stack.findIndex((el) => el === wrapRow || wrapRow.contains(el));
      const selIdx = stack.indexOf(selRect);
      return {
        unfocused: vp.classList.contains('se-viewport-unfocused'),
        selZ: Number(getComputedStyle(selRect).zIndex),
        wrapZ: Number(getComputedStyle(wrapRow).zIndex),
        wrapAboveSelInPaintStack: wrapIdx !== -1 && (selIdx === -1 || wrapIdx < selIdx),
      };
    });
    expect(secondaryAudit.unfocused).toBe(false);
    expect(secondaryAudit.wrapZ).toBeGreaterThan(secondaryAudit.selZ);
    expect(secondaryAudit.wrapAboveSelInPaintStack).toBe(true);
  });
});
