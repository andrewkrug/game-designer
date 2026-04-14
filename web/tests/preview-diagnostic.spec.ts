import { test, expect } from '@playwright/test';

// Diagnostic test: open battle-sandwich, build, preview, capture everything.
test('diagnostic: open battle-sandwich, build, and screenshot gameplay', async ({ page }) => {
  const errors: string[] = [];
  const warnings: string[] = [];
  const logs: string[] = [];
  page.on('pageerror', (e) => errors.push(e.message));
  page.on('console', (msg) => {
    const text = msg.text();
    if (msg.type() === 'error') errors.push(text);
    else if (msg.type() === 'warning') warnings.push(text);
    else logs.push(text);
  });

  // Step 1: Open the library
  await page.goto('/');
  await page.waitForTimeout(1000);
  await page.screenshot({ path: 'test-results/diag-01-library.png' });

  // Step 2: Open battle-sandwich from library
  const res = await page.evaluate(async () => {
    const r = await fetch('/api/library/open', {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ slug: 'battle-sandwich' }),
    });
    return { status: r.status, ok: r.ok };
  });
  console.log('[diag] library open:', JSON.stringify(res));
  expect(res.ok).toBeTruthy();

  // Step 3: Build
  const buildRes = await page.evaluate(async () => {
    const r = await fetch('/api/build', { method: 'POST' });
    const text = await r.text();
    return { status: r.status, body: text.slice(0, 200) };
  });
  console.log('[diag] build:', JSON.stringify(buildRes));
  expect(buildRes.status).toBe(200);

  // Step 4: Check preview loads
  await page.goto('/preview/', { waitUntil: 'load', timeout: 15000 });
  await page.waitForTimeout(2000);
  await page.screenshot({ path: 'test-results/diag-02-load-screen.png' });

  // Step 5: Advance past load screen
  const canvas = page.locator('#glcanvas');
  await expect(canvas).toBeVisible({ timeout: 5000 });
  await canvas.click();
  await page.keyboard.press('Enter');
  await page.waitForTimeout(1500);
  await page.screenshot({ path: 'test-results/diag-03-gameplay.png' });

  // Step 6: Move right to see more of the level
  await page.keyboard.down('ArrowRight');
  await page.waitForTimeout(1500);
  await page.keyboard.up('ArrowRight');
  await page.screenshot({ path: 'test-results/diag-04-moved-right.png' });

  // Step 7: Jump
  await page.keyboard.press('Space');
  await page.waitForTimeout(800);
  await page.screenshot({ path: 'test-results/diag-05-jumped.png' });

  // Step 8: Take a high-res canvas-only screenshot
  const canvasBox = await canvas.boundingBox();
  if (canvasBox) {
    await page.screenshot({
      path: 'test-results/diag-06-canvas-clip.png',
      clip: { x: canvasBox.x, y: canvasBox.y, width: canvasBox.width, height: canvasBox.height },
    });
  }

  // Step 9: Check asset loading by requesting sprites directly
  const spriteCheck = await page.evaluate(async () => {
    const results: Record<string, string> = {};
    for (const name of ['blt_the_brave.png', 'mustard_minion.png', 'toothpick_coin.png']) {
      try {
        const r = await fetch(`/preview/assets/${name}`, { method: 'HEAD' });
        results[name] = `${r.status} ${r.headers.get('content-type')} ${r.headers.get('content-length')}`;
      } catch (e: any) {
        results[name] = `error: ${e.message}`;
      }
    }
    return results;
  });
  console.log('[diag] sprite asset check:', JSON.stringify(spriteCheck, null, 2));

  // Report
  console.log(`[diag] errors: ${errors.length}, warnings: ${warnings.length}, logs: ${logs.length}`);
  for (const e of errors.slice(0, 15)) console.log('[ERROR]', e.slice(0, 200));
  for (const w of warnings.slice(0, 10)) console.log('[WARN]', w.slice(0, 200));

  // No fatal WASM errors
  const fatal = errors.filter(
    (e) => /unreachable|panic_already_borrowed|No .* function in gl\.js/i.test(e),
  );
  expect(fatal, `fatal wasm errors: ${fatal.join(', ')}`).toEqual([]);
});
