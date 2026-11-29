// SPDX-License-Identifier: Apache-2.0
// The lobby's decks, a deck's cards with their facts, an import, and the
// server's refusals as the page shows them.
import { expect, test } from '@playwright/test';
import { startServer, type Server } from './server';

const carddb = process.env.GX_CARDDB;
let srv: Server;
test.beforeAll(async () => {
  srv = await startServer([], { GX_CARDDB: carddb });
});
test.afterAll(async () => srv?.stop());

test('the lobby lists decks with playability and filters them', async ({ page }) => {
  await page.goto(srv.url + '/');
  await expect(page.locator('button.deck')).toHaveCount(8);
  await expect(page.locator('button.deck.no').first()).toContainText('not a Commander deck');
  await page.getByLabel('Playable only').check();
  await expect(page.locator('button.deck.no')).toHaveCount(0);
  await page.getByPlaceholder(/Search by commander/).fill('zzzz');
  await expect(page.getByText('No deck matches.')).toBeVisible();
});

test('a deck view lists its cards with facts', async ({ page }) => {
  await page.goto(srv.url + '/decks/c1');
  await expect(page.getByText(/Ready to play/)).toBeVisible();
  await expect(page.locator('.row')).not.toHaveCount(0);
  await page.locator('.row').nth(3).click();
  await expect(page.locator('.detail')).toContainText('In the engine');
  if (carddb) await expect(page.locator('.detail')).toContainText('Commander');
});

test('an unplayable deck says why and cannot start', async ({ page }) => {
  await page.goto(srv.url + '/');
  await page.locator('button.deck.no').first().click();
  await expect(page.getByRole('button', { name: 'Start the table' })).toBeDisabled();
  await expect(page.locator('.start')).toContainText('not a Commander deck');
});

test('an import resolves names through the card data and reports unknown ones', async ({ page, request }) => {
  test.skip(!carddb, 'GX_CARDDB is not set: import needs card data');
  const d = await (await request.get(srv.url + '/api/decks/c3')).json();
  const commander = d.cards.find((c: { commander: boolean }) => c.commander).name;
  const list = d.cards
    .filter((c: { commander: boolean }) => !c.commander)
    .map((c: { count: number; name: string }) => `${c.count} ${c.name}`)
    .join('\n');
  await page.goto(srv.url + '/');
  await page.getByText('Import a deck').click();
  await page.getByLabel('Deck name').fill('Copy of a built-in deck');
  await page.getByLabel('Commander').fill(commander);
  await page.getByLabel(/The other 99/).fill(list + '\n1 Not A Real Card Name');
  await page.getByRole('button', { name: 'Import the deck' }).click();
  await expect(page.getByRole('status')).toContainText('not known');
  await page.getByLabel(/The other 99/).fill(list);
  await page.getByRole('button', { name: 'Import the deck' }).click();
  await expect(page.getByRole('status')).toContainText('ready to play');
  await expect(page.locator('button.deck[aria-checked="true"]')).toContainText('Imported');
  await page.getByRole('button', { name: 'Start the table' }).click();
  await page.waitForURL(/\/t\/t[0-9a-f]+/);
  await expect(page.locator('.seat')).toHaveCount(4);
});
