<!-- SPDX-License-Identifier: Apache-2.0
  The lobby: choose a deck, start a four-seat Commander table (you and
  three bots), resume a table by its link, or import a deck. -->
<script lang="ts">
  import { onMount } from 'svelte';
  import { call } from '../lib/api';
  import { go } from '../lib/nav.svelte';
  import type { DeckSummary, LobbyInfo, Started } from '../lib/types';
  import ErrorState from '../components/ErrorState.svelte';
  import Mana from '../components/Mana.svelte';
  import ThemeSwitch from '../components/ThemeSwitch.svelte';

  let info = $state<LobbyInfo | null>(null);
  let decks = $state<DeckSummary[]>([]);
  let fail = $state<{ status: number; message: string } | null>(null);
  let query = $state('');
  let playableOnly = $state(false);
  let pick = $state('');
  let bots = $state(3);
  let starting = $state(false);
  let startErr = $state('');
  let resume = $state('');
  let resumeErr = $state('');
  let imp = $state({ name: '', commander: '', list: '' });
  let impMsg = $state<{ ok: boolean; text: string } | null>(null);
  let importing = $state(false);

  const shown = $derived(
    decks.filter(
      (d) =>
        (!playableOnly || d.playable) &&
        (query.trim() === '' ||
          `${d.name} ${d.commander} ${d.identity}`.toLowerCase().includes(query.trim().toLowerCase())),
    ),
  );
  const chosen = $derived(decks.find((d) => d.id === pick));

  async function load() {
    const l = await call<LobbyInfo>('/api/lobby');
    if (!l.ok) {
      fail = { status: l.status, message: l.message };
      return;
    }
    fail = null;
    info = l.data;
    const d = await call<DeckSummary[]>('/api/decks');
    if (d.ok) {
      decks = d.data;
      if (!pick) pick = decks.find((x) => x.playable)?.id ?? '';
    }
  }

  async function start() {
    if (!chosen) return;
    starting = true;
    startErr = '';
    const r = await call<Started>('/api/tables', { method: 'POST', body: { deck: chosen.id, bots } });
    starting = false;
    if (r.ok) {
      go(r.data.join);
      return;
    }
    startErr =
      r.status === 0
        ? 'The server did not answer. Check that it is running and try again.'
        : r.code === 'table_limit'
          ? `Every table is in play (${info?.table_cap ?? ''} at most). Finish or concede one, then start again.`
          : r.message;
  }

  function doResume(e: SubmitEvent) {
    e.preventDefault();
    resumeErr = '';
    try {
      const u = new URL(resume.trim(), location.origin);
      if (!/^\/t\/[^/]+\/?$/.test(u.pathname) || !u.searchParams.get('token')) throw new Error('shape');
      go(u.pathname + u.search);
    } catch {
      resumeErr = 'Paste the whole join link: it looks like /t/<table>?seat=0&token=<letters and digits>.';
    }
  }

  async function doImport(e: SubmitEvent) {
    e.preventDefault();
    importing = true;
    impMsg = null;
    const r = await call<DeckSummary>('/api/decks', { method: 'POST', body: imp });
    importing = false;
    if (!r.ok) {
      impMsg = { ok: false, text: r.message };
      return;
    }
    if (r.data.saved === false) {
      impMsg = {
        ok: false,
        text: `"${r.data.name}" was not kept, because it cannot be played: ${r.data.problem ?? `${r.data.unsupported} cards the engine cannot play`}.`,
      };
      return;
    }
    decks = [...decks, r.data];
    pick = r.data.id;
    impMsg = {
      ok: r.data.playable,
      text: r.data.playable
        ? `Imported "${r.data.name}". It is ready to play.`
        : `Imported "${r.data.name}", but it cannot be played yet: ${r.data.problem ?? `${r.data.unsupported} cards the engine cannot play`}.`,
    };
  }

  async function remove(d: DeckSummary) {
    const r = await call<object>(`/api/decks/${encodeURIComponent(d.id)}`, { method: 'DELETE', body: {} });
    if (r.ok) {
      decks = decks.filter((x) => x.id !== d.id);
      pick = decks.find((x) => x.playable)?.id ?? '';
    } else {
      startErr = r.message;
    }
  }

  function why(d: DeckSummary): string {
    if (d.playable) return 'Ready to play';
    if (d.unsupported) return `${d.unsupported} card${d.unsupported > 1 ? 's' : ''} the engine cannot play yet`;
    return d.problem ?? 'Not playable';
  }

  onMount(load);
</script>

{#if fail}
  {#if fail.status === 0}
    <ErrorState title="The server is unreachable" body="Nothing answered at this address. Start gx-web (or check its address), then try again." retry={load} />
  {:else}
    <ErrorState title="This server runs no lobby" body="It plays one pre-made table only (the demo or the classic table). Open the join link it printed when it started." />
  {/if}
{:else}
  <div class="lobby">
    <header class="hero">
      <div class="word">
        <h1>gaussian</h1>
        <svg viewBox="0 0 300 40" aria-hidden="true"><path d="M2 36 C 70 36, 110 4, 150 4 S 230 36, 298 36" /></svg>
      </div>
      <p class="lede">Commander for four: you and three bots, forty life each, every rule checked by the engine.</p>
      <ThemeSwitch />
    </header>

    {#if info}
      <ul class="status" aria-label="This server">
        <li class:off={!info.carddb}>{info.carddb ? 'Card details are on.' : 'Card details are unavailable: no card data set is configured.'}</li>
        <li class:off={!info.persisted}>{info.persisted ? 'Imported decks are kept on this server.' : 'Imported decks last until the server restarts.'}</li>
        <li><span class="num">{info.tables}</span> of <span class="num">{info.table_cap}</span> tables in play.</li>
        {#if !info.cards}<li class="off">The card release is absent: no deck can be played.</li>{/if}
      </ul>
    {/if}

    <main class="grid">
      <section class="decks" aria-labelledby="dh">
        <div class="dhead">
          <h2 id="dh">Choose a deck</h2>
          <label class="pl"><input type="checkbox" bind:checked={playableOnly} /> Playable only</label>
        </div>
        <label class="sr-only" for="q">Search decks</label>
        <input id="q" class="field" type="search" placeholder="Search by commander, deck or colour (W U B R G)" bind:value={query} />
        <div class="list" role="radiogroup" aria-label="Decks">
          {#each shown as d (d.id)}
            <button type="button" role="radio" aria-checked={pick === d.id} class="deck" class:on={pick === d.id} class:no={!d.playable} data-deck={d.id} onclick={() => (pick = d.id)}>
              <span class="id">{#if d.identity}<Mana letters={d.identity} size={15} />{:else}<span class="muted">—</span>{/if}</span>
              <span class="main">
                <span class="cmd">{d.commander || d.name}</span>
                <span class="sub">{d.commander && d.name !== d.commander ? `${d.name}. ` : ''}{d.source === 'saved' ? 'Imported. ' : 'Built in. '}{d.cards} cards.</span>
              </span>
              <span class="state" class:bad={!d.playable}>{why(d)}</span>
            </button>
          {:else}
            <p class="muted">{decks.length ? 'No deck matches.' : 'No decks yet.'}</p>
          {/each}
        </div>
      </section>

      <div class="right">
        <section class="start" aria-labelledby="sh">
          <h2 id="sh">Start a table</h2>
          {#if chosen}
            <p class="pickd">
              <b>{chosen.commander || chosen.name}</b>
              {#if chosen.identity}<Mana letters={chosen.identity} />{/if}
              <a href="/decks/{chosen.id}" onclick={(e) => { e.preventDefault(); go(`/decks/${chosen.id}`); }}>See the cards</a>
            </p>
            {#if !chosen.playable}<p class="bad">{why(chosen)}.</p>{/if}
            {#if chosen.source === 'saved'}<button type="button" class="btn" onclick={() => remove(chosen)}>Delete this imported deck</button>{/if}
          {:else}
            <p class="muted">Choose a deck first.</p>
          {/if}
          <div class="seats" aria-hidden="true">
            <span class="s you">You</span><span class="s">Bot</span><span class="s">Bot</span><span class="s">Bot</span>
          </div>
          <label class="bl">
            Seats
            <select class="field" bind:value={bots}>
              <option value={3}>You and three bots</option>
              <option value={2} disabled>You, a friend and two bots (not built yet)</option>
            </select>
          </label>
          <button class="btn primary go" disabled={!chosen?.playable || starting} onclick={start}>
            {starting ? 'Starting the table…' : 'Start the table'}
          </button>
          {#if startErr}<p class="bad" role="alert">{startErr}</p>{/if}
        </section>

        <section aria-labelledby="rh">
          <h2 id="rh">Resume a table</h2>
          <form class="row" onsubmit={doResume}>
            <label class="sr-only" for="rl">Join link</label>
            <input id="rl" class="field" placeholder="Paste a join link" bind:value={resume} />
            <button class="btn">Open</button>
          </form>
          {#if resumeErr}<p class="bad" role="alert">{resumeErr}</p>{/if}
        </section>

        <section aria-labelledby="ih">
          <details>
            <summary><h2 id="ih">Import a deck</h2></summary>
            {#if info && !info.carddb}
              <p class="muted">Importing needs card details, which are unavailable on this server.</p>
            {:else}
              <form class="imp" onsubmit={doImport}>
                <label>Deck name <input class="field" maxlength="80" bind:value={imp.name} /></label>
                <label>Commander <input class="field" required bind:value={imp.commander} /></label>
                <label>
                  The other 99, one per line (<span class="muted">"1 Card name" or "Card name"</span>)
                  <textarea class="field" rows="8" required bind:value={imp.list}></textarea>
                </label>
                <button class="btn" disabled={importing}>{importing ? 'Importing…' : 'Import the deck'}</button>
              </form>
              {#if impMsg}<p class:bad={!impMsg.ok} class:good={impMsg.ok} role="status">{impMsg.text}</p>{/if}
            {/if}
          </details>
        </section>
      </div>
    </main>
  </div>
{/if}

<style>
  .lobby {
    max-width: 1180px;
    margin: 0 auto;
    padding: 24px 16px 48px;
    display: grid;
    gap: 20px;
  }
  .hero {
    display: grid;
    grid-template-columns: auto 1fr auto;
    align-items: end;
    gap: 8px 28px;
  }
  .word h1 {
    font-size: clamp(44px, 7vw, 76px);
    font-weight: 500;
    letter-spacing: -0.03em;
    line-height: 0.95;
  }
  .word svg {
    display: block;
    width: 100%;
    height: 22px;
    margin-top: 4px;
  }
  .word path {
    fill: none;
    stroke: var(--brass);
    stroke-width: 2.5;
    stroke-linecap: round;
  }
  .lede {
    margin: 0 0 10px;
    max-width: 46ch;
    font: 18px/1.4 var(--serif);
    color: var(--muted);
  }
  .status {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-wrap: wrap;
    gap: 6px 22px;
    font-size: 13.5px;
  }
  .status li {
    padding-left: 14px;
    position: relative;
  }
  .status li::before {
    content: '';
    position: absolute;
    left: 0;
    top: 6px;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--ok);
  }
  .status li.off::before {
    background: transparent;
    border: 1.5px solid var(--danger);
  }
  .grid {
    display: grid;
    grid-template-columns: minmax(0, 1.5fr) minmax(0, 1fr);
    gap: 24px;
    align-items: start;
  }
  h2 {
    font-size: 22px;
  }
  .decks {
    display: grid;
    gap: 10px;
  }
  .dhead {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
  }
  .pl {
    font-size: 13.5px;
  }
  .list {
    display: grid;
    border: 1px solid var(--line);
    border-radius: 12px;
    overflow: hidden;
    background: var(--surface);
  }
  .deck {
    display: grid;
    grid-template-columns: 70px minmax(0, 1fr) auto;
    align-items: center;
    gap: 12px;
    padding: 12px 14px;
    border: 0;
    border-bottom: 1px solid var(--line);
    background: transparent;
    text-align: left;
    cursor: pointer;
  }
  .deck:last-child {
    border-bottom: 0;
  }
  .deck:hover {
    background: var(--raised);
  }
  .deck.on {
    background: var(--raised);
    box-shadow: inset 4px 0 0 var(--accent);
  }
  .main {
    display: grid;
    min-width: 0;
  }
  .cmd {
    font: 600 17px/1.2 var(--serif);
  }
  .sub {
    font-size: 12.5px;
    color: var(--muted);
  }
  .state {
    font-size: 12.5px;
    color: var(--ok);
    text-align: right;
    max-width: 210px;
  }
  .state.bad,
  .bad {
    color: var(--danger);
  }
  .good {
    color: var(--ok);
  }
  .right {
    display: grid;
    gap: 22px;
  }
  .right section {
    display: grid;
    gap: 10px;
  }
  .start {
    padding: 16px;
    border: 2px solid var(--accent);
    border-radius: 14px;
    background: var(--raised);
  }
  .pickd {
    margin: 0;
    display: flex;
    gap: 8px;
    align-items: center;
    flex-wrap: wrap;
  }
  .pickd b {
    font: 600 19px var(--serif);
  }
  .seats {
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    gap: 6px;
  }
  .s {
    text-align: center;
    padding: 8px 0;
    font-size: 12.5px;
    border: 1px dashed var(--line);
    border-radius: 8px;
    color: var(--muted);
  }
  .s.you {
    border: 1.5px solid var(--brass);
    color: var(--ink);
    font-weight: 600;
  }
  .bl {
    display: grid;
    gap: 4px;
    font-size: 13.5px;
  }
  .go {
    justify-self: start;
    min-height: 44px;
    padding: 8px 22px;
    font-size: 16px;
  }
  .row {
    display: flex;
    gap: 8px;
  }
  details summary {
    cursor: pointer;
    list-style-position: outside;
  }
  details summary h2 {
    display: inline;
  }
  .imp {
    display: grid;
    gap: 10px;
    margin-top: 10px;
  }
  .imp label {
    display: grid;
    gap: 4px;
    font-size: 13.5px;
  }
  p {
    margin: 0;
  }
  @media (max-width: 860px) {
    .hero {
      grid-template-columns: 1fr;
    }
    .grid {
      grid-template-columns: minmax(0, 1fr);
    }
    .right {
      order: -1;
    }
    .deck {
      grid-template-columns: 56px minmax(0, 1fr);
    }
    .state {
      grid-column: 2;
      text-align: left;
    }
  }
</style>
