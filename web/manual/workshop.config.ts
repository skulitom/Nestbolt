import { defineConfig } from '@playwright/test';

// Only the files extracted from the trial ZIP and the separate HTML viewer.
// No development server, installed app or browser download required.
export default defineConfig({
  testDir: '../tests',
  testMatch: /(?:workshop-file|trial-reports)\.spec\.ts$/,
  use: { channel: 'msedge', offline: true },
  timeout: 180_000,
  workers: 1,
  reporter: 'list',
});
