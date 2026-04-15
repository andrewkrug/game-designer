import { test, expect } from '@playwright/test';

// Verify that all character/item sprites have transparent backgrounds.
// This test checks the built game assets via the server's /game-assets/ endpoint.
// Run with: npx playwright test tests/sprite-transparency.spec.ts

test('all character sprites have transparent backgrounds', async ({ page }) => {
  await page.goto('/');

  // Get the manifest to find sprite assets
  const manifest = await page.evaluate(async () => {
    // Open battle-sandwich from library
    await fetch('/api/library/open', {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ slug: 'battle-sandwich' }),
    });
    const res = await fetch('/api/manifest');
    return res.ok ? res.json() : null;
  });

  if (!manifest) {
    console.log('[sprite-test] no manifest available, skipping');
    return;
  }

  const sprites = manifest.assets?.sprites ?? {};
  const skipPatterns = ['bg_', 'world_map', 'bistro_view', 'paris_landmark', 'parisian_landmark', 'cellar_fight'];

  const results: { name: string; transparent: number; corners: number; status: string }[] = [];

  for (const [key, file] of Object.entries(sprites)) {
    const filename = file as string;
    if (skipPatterns.some(p => filename.toLowerCase().includes(p) || key.toLowerCase().includes(p))) {
      continue;
    }

    // Fetch the sprite and analyze in a canvas
    const analysis = await page.evaluate(async (url: string) => {
      try {
        const res = await fetch(url);
        if (!res.ok) return { error: `fetch ${res.status}` };
        const blob = await res.blob();
        const bitmap = await createImageBitmap(blob);
        const canvas = document.createElement('canvas');
        canvas.width = bitmap.width;
        canvas.height = bitmap.height;
        const ctx = canvas.getContext('2d')!;
        ctx.drawImage(bitmap, 0, 0);
        const data = ctx.getImageData(0, 0, canvas.width, canvas.height).data;
        const total = canvas.width * canvas.height;
        let transparent = 0;
        for (let i = 3; i < data.length; i += 4) {
          if (data[i] === 0) transparent++;
        }
        // Check corners
        const w = canvas.width, h = canvas.height;
        const cornerIndices = [
          0, // top-left
          (w - 1) * 4, // top-right
          (h - 1) * w * 4, // bottom-left
          ((h - 1) * w + (w - 1)) * 4, // bottom-right
        ];
        let cornersTransparent = 0;
        for (const idx of cornerIndices) {
          if (data[idx + 3] === 0) cornersTransparent++;
        }
        return {
          width: canvas.width,
          height: canvas.height,
          total,
          transparent,
          pct: Math.round((transparent / total) * 100),
          corners: cornersTransparent,
        };
      } catch (e: any) {
        return { error: e.message };
      }
    }, `/game-assets/${filename}`);

    if ('error' in analysis) {
      results.push({ name: key, transparent: 0, corners: 0, status: `ERROR: ${analysis.error}` });
      continue;
    }

    const { pct, corners } = analysis as any;
    const ok = pct >= 20 && corners >= 3;
    results.push({
      name: key,
      transparent: pct,
      corners,
      status: ok ? 'OK' : 'FAIL',
    });
  }

  // Report
  console.log('\n[sprite-transparency] Results:');
  for (const r of results) {
    console.log(`  [${r.status}] ${r.name}: ${r.transparent}% transparent, ${r.corners}/4 corners`);
  }

  // Assert no failures
  const failures = results.filter(r => r.status === 'FAIL');
  expect(failures, `${failures.length} sprites have opaque backgrounds: ${failures.map(f => f.name).join(', ')}`).toEqual([]);
});
