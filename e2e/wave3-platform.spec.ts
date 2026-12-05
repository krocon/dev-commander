import AxeBuilder from '@axe-core/playwright';
import { expect, test } from '@playwright/test';

test.describe('Dev Commander Wave-3 Platform E2E Journeys (Prompts 034 - 045)', () => {
  test('navigates all Wave-3 tool windows, status pills, and verifies WCAG AA accessibility', async ({
    page,
  }) => {
    await page.goto('/');

    // 1. Verify honest status bar pills (no fabricated CPU/Indexed pills without live backend)
    await expect(page.getByRole('button', { name: 'Remote workspace transport' })).toBeVisible();
    await expect(page.getByRole('button', { name: 'Workspace Trust status' })).toBeVisible();
    await expect(page.getByRole('button', { name: 'IDE resource monitor' })).toHaveCount(0);
    await expect(page.getByRole('button', { name: 'Workspace indexer status' })).toHaveCount(0);

    // 2. Open Left Overflow Pro Tool Windows via More Tool Windows (...) menu
    await page.getByRole('button', { name: 'More Tool Windows' }).click();
    await page.getByRole('menuitem', { name: 'Security', exact: true }).click();
    await expect(page.locator('section[aria-label="Security and Diagnostics"]')).toBeVisible();

    await page.getByRole('button', { name: 'More Tool Windows' }).click();
    await page.getByRole('menuitem', { name: 'Analysis', exact: true }).click();
    await expect(page.getByText('Code Analysis & Indexer')).toBeVisible();

    await page.getByRole('button', { name: 'More Tool Windows' }).click();
    await page.getByRole('menuitem', { name: 'Arch', exact: true }).click();
    await expect(
      page.locator('section[aria-label="Architecture and Dependency Graph"]'),
    ).toBeVisible();

    await page.getByRole('button', { name: 'More Tool Windows' }).click();
    await page.getByRole('menuitem', { name: 'Market', exact: true }).click();
    await expect(
      page.locator('section[aria-label="Extension Marketplace and Sandbox Host"]'),
    ).toBeVisible();

    // 3. Open Bottom Overflow Pro Tool Windows via More bottom tool windows menu
    await page.getByRole('button', { name: 'More bottom tool windows' }).click();
    await page.getByRole('menuitem', { name: 'Web Studio' }).click();
    await expect(page.locator('section[aria-label="Frontend Web Studio"]')).toBeVisible();

    await page.getByRole('button', { name: 'More bottom tool windows' }).click();
    await page.getByRole('menuitem', { name: 'Profiler' }).click();
    await expect(page.locator('section[aria-label="Performance Profiler"]')).toBeVisible();

    await page.getByRole('button', { name: 'More bottom tool windows' }).click();
    await page.getByRole('menuitem', { name: 'Remote / K8s' }).click();
    await expect(page.getByRole('tab', { name: 'Kubernetes' })).toBeVisible();
    await page.getByRole('tab', { name: 'Kubernetes' }).click();
    // Verify K8s workloads grid gets real visible height inside the default bottom dock (never 0px!)
    const k8sGrid = page.getByRole('region', { name: 'Kubernetes workloads table' });
    await expect(k8sGrid).toBeVisible();
    const k8sGridBox = await k8sGrid.boundingBox();
    expect(k8sGridBox).not.toBeNull();
    expect(k8sGridBox!.height).toBeGreaterThanOrEqual(80);

    // 4. Open Right Wave-3 Tool Windows (AI Agent, Live Share)
    await page.getByRole('button', { name: 'AI Agent Mode and Code Review' }).click();
    await expect(page.locator('section[aria-label="AI Agent Mode"]')).toBeVisible();

    await page.getByRole('button', { name: 'Live Share Collaboration' }).click();
    await expect(page.getByText('Live Share', { exact: true })).toBeVisible();

    // 5. WCAG AA AXE audit with Wave-3 panels open
    const results = await new AxeBuilder({ page })
      .withTags(['wcag2a', 'wcag2aa'])
      .analyze();
    const severe = results.violations.filter(
      (v) => v.impact === 'critical' || v.impact === 'serious',
    );
    expect(severe, JSON.stringify(severe, null, 2)).toEqual([]);
  });
});
