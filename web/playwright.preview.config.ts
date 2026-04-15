import { defineConfig, devices } from '@playwright/test';

// Standalone config for the preview-live diagnostic test.
// Run: npx playwright test --config=playwright.preview.config.ts
// Expects the server to already be running on :4321.

export default defineConfig({
  testDir: './tests',
  testMatch: /preview-(live|diagnostic)\.spec\.ts|sprite-transparency\.spec\.ts/,
  timeout: 60_000,
  expect: { timeout: 10_000 },
  fullyParallel: false,
  retries: 0,
  reporter: [['list']],
  use: {
    baseURL: 'http://127.0.0.1:4321',
    trace: 'retain-on-failure',
    screenshot: 'on',
  },
  projects: [
    { name: 'chromium', use: { ...devices['Desktop Chrome'] } },
  ],
});
