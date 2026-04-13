import { test, expect } from '@playwright/test';

// Live verification that the preview page boots the wasm without panicking.
// Connects a headed-optional Chromium to http://127.0.0.1:4321/preview/ and
// captures console errors, then tries keyboard input to advance the load
// screen. Not part of the default smoke suite — run explicitly:
//   npx playwright test tests/preview-live.spec.ts

test.describe.configure({ mode: 'serial' });

test('preview boots without panicking and advances past load screen', async ({ page }) => {
  const errors: string[] = [];
  page.on('pageerror', (e) => { errors.push(e.message); });
  page.on('console', (msg) => {
    if (msg.type() === 'error') errors.push(msg.text());
  });

  await page.goto('http://127.0.0.1:4321/preview/', { waitUntil: 'load', timeout: 20_000 });
  // Give the wasm a full second to spin up.
  await page.waitForTimeout(1500);

  // The canvas should be focusable + sized.
  const canvas = page.locator('#glcanvas');
  await expect(canvas).toBeVisible();
  const box = await canvas.boundingBox();
  expect(box?.width).toBeGreaterThan(100);

  // Try advancing the load screen.
  await canvas.click();
  await page.keyboard.press('Enter');
  await page.waitForTimeout(800);
  // Try some gameplay inputs.
  await page.keyboard.down('ArrowRight');
  await page.waitForTimeout(500);
  await page.keyboard.press('Space'); // jump
  await page.waitForTimeout(400);
  await page.keyboard.up('ArrowRight');

  // Grab a screenshot so we can eyeball render.
  await page.screenshot({ path: 'test-results/preview-live.png', fullPage: false });

  console.log(`[preview-live] captured ${errors.length} console/page errors`);
  for (const e of errors.slice(0, 10)) console.log(' -', e.slice(0, 180));

  // Fatal: any `panic_already_borrowed` / `RuntimeError: unreachable` means the wasm crashed.
  const fatal = errors.filter(
    (e) => /unreachable|panic_already_borrowed|No .* function in gl\.js/i.test(e),
  );
  expect(fatal, `found ${fatal.length} fatal wasm errors`).toEqual([]);
});
