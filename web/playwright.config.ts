import { defineConfig, devices } from '@playwright/test';

// PW_CHROME=1 adds the installed Google Chrome as a third browser.
// PW_PORT=4301 serves the built app there, so that two copies of the repository can be tested at the same time.
// A server that is already on the port is never tested: it may show the app of another copy.
const port = process.env.PW_PORT || '4173';
const url = `http://127.0.0.1:${port}`;

export default defineConfig({
  testDir: 'tests',
  timeout: 180_000,
  reporter: [['list']],
  use: {
    baseURL: url,
    trace: process.env.CI ? 'retain-on-failure' : 'off',
    screenshot: 'only-on-failure',
  },
  webServer: {
    command: `npm run preview -- --host 127.0.0.1 --port ${port}`,
    url,
    reuseExistingServer: false,
    timeout: 60_000,
  },
  projects: [
    { name: 'chromium', use: { ...devices['Desktop Chrome'] } },
    { name: 'firefox', use: { ...devices['Desktop Firefox'] } },
    ...(process.env.PW_CHROME ? [{ name: 'chrome', use: { ...devices['Desktop Chrome'], channel: 'chrome' } }] : []),
  ],
});
