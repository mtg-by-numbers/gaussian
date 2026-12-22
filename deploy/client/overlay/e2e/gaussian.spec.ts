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

// Eight cards in hand at phone width: the hand scrolls sideways inside its own
// band and never the page, and each card's controls sit on the card, so the
// last card's play control is reachable after scrolling the band to its end.
async function eightCards(page: Page, vp: { name: string; width: number }, taken: Set<string>): Promise<void> {
  const pageFits = () => page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth);
  expect(await pageFits()).toBe(true);
  const track = page.locator('main.table .handtrack');
  const dims = await track.evaluate((e) => ({ scroll: e.scrollWidth, client: e.clientWidth, snap: getComputedStyle(e).scrollSnapType, ox: getComputedStyle(e).overflowX }));
  expect(dims.ox).toBe('auto');
  expect(dims.snap).toContain('x');
  expect(dims.scroll).toBeGreaterThan(dims.client);
  // Every control lies on its own card's box, side by side with the neighbours.
  const cards = page.locator('.handfan > .card');
  const n = await cards.count();
  expect(n).toBeGreaterThanOrEqual(8);
  let prevRight = -Infinity;
  for (let i = 0; i < n; i++) {
    const card = (await cards.nth(i).boundingBox())!;
    expect(card.x).toBeGreaterThanOrEqual(prevRight - 1);
    prevRight = card.x + card.width;
    const buttons = cards.nth(i).locator('.payment-shortcut, .tile-actions button');
    for (let j = 0; j < (await buttons.count()); j++) {
      const b = (await buttons.nth(j).boundingBox())!;
      expect(b.x).toBeGreaterThanOrEqual(card.x - 1);
      expect(b.x + b.width).toBeLessThanOrEqual(card.x + card.width + 1);
    }
  }
  // Scroll the band to its end: the last card, and its control, lie inside the viewport.
  await track.evaluate((e) => ((e as HTMLElement).scrollLeft = e.scrollWidth));
  await page.waitForTimeout(300);
  const last = (await cards.nth(n - 1).boundingBox())!;
  expect(last.x).toBeGreaterThanOrEqual(0);
  expect(last.x + last.width).toBeLessThanOrEqual(vp.width + 1);
  const control = cards.nth(n - 1).locator('.payment-shortcut, .tile-actions button').first();
  if ((await control.count()) > 0) {
    await expect(control).toBeVisible();
    const b = (await control.boundingBox())!;
    expect(b.x).toBeGreaterThanOrEqual(0);
    expect(b.x + b.width).toBeLessThanOrEqual(vp.width + 1);
  }
  expect(await pageFits()).toBe(true);
  await page.evaluate(() => window.scrollTo(0, 0));
  await shot(page, vp.name, 'hand-eight', taken, 100);
  await track.evaluate((e) => ((e as HTMLElement).scrollLeft = 0));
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
    // Undo is not offered: an answer is final on this server.
    await expect(page.locator('[data-cluster-undo], [data-undo]').filter({ visible: true })).toHaveCount(0);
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
    // On the narrow run no land or spell is played until the hand has held eight
    // cards (keep, then draw without playing), so the hand's layout is checked there.
    const narrow = vp.width < 720;
    let eight = !narrow;
    while (Date.now() < deadline && (state.turns < 6 || !eight) && !state.over) {
      if (!eight && (await page.locator('.handfan > .card').count()) >= 8) {
        await eightCards(page, vp, taken);
        eight = true;
      }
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
      } else if (eight && (await shown(page, LAND))) {
        if (await click(page, LAND)) did.land = true;
      } else if (eight && !did.spell && (await shown(page, CAST))) {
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
    expect(eight).toBe(true);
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

// The table's measured facts (#5059): at each width and in each theme nothing runs
// off the side, no button is under 24 px, names are whole, the action cluster is off
// the hand, and text on an accent fill or in the stack reads at 4.5 to 1.
test('the table fits and reads at four widths', async ({ page }) => {
  test.skip(BASE === '', 'GX_WEB_URL names no running gx-web');
  test.setTimeout(120_000);
  await page.setViewportSize({ width: 1280, height: 720 });
  await page.goto(`${BASE}/`);
  await page.getByTestId('human-deck').waitFor();
  await page.getByRole('button', { name: 'Start game' }).click();
  await page.waitForURL(/\/t\/[^/?]+\?seat=0/);
  await page.locator('main.table .hand-slot').waitFor();
  // Four seats open in the four-player layout.
  await expect.soft(page.locator('[data-layout-pill]')).not.toHaveAttribute('title', /Duel/);
  await expect.soft(page.locator('[data-layout-pill]')).not.toContainText('Duel');
  for (const [width, height] of [[1920, 1080], [1280, 720], [820, 1180], [390, 844]] as const) {
    await page.setViewportSize({ width, height });
    for (const theme of ['light', 'dark']) {
      await page.evaluate((t) => { document.documentElement.dataset.theme = t; }, theme);
      await page.waitForTimeout(400);
      const got = await page.evaluate(() => {
        const seen = (e: Element) => { const r = e.getBoundingClientRect(); return r.width > 0 && r.height > 0 && getComputedStyle(e).visibility !== 'hidden'; };
        const all = (q: string) => [...document.querySelectorAll<HTMLElement>(q)].filter(seen);
        const ctx = document.createElement('canvas').getContext('2d')!;
        const lum = (c: string) => {
          ctx.fillStyle = c; ctx.fillRect(0, 0, 1, 1);
          const [r, g, b] = [...ctx.getImageData(0, 0, 1, 1).data].slice(0, 3).map((v) => { const x = v / 255; return x <= 0.04045 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4; });
          return 0.2126 * r + 0.7152 * g + 0.0722 * b;
        };
        const ratio = (a: string, b: string) => { const [x, y] = [lum(a), lum(b)].sort((m, n) => n - m); return (x + 0.05) / (y + 0.05); };
        // A probe takes the theme's colours where the client draws the part.
        const probe = (cls: string, fill: string) => {
          const e = document.createElement('div'); e.className = cls; e.style.background = `var(${fill})`;
          document.querySelector('main.table')!.append(e);
          const s = getComputedStyle(e); const k = ratio(s.color, s.backgroundColor); e.remove(); return k;
        };
        const cut = all('main.table .phase-track .label').filter((l) => l.scrollWidth > l.clientWidth + 1 || l.getBoundingClientRect().width > l.parentElement!.getBoundingClientRect().width + 1);
        const hand = all('.hand-slot')[0].getBoundingClientRect(), act = all('[data-action-cluster]')[0].getBoundingClientRect();
        return {
          sideways: document.documentElement.scrollWidth - innerWidth,
          small: all('main.table button').filter((b) => { const r = b.getBoundingClientRect(); return r.width < 23.9 || r.height < 23.9; }).map((b) => b.className),
          off: all('main.table button').filter((b) => !b.closest('.handtrack') && b.getBoundingClientRect().right > innerWidth + 1).map((b) => b.innerText),
          cut: cut.map((l) => l.innerText),
          names: all('.seat-header .name').length,
          covered: act.left < hand.right - 1 && act.right > hand.left + 1 && act.top < hand.bottom - 1 && act.bottom > hand.top + 1,
          stack: probe('stack-tile', '--instrument'), pass: probe('go', '--gilt'),
        };
      });
      const at = `${width} ${theme}`;
      expect.soft({ at, ...got, stack: 0, pass: 0 }).toEqual({ at, sideways: 0, small: [], off: [], cut: [], names: 3, covered: false, stack: 0, pass: 0 });
      expect.soft(got.stack, `${at}: stack text`).toBeGreaterThanOrEqual(4.5);
      expect.soft(got.pass, `${at}: text on the accent`).toBeGreaterThanOrEqual(4.5);
    }
  }
});
