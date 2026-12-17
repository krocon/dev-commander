import { defineConfig } from '@playwright/test';

const isDesktopOnly = process.env['DC_E2E_TARGET'] === 'desktop';
const isCi = Boolean(process.env['CI']);

export default defineConfig({
  testDir: './e2e',
  timeout: 30_000,
  fullyParallel: true,
  // CI additionally writes an HTML report (uploaded as a workflow artifact together with
  // `test-results/`) and annotates failed tests on the run summary.
  reporter: isCi
    ? [['list'], ['github'], ['html', { open: 'never', outputFolder: 'playwright-report' }]]
    : [['list']],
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
        // The web project has no retries, so `on-first-retry` never recorded anything. On CI a
        // failed test keeps its trace and a screenshot of the page it failed on.
        trace: isCi ? 'retain-on-failure' : 'on-first-retry',
        screenshot: isCi ? 'only-on-failure' : 'off',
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
