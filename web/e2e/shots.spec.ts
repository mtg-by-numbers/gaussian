// SPDX-License-Identifier: Apache-2.0
// Screenshots of every screen, light and dark, at 1280x720 and at phone
// width, into ../.spike/shots/ (run with SHOTS=1; not a test of behaviour).
import { expect, test, type Page } from '@playwright/test';
import { resolve } from 'node:path';
import { startServer, type Server } from './server';

test.skip(!process.env.SHOTS, 'SHOTS=1 takes the screenshots');
const out = resolve(import.meta.dirname, '..', '..', '.spike', 'shots');
const sizes = [
  { w: 1280, h: 720 },
  { w: 390, h: 844 },
];
let srv: Server;
let bare: Server;
test.beforeAll(async () => {
  srv = await startServer(['--tables', '2'], { GX_CARDDB: process.env.GX_CARDDB });
  bare = await startServer([], { GX_CARDDB: undefined });
});
test.afterAll(async () => {
  await srv?.stop();
  await bare?.stop();
});

async function shoot(page: Page, name: string, go: (p: Page) => Promise<void>) {
  for (const scheme of ['light', 'dark'] as const) {
    for (const s of sizes) {
      await page.emulateMedia({ colorScheme: scheme, reducedMotion: 'reduce' });
      await page.setViewportSize({ width: s.w, height: s.h });
      await go(page);
      await page.screenshot({ path: `${out}/${name}-${scheme}-${s.w}.png` });
    }
  }
}

async function play(page: Page, n: number) {
  for (let i = 0; i < n; i++) {
    const dock = page.locator('.decision section.dock');
    if (!(await dock.count())) return;
    const pass = dock.locator('button[data-kind="pass"], button[data-kind="keep"], button.confirm');
    const before = await dock.locator('h2').textContent();
    await (await pass.count() ? pass.first() : dock.locator('button.opt').first()).click();
    await page.waitForTimeout(150);
    void before;
  }
}

test('screens', async ({ page }) => {
  await shoot(page, 'lobby', async (p) => {
    await p.goto(srv.url + '/');
    await expect(p.getByRole('button', { name: 'Start the table' })).toBeEnabled();
  });
  await shoot(page, 'lobby-no-carddb', async (p) => {
    await p.goto(bare.url + '/');
    await expect(p.locator('button.deck').first()).toBeVisible();
  });
  await shoot(page, 'deck', async (p) => {
    await p.goto(srv.url + '/decks/c2');
    await expect(p.locator('.row').first()).toBeVisible();
  });
  await shoot(page, 'deck-unplayable', async (p) => {
    await p.goto(srv.url + '/decks/b1');
    await expect(p.locator('.row').first()).toBeVisible();
  });
  // A table some turns in.
  await page.setViewportSize({ width: 1280, height: 720 });
  await page.goto(srv.url + '/');
  await page.getByRole('button', { name: 'Start the table' }).click();
  await page.waitForURL(/\/t\/t/);
  const table = page.url();
  await shoot(page, 'table-start', async (p) => {
    await p.goto(table);
    await expect(p.locator('.seat')).toHaveCount(4);
  });
  await play(page, 40);
  await shoot(page, 'table-midgame', async (p) => {
    await p.goto(table);
    await expect(p.locator('.seat')).toHaveCount(4);
  });
  await shoot(page, 'card-details', async (p) => {
    await p.goto(table);
    await p.locator('.opps .seat .cz .card').first().click();
    await expect(p.getByRole('dialog', { name: 'Card details' })).toBeVisible();
  });
  await page.goto(table);
  await page.getByRole('button', { name: 'Concede…' }).click();
  await page.getByRole('button', { name: 'Concede', exact: true }).click();
  await expect(page.locator('.end h2')).toBeVisible({ timeout: 120_000 });
  await shoot(page, 'end', async (p) => {
    await p.goto(table);
    await expect(p.locator('.end h2')).toBeVisible();
  });
  await shoot(page, 'error-bad-token', async (p) => {
    await p.goto(table.replace(/token=\w+/, 'token=00'));
    await expect(p.getByRole('alert')).toBeVisible();
  });
  await shoot(page, 'error-gone', async (p) => {
    await p.goto(srv.url + '/t/t000?seat=0&token=00');
    await expect(p.getByRole('alert')).toBeVisible();
  });
  // Fill both lobby tables, then the third start is refused.
  for (let i = 0; i < 2; i++) {
    await page.goto(srv.url + '/');
    await page.getByRole('button', { name: 'Start the table' }).click();
    await page.waitForURL(/\/t\/t/);
  }
  await shoot(page, 'error-table-limit', async (p) => {
    await p.goto(srv.url + '/');
    await p.getByRole('button', { name: 'Start the table' }).click();
    await expect(p.getByRole('alert')).toBeVisible();
  });
  for (const scheme of ['light', 'dark'] as const) {
    for (const s of sizes) {
      const gone = await startServer([], {});
      await page.emulateMedia({ colorScheme: scheme });
      await page.setViewportSize({ width: s.w, height: s.h });
      await page.goto(gone.join);
      await expect(page.locator('.seat')).toHaveCount(4);
      await gone.stop();
      await page.getByRole('button', { name: 'Concede…' }).click();
      await page.getByRole('button', { name: 'Concede', exact: true }).click();
      await expect(page.getByRole('heading', { name: 'The server is unreachable' })).toBeVisible();
      await page.screenshot({ path: `${out}/error-unreachable-${scheme}-${s.w}.png` });
    }
  }
});
