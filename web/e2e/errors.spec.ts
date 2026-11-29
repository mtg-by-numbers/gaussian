// SPDX-License-Identifier: Apache-2.0
// Each error state renders: a bad token, a table that is gone, the table
// limit, an unreachable server, and a server without card data.
import { expect, test } from '@playwright/test';
import { startServer } from './server';

test('bad token, gone table and table limit', async ({ page }) => {
  const srv = await startServer(['--tables', '1'], { GX_CARDDB: process.env.GX_CARDDB });
  try {
    const join = new URL(srv.join);
    await page.goto(`${srv.url}${join.pathname}?seat=0&token=0000`);
    await expect(page.getByRole('heading', { name: /seat token is not valid/ })).toBeVisible();
    await page.goto(`${srv.url}/t/t0123456789?seat=0&token=0000`);
    await expect(page.getByRole('heading', { name: 'This table is gone' })).toBeVisible();

    await page.goto(srv.url + '/');
    await page.getByRole('button', { name: 'Start the table' }).click();
    await page.waitForURL(/\/t\/t/);
    await page.goto(srv.url + '/');
    await page.getByRole('button', { name: 'Start the table' }).click();
    await expect(page.getByRole('alert')).toContainText('Every table is in play');
  } finally {
    await srv.stop();
  }
});

test('an unreachable server', async ({ page }) => {
  // A page already loaded keeps running when its server stops: its next
  // call fails and the page says the server is unreachable.
  const srv = await startServer([], {});
  await page.goto(srv.join);
  await expect(page.locator('.seat')).toHaveCount(4);
  await srv.stop();
  await page.getByRole('button', { name: 'Concede…' }).click();
  await page.getByRole('button', { name: 'Concede', exact: true }).click();
  await expect(page.getByRole('heading', { name: 'The server is unreachable' })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Try again' })).toBeVisible();
});

test('without card data the lobby says so and import is off', async ({ page }) => {
  const srv = await startServer([], { GX_CARDDB: undefined });
  try {
    await page.goto(srv.url + '/');
    await expect(page.getByText(/Card details are unavailable/)).toBeVisible();
    await page.getByText('Import a deck').click();
    await expect(page.getByText(/Importing needs card details/)).toBeVisible();
    await page.goto(srv.url + '/decks/c1');
    await expect(page.getByText(/Card details are unavailable on this server/).first()).toBeVisible();
  } finally {
    await srv.stop();
  }
});
