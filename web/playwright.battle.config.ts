import { defineConfig, devices } from '@playwright/test';

// Long-running LIVE test that hits real Anthropic + Gemini APIs.
// Run with: npm run test:battle    (headed, watchable).
// Burns ANTHROPIC_API_KEY + GEMINI_API_KEY budget — ~$0.50–$2 per run.

const BASE = process.env.TEST_BASE_URL || 'http://127.0.0.1:4321';

export default defineConfig({
  testDir: './tests',
  testMatch: /battle-sandwich\.spec\.ts/,
  timeout: 25 * 60_000,
  expect: { timeout: 60_000 },
  fullyParallel: false,
  workers: 1,
  retries: 0,
  reporter: [['list']],
  use: {
    baseURL: BASE,
    trace: 'on',
    screenshot: 'on',
    video: 'retain-on-failure',
    headless: false,
    launchOptions: { slowMo: 250 },
    viewport: { width: 1440, height: 900 },
  },
  projects: [{ name: 'chromium', use: { ...devices['Desktop Chrome'] } }],
  webServer: {
    // Note: no GAME_DESIGNER_NO_GREETING here — the agent greets on connect.
    command: '../target/release/game-designer serve --no-open --out .battle-dist',
    url: BASE,
    reuseExistingServer: true,
    timeout: 30_000,
    stdout: 'pipe',
    stderr: 'pipe',
  },
});
