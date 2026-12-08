import { defineConfig } from '@playwright/test';

const isDesktopOnly = process.env['DC_E2E_TARGET'] === 'desktop';

export default defineConfig({
  testDir: './e2e',
  timeout: 30_000,
  fullyParallel: true,
  reporter: [['list']],
  projects: [
    {
      name: 'web',
      testDir: './e2e',
      testIgnore: ['**/desktop/**', '**/fixtures/**'],
      use: {
        baseURL: 'http://localhost:1460',
        trace: 'on-first-retry',
      },
    },
    {
      name: 'desktop',
      testDir: './e2e/desktop',
      timeout: 120_000,
      fullyParallel: false,
      workers: 1,
      use: {
        trace: 'off',
      },
    },
  ],
  ...(isDesktopOnly
    ? {}
    : {
        webServer: {
          command: 'pnpm start',
          url: 'http://localhost:1460',
          reuseExistingServer: !process.env['CI'],
          timeout: 120_000,
        },
      }),
});
