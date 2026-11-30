// gaussian's browser run of the reference client against gx-web
// (deploy/client/overlay; docs/hld/21-web-client.md, "The client"). Not part
// of the client's own suite: it needs a running gx-web, named by GX_WEB_URL,
// serving this client. Screenshots go to GX_SHOTS (one per state per
// viewport). Run: npx playwright test e2e/gaussian.spec.ts
import { expect, test, type Page } from '@playwright/test';

const BASE = process.env.GX_WEB_URL ?? '';
const SHOTS = process.env.GX_SHOTS ?? 'test-results/shots';
const PICKABLE = '[data-option]:enabled:not([aria-pressed="true"]):not([data-mana-payment] *)';
const FOOTER = '[data-prompt-footer] button:enabled:not([data-discard-open])';
const KEEP = '[data-opening-hand] ~ .choices [data-submit]:enabled';
const PASSES = '[data-done-action]:enabled, [data-pass-action]:enabled';
const LAND = '.handfan [data-obj] [data-play-land]';
const CAST = '.handfan [data-obj] :is([data-payment-card], [data-single-action])';

const VIEWPORTS = [
  { name: '1280x720', width: 1280, height: 720 },
  { name: '390x844', width: 390, height: 844 },
];

type Table = { table: string; token: string };

// One screenshot per state, in the light and the dark theme; a passing state
// (the stack, combat) is taken at once, the others once the page settles.
async function shot(page: Page, vp: string, name: string, taken: Set<string>, settle = 250): Promise<void> {
  if (taken.has(name)) return;
  taken.add(name);
  if (settle > 0) await page.waitForTimeout(settle);
  // The page eases colours over 120 ms: switch the easing off for the shot, set the
  // theme, and wait two animation frames so the new colours are painted before it.
  await page.addStyleTag({ content: '*, *::before, *::after { transition: none !important; animation: none !important; }' });
  const theme = (t: string) =>
    page.evaluate(
      (v) =>
        new Promise<void>((done) => {
          document.documentElement.dataset.theme = v;
          requestAnimationFrame(() => requestAnimationFrame(() => done()));
        }),
      t,
    );
  await theme('light');
  await page.screenshot({ path: `${SHOTS}/${name}-${vp}-light.png` });
  await theme('dark');
  await page.screenshot({ path: `${SHOTS}/${name}-${vp}-dark.png` });
  await page.evaluate(() => delete document.documentElement.dataset.theme);
}

async function shown(page: Page, sel: string): Promise<boolean> {
  return page.locator(sel).first().isVisible().catch(() => false);
}

async function click(page: Page, sel: string): Promise<boolean> {
  return page.locator(sel).first().click({ timeout: 2_000 }).then(() => true, () => false);
}

async function turns(page: Page, t: Table): Promise<{ turns: number; over: boolean }> {
  const r = await page.request.get(`${BASE}/api/tables/${t.table}/matches?seat=0&token=${t.token}`);
  const m = ((await r.json()) as { turns: number; state: string }[])[0];
  return { turns: m?.turns ?? 0, over: m?.state === 'finished' };
}

for (const vp of VIEWPORTS) {
  test(`lobby, deck, game and concede at ${vp.name}`, async ({ page }) => {
    test.skip(BASE === '', 'GX_WEB_URL names no running gx-web');
    test.setTimeout(600_000);
    await page.setViewportSize({ width: vp.width, height: vp.height });
    const errors: string[] = [];
    page.on('pageerror', (e) => errors.push(String(e)));
    const taken = new Set<string>();

    // The lobby: the server's offer applied (Commander, four seats), the deck list loaded.
    await page.goto(`${BASE}/`);
    await expect(page.locator('main.overview h1')).toHaveText('gaussian');
    const deck = page.getByTestId('human-deck');
    await expect(deck).toBeVisible();
    await expect(page.locator('input[value="commander"]')).toBeChecked();
    await expect.poll(() => deck.locator('option:not([disabled])').count()).toBeGreaterThan(1);
    // The Protocol setting is not offered: the server serves the Native wire only.
    await expect(page.locator('[data-protocol-setting]')).toBeHidden();
    await expect(page.getByText('Protocol', { exact: true })).toHaveCount(0);
    await shot(page, vp.name, 'lobby', taken);
    // A native select's popup is not painted in a headless screenshot: shown as a list box.
    await deck.evaluate((e: HTMLSelectElement) => (e.size = Math.min(8, e.options.length)));
    await shot(page, vp.name, 'deck-dropdown', taken);
    await deck.evaluate((e: HTMLSelectElement) => (e.size = 0));
    const id = await deck.locator('option:not([disabled])').nth(1).getAttribute('value');
    await deck.selectOption(id ?? '');

    // Card facts: the server's /api/cards/named answers a name the deck list carries.
    const decks = (await (await page.request.get(`${BASE}/api/decks`)).json()) as { id: string; commander?: string }[];
    const cmdr = decks.find((d) => d.id === id)?.commander ?? '';
    const facts = await page.request.get(`${BASE}/api/cards/named?exact=${encodeURIComponent(cmdr)}`);
    expect(facts.status()).toBe(200);
    expect(((await facts.json()) as { name: string }).name).toBe(cmdr);

    // Import: on the narrow run the chosen deck's list is pasted (read back from
    // the server, so no card name is written here), checked, and played instead.
    if (vp.width < 800) {
      const d = (await (await page.request.get(`${BASE}/api/decks/${id}`)).json()) as {
        cards: { name: string; count: number; commander: boolean }[];
      };
      const line = (c: { name: string; count: number }) => `${c.count} ${c.name}`;
      const text = ['Commander', ...d.cards.filter((c) => c.commander).map(line), '', 'Deck', ...d.cards.filter((c) => !c.commander).map(line)];
      await page.getByTestId('deck-text').fill(text.join('\n'));
      await page.getByTestId('deck-check').click();
      await expect(page.getByTestId('deck-report')).toBeVisible();
      await page.getByTestId('deck-report').scrollIntoViewIfNeeded();
      await shot(page, vp.name, 'deck-check', taken);
    }
    await page.getByRole('button', { name: 'Start game' }).click();
    await page.waitForURL(/\/t\/[^/?]+\?seat=0&token=/);
    const u = new URL(page.url());
    const t: Table = { table: u.pathname.split('/')[2] ?? '', token: u.searchParams.get('token') ?? '' };

    // Play: keep, then each turn a land, a spell when one can be paid, attacks
    // when offered, answering every prompt, passing otherwise, until all four
    // seats have had a turn and seat 0 has had two.
    // At phone width the table is one column: no sideways scroll, the board's
    // hand and the rail's prompt both reachable by scrolling down.
    if (vp.width < 720) {
      await expect(page.locator('main.table')).toBeVisible();
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
      const b = await page.locator('main.table > .board').boundingBox();
      const r = await page.locator('main.table > .rail').boundingBox();
      expect(r!.y).toBeGreaterThanOrEqual(b!.y + b!.height - 1);
      expect(r!.width).toBeGreaterThanOrEqual(vp.width - 2);
    }
    // The play options hold no Protocol setting at any width.
    const opts = page.locator('.rail-options__button').first();
    if (await opts.isVisible().catch(() => false)) {
      await opts.click();
      await expect(page.locator('[data-protocol-setting]')).toBeHidden();
      await expect(page.getByRole('heading', { name: 'Connection' })).toHaveCount(0);
      await opts.click();
    }
    const did = { land: false, spell: false, ask: false, attack: false };
    const deadline = Date.now() + 420_000;
    let state = await turns(page, t);
    while (Date.now() < deadline && state.turns < 6 && !state.over) {
      if (await shown(page, KEEP)) {
        await shot(page, vp.name, 'choice', taken);
        await click(page, KEEP);
      } else if (await shown(page, PICKABLE)) {
        did.ask = true;
        await shot(page, vp.name, 'choice', taken);
        const attack = await page.locator('[data-prompt-dock], .seat-panel').first().innerText().catch(() => '');
        if (/attack/i.test(attack)) did.attack = true;
        await click(page, PICKABLE);
        await click(page, FOOTER);
      } else if (await shown(page, FOOTER)) {
        await click(page, FOOTER);
      } else if (await shown(page, LAND)) {
        if (await click(page, LAND)) did.land = true;
      } else if (!did.spell && (await shown(page, CAST))) {
        if (await click(page, CAST)) did.spell = true;
      } else if (await shown(page, PASSES)) {
        await click(page, PASSES);
      } else {
        await page.waitForTimeout(300);
      }
      if (did.land && (await page.locator('.quadrant[data-seat="0"] [data-obj]').count()) > 0) {
        await shot(page, vp.name, 'main-phase', taken);
      }
      if (await shown(page, '.stack-tile')) await shot(page, vp.name, 'stack', taken, 0);
      if (await shown(page, '.attacking')) await shot(page, vp.name, 'combat', taken, 0);
      state = await turns(page, t);
    }
    console.log(`${vp.name}: turns ${state.turns}, ${JSON.stringify(did)}, shots ${[...taken].join(' ')}`);
    expect(did.land).toBe(true);
    expect(did.spell).toBe(true);
    expect(state.turns).toBeGreaterThanOrEqual(5);

    // Concede through the page's own control, then the result.
    if (!state.over) {
      await page.locator('[data-concede-control]').first().click();
      await page.locator('[data-confirm-concede]').first().click();
      await expect.poll(async () => (await turns(page, t)).over, { timeout: 120_000 }).toBe(true);
    }
    await page.waitForTimeout(1_000);
    await shot(page, vp.name, 'game-over', taken);
    expect(errors).toEqual([]);
  });
}
