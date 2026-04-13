import { defineConfig, devices } from '@playwright/test';

// Tests run against the embedded Rust server on :4321 (not Vite).
// The webServer block boots the Rust binary so tests are self-contained.
// Set TEST_BASE_URL to override, or TEST_SKIP_SERVER=1 if you started it manually.
const BASE = process.env.TEST_BASE_URL || 'http://127.0.0.1:4321';
const SKIP = !!process.env.TEST_SKIP_SERVER;

export default defineConfig({
  testDir: './tests',
  // Keep the cheap smoke suite focused on smoke.spec.ts — the live
  // battle-sandwich journey and preview-live diagnostic each have their own
  // invocation and shouldn't run with `npm test`.
  testIgnore: [/battle-sandwich\.spec\.ts/, /preview-live\.spec\.ts/],
  timeout: 60_000,
  expect: { timeout: 10_000 },
  fullyParallel: false,
  retries: 0,
  reporter: [['list']],
  use: {
    baseURL: BASE,
    trace: 'retain-on-failure',
    screenshot: 'only-on-failure',
  },
  projects: [
    { name: 'chromium', use: { ...devices['Desktop Chrome'] } },
  ],
  webServer: SKIP
    ? undefined
    : {
        // Launch the Rust binary in --no-open mode so we don't pop Chrome.
        command: '../target/release/game-designer serve --no-open --out .pw-dist',
        env: { GAME_DESIGNER_NO_GREETING: '1' },
        url: BASE,
        reuseExistingServer: true,
        timeout: 30_000,
        stdout: 'pipe',
        stderr: 'pipe',
      },
});
