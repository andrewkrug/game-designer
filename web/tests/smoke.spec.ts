import { test, expect } from '@playwright/test';

// The library landing is the default page. All chat-UI tests click past
// it via the Skip button before making chat-specific assertions.
async function skipLibrary(page: any) {
  await page.goto('/');
  const skip = page.getByRole('button', { name: /Skip/ });
  if (await skip.isVisible({ timeout: 3000 }).catch(() => false)) {
    await skip.click();
  }
}

test.describe('Game Designer — Chat UI smoke tests', () => {
  test('page loads with header, status indicator, and composer', async ({ page }) => {
    await skipLibrary(page);

    // Header and key controls render.
    await expect(page.locator('.header .title')).toHaveText('Game Designer');
    await expect(page.getByRole('button', { name: 'Build dist/' })).toBeVisible();

    // Composer is present and editable (regression test for the disabled-textarea bug).
    const composer = page.locator('.composer textarea');
    await expect(composer).toBeVisible();
    await expect(composer).toBeEnabled();

    // With greeting disabled (test mode), the empty-state welcome renders.
    // In prod this is replaced by the agent's opening question.
    await expect(page.locator('.messages')).toContainText(/Describe the game|name of your game/);
  });

  test('websocket connects and status turns green', async ({ page }) => {
    await skipLibrary(page);

    // The status span has class `ok` once the socket handshake completes.
    await expect(page.locator('.header .status')).toHaveClass(/ok/, { timeout: 10_000 });
    await expect(page.locator('.header .status')).toContainText('connected');
  });

  test('typing into composer works; Send disabled when empty', async ({ page }) => {
    await skipLibrary(page);
    await expect(page.locator('.header .status')).toHaveClass(/ok/, { timeout: 10_000 });

    const composer = page.locator('.composer textarea');
    const send = page.getByRole('button', { name: 'Send' });

    await expect(send).toBeDisabled();

    await composer.fill('Hello designer');
    await expect(composer).toHaveValue('Hello designer');
    await expect(send).toBeEnabled();

    // Clearing disables Send again.
    await composer.fill('');
    await expect(send).toBeDisabled();
  });

  test('user message renders in chat after send', async ({ page }) => {
    await skipLibrary(page);
    await expect(page.locator('.header .status')).toHaveClass(/ok/, { timeout: 10_000 });

    const composer = page.locator('.composer textarea');
    await composer.fill('ping');
    await composer.press('Enter');

    // User bubble appears immediately (doesn't depend on Anthropic).
    await expect(page.locator('.message.user .bubble')).toHaveText('ping');
    await expect(composer).toHaveValue('');
  });

  test('sidebar shows the empty-state placeholder before any manifest', async ({ page }) => {
    await skipLibrary(page);
    await expect(page.locator('.sidebar')).toContainText('No game yet');
  });

  test('Build button is disabled until a manifest exists', async ({ page }) => {
    await skipLibrary(page);
    await expect(page.getByRole('button', { name: 'Build dist/' })).toBeDisabled();
  });

  test('metadata editor shows empty-state hint before any manifest', async ({ page }) => {
    await skipLibrary(page);
    await expect(page.locator('.meta-editor h3')).toHaveText('Game metadata');
    await expect(page.locator('.meta-editor')).toContainText("Tell the designer the game's name");
  });
});
