import { defineConfig } from '@playwright/test';

const isDesktopOnly = process.env['DC_E2E_TARGET'] === 'desktop';
const isCi = Boolean(process.env['CI']);

export default defineConfig({
  testDir: './e2e',
  timeout: 30_000,
  fullyParallel: true,
  reporter: [['list']],
  // A broken launch fails every desktop test the same way; stop early instead of spending
  // 30-60 s per test on a hosted runner.
  maxFailures: isCi ? 15 : 0,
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
      // Real-desktop tests on shared runners occasionally lose a race (first seen in run
      // 48735962743: agent-loop-v2 and mcp-server-client, both green locally and in three
      // earlier runs). One retry keeps the job signal usable; Playwright still reports such a
      // test as flaky together with the page diagnostics of its failed attempt.
      retries: isCi ? 1 : 0,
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
