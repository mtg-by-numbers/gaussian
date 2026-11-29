<!-- SPDX-License-Identifier: Apache-2.0
  One deck: its cards grouped by type, each with its facts from the card
  data set and whether the engine can play it; why the deck is or is not
  offered for play. -->
<script lang="ts">
  import { onMount } from 'svelte';
  import { call } from '../lib/api';
  import { go } from '../lib/nav.svelte';
  import type { CardFacts, DeckSummary } from '../lib/types';
  import CardFactsView from '../components/CardFacts.svelte';
  import ErrorState from '../components/ErrorState.svelte';
  import Mana from '../components/Mana.svelte';
  import ThemeSwitch from '../components/ThemeSwitch.svelte';
  import TypeIcon from '../components/TypeIcon.svelte';

  let { id }: { id: string } = $props();
  let deck = $state<DeckSummary | null>(null);
  let cards = $state<CardFacts[]>([]);
  let fail = $state<{ status: number; message: string } | null>(null);
  let sel = $state<CardFacts | null>(null);
  let onlyBad = $state(false);

  const order = ['Commander', 'Creature', 'Planeswalker', 'Instant', 'Sorcery', 'Artifact', 'Enchantment', 'Battle', 'Land', 'Other'];
  function group(c: CardFacts): string {
    if (c.commander) return 'Commander';
    const t = c.type_line ?? '';
    return order.slice(1, -1).find((k) => t.includes(k)) ?? 'Other';
  }
  const groups = $derived(
    order
      .map((g) => ({ g, cs: cards.filter((c) => group(c) === g && (!onlyBad || !c.supported)) }))
      .filter((x) => x.cs.length),
  );
  const carddb = $derived(cards.some((c) => c.commander_legality !== undefined));
  const bad = $derived(cards.filter((c) => !c.supported));

  async function load() {
    const r = await call<{ deck: DeckSummary; cards: CardFacts[] }>(`/api/decks/${encodeURIComponent(id)}`);
    if (!r.ok) {
      fail = { status: r.status, message: r.message };
      return;
    }
    fail = null;
    deck = r.data.deck;
    cards = r.data.cards;
    sel = cards[0] ?? null;
  }
  onMount(load);
</script>

{#if fail}
  {#if fail.status === 0}
    <ErrorState title="The server is unreachable" body="Nothing answered at this address. Check that gx-web is running, then try again." retry={load} />
  {:else}
    <ErrorState title="No such deck" body="This server has no deck with that id. It may have been imported on a server that has since restarted without a data directory." />
  {/if}
{:else if deck}
  <div class="dv">
    <header>
      <a href="/" class="back" onclick={(e) => { e.preventDefault(); go('/'); }}>Lobby</a>
      <ThemeSwitch />
    </header>
    <section class="top">
      <h1>{deck.commander || deck.name}</h1>
      <p class="sub">
        {#if deck.identity}<Mana letters={deck.identity} size={18} />{/if}
        <span>{deck.name !== deck.commander ? deck.name + '. ' : ''}{deck.cards} cards, {deck.source === 'saved' ? 'imported' : 'built in'}.</span>
      </p>
      {#if deck.playable}
        <p class="ok">Ready to play: every card is one the engine plays, and the deck is a legal Commander deck.</p>
      {:else}
        <p class="bad">
          Not offered for play:
          {deck.unsupported ? `${deck.unsupported} card${deck.unsupported > 1 ? 's' : ''} the engine cannot play yet` : deck.problem}.
          {#if bad.length}<button class="btn quiet" onclick={() => (onlyBad = !onlyBad)}>{onlyBad ? 'Show every card' : 'Show only those'}</button>{/if}
        </p>
      {/if}
      {#if !carddb}<p class="muted">Card details are unavailable on this server: names and the engine's verdicts only.</p>{/if}
    </section>
    <div class="cols">
      <div class="list">
        {#each groups as { g, cs } (g)}
          <section aria-labelledby="g-{g}">
            <h2 id="g-{g}">{g} <span class="muted num">{cs.reduce((a, c) => a + (c.count ?? 1), 0)}</span></h2>
            <ul>
              {#each cs as c (c.oracle_id)}
                <li>
                  <button class="row" class:on={sel === c} class:no={!c.supported} onclick={() => (sel = c)}>
                    <span class="n num">{c.count ?? 1}</span>
                    <TypeIcon types={c.type_line ?? ''} />
                    <span class="nm">{c.name}</span>
                    {#if !c.supported}<span class="flag">Not yet</span>{/if}
                    {#if c.commander_legality && c.commander_legality !== 'legal'}<span class="flag">{c.commander_legality}</span>{/if}
                    {#if c.mana_cost}<Mana cost={c.mana_cost} size={14} />{/if}
                  </button>
                </li>
              {/each}
            </ul>
          </section>
        {/each}
      </div>
      <aside class="detail">
        {#if sel}<CardFactsView c={sel} {carddb} />{/if}
      </aside>
    </div>
  </div>
{:else}
  <p class="muted loading">Reading the deck…</p>
{/if}

<style>
  .dv {
    max-width: 1180px;
    margin: 0 auto;
    padding: 18px 16px 48px;
    display: grid;
    gap: 18px;
  }
  header {
    display: flex;
    justify-content: space-between;
    align-items: center;
  }
  .back {
    font-size: 14px;
  }
  .back::before {
    content: '‹ ';
  }
  .top {
    display: grid;
    gap: 6px;
  }
  h1 {
    font-size: clamp(30px, 5vw, 46px);
    font-weight: 500;
  }
  .sub {
    display: flex;
    gap: 8px;
    align-items: center;
    margin: 0;
    color: var(--muted);
  }
  .ok {
    color: var(--ok);
    margin: 0;
  }
  .bad {
    color: var(--danger);
    margin: 0;
  }
  .cols {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 380px;
    gap: 24px;
    align-items: start;
  }
  .list {
    columns: 2 300px;
    column-gap: 24px;
  }
  .list section {
    break-inside: avoid;
    margin-bottom: 14px;
  }
  h2 {
    font-size: 17px;
    margin-bottom: 4px;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .row {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 4px 6px;
    border: 0;
    border-radius: 6px;
    background: transparent;
    text-align: left;
    cursor: pointer;
  }
  .row:hover,
  .row.on {
    background: var(--surface);
  }
  .row.on {
    box-shadow: inset 3px 0 0 var(--accent);
  }
  .n {
    width: 18px;
    text-align: right;
    color: var(--muted);
  }
  .nm {
    flex: 1;
    font-family: var(--serif);
  }
  .row.no .nm {
    text-decoration: underline wavy var(--danger);
  }
  .flag {
    font-size: 11px;
    color: var(--danger);
    border: 1px solid var(--danger);
    border-radius: 4px;
    padding: 0 4px;
  }
  .detail {
    position: sticky;
    top: 12px;
    padding: 16px;
    border: 1px solid var(--line);
    border-radius: 12px;
    background: var(--surface);
  }
  .loading {
    text-align: center;
    margin-top: 30vh;
  }
  @media (max-width: 860px) {
    .cols {
      grid-template-columns: minmax(0, 1fr);
    }
    .detail {
      position: static;
      order: -1;
    }
  }
</style>
