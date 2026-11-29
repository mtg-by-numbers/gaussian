// SPDX-License-Identifier: Apache-2.0
// The lobby to the end screen: pick a deck, start a table, play twenty
// decisions or more by clicking and by keyboard, concede, see the end.
import { expect, test, type Page } from '@playwright/test';
import { startServer, type Server } from './server';

let srv: Server;
test.beforeAll(async () => {
  srv = await startServer([], { GX_CARDDB: process.env.GX_CARDDB });
});
test.afterAll(async () => srv?.stop());

/** The pending decision's seq, read from the server, or -1 when none. */
async function seq(page: Page): Promise<number> {
  const u = new URL(page.url());
  const id = u.pathname.split('/')[2];
  const token = u.searchParams.get('token') ?? '';
  const r = await page.request.get(`${u.origin}/api/tables/${id}/matches/1/view?seat=0&token=${token}`);
  const v = await r.json();
  return v.decision ? v.decision.seq : v.over ? -2 : -1;
}

async function answerOne(page: Page, byKeyboard: boolean): Promise<void> {
  const dock = page.locator('.decision section.dock');
  await expect(dock).toBeVisible();
  // The page re-reads the board after each answer; wait until it may answer.
  await expect(dock.locator('button').first()).toBeEnabled({ timeout: 120_000 });
  const kind = await dock.getAttribute('data-kind');
  if (byKeyboard) await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
  if (kind === 'attackers' || kind === 'blockers') {
    if (byKeyboard) {
      await page.keyboard.press('1');
      await page.keyboard.press('Enter');
    } else {
      await dock.locator('button.confirm').click();
    }
  } else if (kind === 'trigger_order') {
    if (byKeyboard) await page.keyboard.press('Enter');
    else await dock.getByRole('button', { name: /Confirm order/ }).click();
  } else if (byKeyboard) {
    const pass = dock.locator('button[data-kind="pass"]');
    if (await pass.count()) await page.keyboard.press('p');
    else await page.keyboard.press('1');
  } else {
    const keep = dock.locator('button[data-kind="keep"], button[data-kind="yes"], button[data-kind="play_land"]');
    if (await keep.count()) await keep.first().click();
    else await dock.locator('button.opt').first().click();
  }
}

test('a table from the lobby plays twenty decisions and ends by concession', async ({ page }) => {
  test.setTimeout(480_000);
  await page.goto(srv.url + '/');
  await expect(page.getByRole('heading', { name: 'gaussian' })).toBeVisible();
  const decks = page.locator('button.deck');
  await expect(decks.first()).toBeVisible();
  await page.getByPlaceholder(/Search by commander/).fill('');
  const playable = page.locator('button.deck:not(.no)');
  await playable.nth(1).click();
  await expect(playable.nth(1)).toHaveAttribute('aria-checked', 'true');
  await page.getByRole('button', { name: 'Start the table' }).click();
  await page.waitForURL(/\/t\/t[0-9a-f]+\?seat=0&token=/);
  await expect(page.locator('.seat')).toHaveCount(4);
  await expect(page.locator('.seat.you .life span')).toHaveText('40');

  let answered = 0;
  let last = await seq(page);
  for (let i = 0; i < 60 && answered < 24; i++) {
    if (last === -2) break;
    await answerOne(page, i % 2 === 1);
    await expect.poll(() => seq(page), { timeout: 60_000 }).not.toBe(last);
    last = await seq(page);
    answered++;
  }
  expect(answered).toBeGreaterThanOrEqual(20);
  await expect(page.locator('.log li').first()).toBeVisible();

  if (last !== -2) {
    await page.getByRole('button', { name: 'Concede…' }).click();
    await page.getByRole('button', { name: 'Concede', exact: true }).click();
  }
  await expect(page.locator('.end h2')).toBeVisible({ timeout: 120_000 });
  await expect(page.locator('.end')).toContainText(/won|draw|over/);
  await expect(page.locator('.end')).toContainText(/You/);
  await expect(page.getByRole('button', { name: 'Start another table' })).toBeVisible();
});

test('the pre-made table printed at start still works', async ({ page }) => {
  await page.goto(srv.join);
  await expect(page.locator('.seat')).toHaveCount(4);
  await expect(page.locator('.decision section.dock')).toBeVisible();
});

test('a card shows its facts when inspected', async ({ page }) => {
  await page.goto(srv.join);
  const card = page.locator('.opps .seat .cz .card').first();
  await card.click();
  const panel = page.getByRole('dialog', { name: 'Card details' });
  await expect(panel.locator('h2')).toBeVisible();
  await expect(panel).toContainText('In the engine');
  await page.keyboard.press('Escape');
  await expect(panel).toHaveCount(0);
});
