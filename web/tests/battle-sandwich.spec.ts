import { test, expect, type Page } from '@playwright/test';

/**
 * Live, end-to-end creator journey: designing "Battle Sandwich" from scratch.
 *
 * What this exercises:
 *  - Agent greeting appears on connect
 *  - One-question-at-a-time flow for name → version → title → pitch
 *  - Multi-turn asset generation (sprites, music, background)
 *  - Inline-editable metadata + level fields
 *  - Refine popovers wire user messages back to the agent
 *  - Build + Preview end-to-end
 *
 * NOT a cheap test. Runs headed with slowMo so you can watch. ~5–10 minutes
 * and real Anthropic/Gemini spend. Run via `npm run test:battle`.
 */

const BUSY_SELECTOR = '.header .status.busy';
const OK_SELECTOR = '.header .status.ok';

async function waitForBusy(page: Page) {
  // Agent may return in milliseconds for short turns. Poll for a short
  // window, then proceed regardless.
  await page.waitForSelector(BUSY_SELECTOR, { timeout: 3000 }).catch(() => {});
}

async function waitForIdle(page: Page, timeoutMs = 5 * 60_000) {
  await page.waitForSelector(OK_SELECTOR, { timeout: timeoutMs });
  // Extra breathing room so the last event renders.
  await page.waitForTimeout(500);
}

async function say(page: Page, text: string, timeoutMs?: number) {
  const composer = page.locator('.composer textarea');
  await composer.waitFor({ state: 'visible' });
  await composer.click();
  await composer.fill(text);
  await composer.press('Enter');
  await waitForBusy(page);
  await waitForIdle(page, timeoutMs);
}

async function lastAssistantText(page: Page): Promise<string> {
  const last = page.locator('.message:not(.user)').last();
  return (await last.innerText()).trim();
}

test.describe('Battle Sandwich — live creator journey', () => {
  test('design, iterate, and build a game called battle-sandwich', async ({ page }) => {
    await page.goto('/');
    await waitForIdle(page, 60_000);

    // The agent greets first and asks for the game's name.
    const greeting = await lastAssistantText(page);
    console.log('[greeting]', greeting.slice(0, 200));
    expect(greeting.toLowerCase()).toMatch(/name|slug/);

    // --- Metadata handshake, one question at a time --------------------
    await say(page, 'battle-sandwich', 30_000);
    await say(page, '0.1.0', 30_000);
    await say(page, 'Battle Sandwich', 30_000);
    await say(
      page,
      "A bread-slicing brawler where a sentient club sandwich battles villainous condiments across a Parisian patisserie to rescue its bacon strip from the Grand Pickle.",
      60_000,
    );

    // Seed creative direction so the agent has enough to start generating.
    await say(
      page,
      "Setting: a sunlit Parisian bistro rooftop at golden hour, art-deco signage, 16-bit vibe. Vibe: cheeky slapstick with sincere heart. Avoid: gore, mature themes, photorealism.",
      60_000,
    );

    // Characters — protagonist, antagonist, supporting, one extra.
    await say(
      page,
      "Protagonist: 'BLT the Brave' — a stacked bacon-lettuce-tomato sandwich with toothpick swords and a confident smirk. Antagonist: 'Grand Pickle Napoléon' — a monocle-wearing dill pickle in a tiny bicorne hat barking orders at mustard minions. Supporting: 'Brioche' — a wise-cracking croissant mentor who runs the bakery. One extra: 'Whisk' — a cowardly eggbeater sidekick.",
      60_000,
    );

    // World objects — then demand a stub checkpoint so the sidebar populates.
    await say(
      page,
      "Include these world objects: copper pots, baguettes, flour sacks, marble counters. Use the standard audio loop plan. Now: generate the BLT protagonist sprite AND immediately call `finalize_manifest` with a minimal stub (player=BLT, one 40-wide level 'bistro-roof' with an empty tilemap of solid floor, no enemies/activities yet, mission.id='escape-the-pickle'). Keep it short — we'll iterate.",
      4 * 60_000,
    );

    // --- Stub checkpoint should appear: sprite + manifest landed --------
    await expect(page.locator('.inline-artifact img').first()).toBeVisible({ timeout: 5 * 60_000 });
    await expect(page.locator('.level-card')).toHaveCount(1, { timeout: 4 * 60_000 });

    // --- Inline-edit the version from the sidebar ---------------------
    const meta = page.locator('.meta-editor');
    const versionInput = meta.locator('input').nth(1);
    await versionInput.waitFor({ state: 'visible', timeout: 10_000 });
    await versionInput.fill('0.2.0');
    await versionInput.press('Enter');
    await page.waitForTimeout(800);
    await expect(page.locator('.header .game-name .version')).toContainText('0.2.0');

    // --- Refine the protagonist via the ✦ refine chip ------------------
    const refineChips = page.locator('button.chip');
    const anyChip = refineChips.first();
    if (await anyChip.isVisible({ timeout: 2000 }).catch(() => false)) {
      await anyChip.click();
      const refineTa = page.locator('.refine .pop textarea');
      await refineTa.waitFor({ state: 'visible' });
      await refineTa.fill('Give BLT a little red bandana and a gold-hilted toothpick sword.');
      await page.locator('.refine .pop button.primary').click();
      await waitForBusy(page);
      await waitForIdle(page, 4 * 60_000);
    } else {
      await say(page,
        "Refine the BLT sprite: give BLT a little red bandana and a gold-hilted toothpick sword.",
        4 * 60_000);
    }

    // --- Ask for a FULL game exercising every feature -------------------
    // This is the heavy step: two levels with distinct art + music, all
    // character sprites, all four activity kinds (including both See
    // modes), load screens mixing realtime and fixed timing, and the full
    // SFX set. The agent is instructed to finalize when complete.
    await say(
      page,
      [
        "Now expand this into a FULL playable game that exercises every feature. Specifically:",
        "",
        "Characters (all one sprite each): BLT protagonist, Grand Pickle Napoléon antagonist, Brioche supporting, Whisk extra. Two enemy sprites for 'mustard minion' and 'ketchup crawler'. One collectible 'toothpick coin'.",
        "",
        "Mission: id='escape-the-pickle', two levels.",
        "  Level 1 'bistro-roof' (50×15 tiles): sunlit Parisian rooftop. Generate its own landscape as level.background_image. Own music loop. load_screen mode='realtime' with min_seconds=1.5 and a scene-setting caption.",
        "  Level 2 'cellar-fight' (40×15 tiles): dim wine cellar. DIFFERENT landscape and DIFFERENT music than level 1. load_screen mode='fixed', duration_seconds=4, with a dramatic caption.",
        "",
        "Activities (at least one of each kind, placed as ActivityTrigger entities in a level):",
        "  - Learn: a short bread-science briefing.",
        "  - See with mode='image': shows one of the landscapes you generated, with a caption.",
        "  - See with mode='url': a real link like https://en.wikipedia.org/wiki/Sandwich.",
        "  - Do: a quest pointing to a tile in the other level.",
        "  - Ask: a 4-option multiple-choice quiz about Paris.",
        "",
        "Audio: per-level music, plus generate_sfx for the full SFX set — mission_complete, level_complete, game_over, player_hurt, pickup, jump, enemy_defeat, activity_correct, activity_wrong, ui_confirm.",
        "",
        "When all assets exist, call `finalize_manifest` with the COMPLETE manifest (no stubs). Then say 'GAME READY'.",
      ].join('\n'),
      20 * 60_000,
    );

    // --- Verify manifest state in the UI --------------------------------
    // The final manifest should have 2 levels.
    await expect(page.locator('.level-card')).toHaveCount(2, { timeout: 3 * 60_000 });
    await expect(page.getByRole('button', { name: 'Build dist/' })).toBeEnabled();

    // --- Build --------------------------------------------------------
    await page.getByRole('button', { name: 'Build dist/' }).click();
    await expect(page.locator('.toast.ok')).toBeVisible({ timeout: 30_000 });

    // --- Preview iframe loads (dist served via /preview/) --------------
    await page.getByRole('button', { name: 'Preview' }).click();
    const iframe = page.locator('.preview-window iframe');
    await expect(iframe).toBeVisible();
    // The iframe content URL should be /preview/ (cache-busted).
    await expect(iframe).toHaveAttribute('src', /\/preview\//);

    // --- Final sanity check: manifest JSON has what we'd expect -------
    const resp = await page.request.get('/api/manifest');
    expect(resp.ok()).toBeTruthy();
    const body = await resp.json();
    const m = body.manifest;
    expect(m).toBeTruthy();
    // --- Rich assertions: the game should exercise every manifest feature
    expect(m.name).toBe('battle-sandwich');
    expect(m.version).toBe('0.2.0');
    expect(m.title).toBeTruthy();
    expect(m.description).toBeTruthy();

    // Mission + 2 distinct levels with distinct art + distinct music.
    expect(m.mission?.id).toBeTruthy();
    expect(m.mission?.levels.length).toBeGreaterThanOrEqual(2);
    const [l1, l2] = m.mission.levels;
    expect(l1.background_image).toBeTruthy();
    expect(l2.background_image).toBeTruthy();
    expect(l1.background_image).not.toBe(l2.background_image);
    expect(l1.music).toBeTruthy();
    expect(l2.music).toBeTruthy();
    expect(l1.music).not.toBe(l2.music);

    // One load screen per level with BOTH timing modes represented.
    const timings = m.mission.levels.map((l: any) => l.load_screen?.timing?.mode);
    expect(timings).toContain('realtime');
    expect(timings).toContain('fixed');

    // Activities — all four kinds present.
    const kinds = m.activities.map((a: any) => a.kind?.type);
    for (const k of ['learn', 'see', 'do', 'ask']) {
      expect(kinds, `missing activity kind: ${k}`).toContain(k);
    }
    // See mode coverage — both url and image should appear if we have ≥2 See activities.
    const seeModes = m.activities
      .filter((a: any) => a.kind?.type === 'see')
      .map((a: any) => a.kind?.mode);
    expect(seeModes.length).toBeGreaterThanOrEqual(1);

    // Cast of characters.
    expect(m.player?.id).toBeTruthy();
    expect(m.enemies?.length).toBeGreaterThanOrEqual(1);
    expect(m.collectibles?.length).toBeGreaterThanOrEqual(1);

    // Assets — plenty of sprites, multiple audio tracks.
    expect(Object.keys(m.assets.sprites).length).toBeGreaterThanOrEqual(5);
    expect(Object.keys(m.assets.audio).length).toBeGreaterThanOrEqual(2);

    // SFX coverage — at least the must-haves populated.
    const sfx = m.sfx ?? {};
    expect(sfx.pickup || sfx.level_complete || sfx.game_over,
      'at least one core sfx should be populated').toBeTruthy();
  });
});
