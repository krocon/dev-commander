import AxeBuilder from '@axe-core/playwright';
import { expect, test } from '@playwright/test';

test.describe('Dev Commander Wave-3 Platform E2E Journeys (Prompts 034 - 045)', () => {
  test('navigates all Wave-3 tool windows, status pills, and verifies WCAG AA accessibility', async ({
    page,
  }) => {
    await page.goto('/');

    // 1. Verify Wave-3 Status Bar pills are visible
    await expect(page.getByRole('button', { name: 'Remote workspace transport' })).toBeVisible();
    await expect(page.getByRole('button', { name: 'Workspace Trust status' })).toBeVisible();
    await expect(page.getByRole('button', { name: 'IDE resource monitor' })).toBeVisible();
    await expect(page.getByRole('button', { name: 'Workspace indexer status' })).toBeVisible();

    // 2. Open Left Wave-3 Tool Windows (Security, Analysis, Architecture, Marketplace)
    await page.getByRole('button', { name: 'Security, Recovery and Diagnostics' }).click();
    await expect(page.getByText('Security & Diagnostics')).toBeVisible();

    await page.getByRole('button', { name: 'Code Analysis, Metrics and Indexer' }).click();
    await expect(page.getByText('Code Analysis & Indexer')).toBeVisible();

    await page.getByRole('button', { name: 'Architecture and Dependency Graph' }).click();
    await expect(page.getByText('Architecture & Dependencies')).toBeVisible();

    await page.getByRole('button', { name: 'Plugin Marketplace and Extension Host' }).click();
    await expect(page.getByText('Plugin Marketplace')).toBeVisible();

    // 3. Open Bottom Wave-3 Tool Windows (Web Studio, Profiler, Remote / K8s)
    await page.getByRole('tab', { name: /Web Studio/i }).click();
    await expect(page.getByText('Web Studio')).toBeVisible();

    await page.getByRole('tab', { name: /Profiler/i }).click();
    await expect(page.getByText('Performance Profiler')).toBeVisible();

    await page.getByRole('tab', { name: /Remote \/ K8s/i }).click();
    await expect(page.getByText('Kubernetes')).toBeVisible();

    // 4. Open Right Wave-3 Tool Windows (AI Agent, Live Share)
    await page.getByRole('button', { name: 'AI Agent Mode and Code Review' }).click();
    await expect(page.getByText('AI Agent Mode')).toBeVisible();

    await page.getByRole('button', { name: 'Live Share Collaboration' }).click();
    await expect(page.getByText('Live Share')).toBeVisible();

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
