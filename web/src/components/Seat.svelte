<!-- SPDX-License-Identifier: Apache-2.0
  One seat: its life (40 at the start, CR 903.7), its commander in the
  command zone with the tax the next cast costs (CR 903.8), the commander
  damage it has taken (21 from one commander loses, CR 704.6c), its
  counts, and its battlefield, lands apart. -->
<script lang="ts">
  import type { CardView, PlayerView } from '../lib/types';
  import Card from './Card.svelte';

  let {
    p,
    you = false,
    active = false,
    priority = false,
    actions,
    selected,
    onpick,
    oninspect,
    cmdFrom,
  }: {
    p: PlayerView;
    you?: boolean;
    active?: boolean;
    priority?: boolean;
    actions: (id: number) => number;
    selected: (id: number) => boolean;
    onpick: (c: CardView) => void;
    oninspect: (c: CardView) => void;
    cmdFrom: (key: string) => string;
  } = $props();

  const lands = $derived(p.battlefield.filter((c) => /Land/.test(c.types) && !/Creature/.test(c.types)));
  const others = $derived(p.battlefield.filter((c) => !lands.includes(c)));
  const casts = $derived(p.commander_casts.reduce((a, b) => a + b, 0));
  const dmg = $derived(Object.entries(p.cmd_damage ?? {}));
  const pool = $derived(Object.entries(p.pool ?? {}).filter(([, n]) => n > 0));
  const lostWords: Record<string, string> = {
    life: 'out of life',
    commander_damage: '21 commander damage',
    empty_library: 'drew from an empty library',
    conceded: 'conceded',
    other: 'left the game',
  };
</script>

<section
  class="seat"
  class:you
  class:active
  class:lost={p.lost}
  aria-label="{p.name}{you ? ' (you)' : ''}, {p.life} life{active ? ', active player' : ''}"
  data-seat={p.seat}
>
  <header>
    <div class="who">
      <h2>{p.name}</h2>
      <div class="flags">
        {#if active}<span class="flag turn">{you ? 'Your turn' : 'Their turn'}</span>{/if}
        {#if priority && !p.lost}<span class="flag prio">Priority</span>{/if}
        {#if p.lost}<span class="flag out">Out: {lostWords[p.lost_to ?? 'other'] ?? p.lost_to}</span>{/if}
      </div>
    </div>
    <div class="life num" aria-label="{p.life} life"><span>{p.life}</span><small>life</small></div>
  </header>

  <div class="facts">
    <span title="Cards in hand">Hand <b class="num">{p.hand_size}</b></span>
    <span title="Cards in library">Library <b class="num">{p.library_size}</b></span>
    <span title="Cards in graveyard">Graveyard <b class="num">{p.graveyard_size}</b></span>
    {#if p.exile.length}<span>Exile <b class="num">{p.exile.length}</b></span>{/if}
    {#if pool.length}<span>Pool <b>{pool.map(([k, n]) => `${n}${k}`).join(' ')}</b></span>{/if}
  </div>

  <div class="command">
    <div class="cz" aria-label="Command zone">
      {#each p.commanders as c (c.id + c.name)}
        {#if p.command.some((x) => x.id === c.id)}
          <Card card={c} compact actions={actions(c.id)} selected={selected(c.id)} {onpick} {oninspect} />
        {:else}
          <span class="away">{c.name} is out of the command zone</span>
        {/if}
      {/each}
      <span class="tax" title="The next cast from the command zone costs this much more (CR 903.8)">
        Tax <b class="num">{2 * casts}</b>{#if casts}<small>&nbsp;after {casts} cast{casts > 1 ? 's' : ''}</small>{/if}
      </span>
    </div>
    {#if dmg.length}
      <ul class="cdmg" aria-label="Commander damage taken">
        {#each dmg as [k, n] (k)}
          <li class:near={n >= 15}><span>{cmdFrom(k)}</span> <b class="num">{n}</b>/21</li>
        {/each}
      </ul>
    {/if}
  </div>

  <div class="field" aria-label="{p.name}'s battlefield">
    {#if others.length === 0 && lands.length === 0}
      <p class="empty muted">No permanents</p>
    {/if}
    {#if others.length}
      <div class="row">
        {#each others as c (c.id)}
          <Card card={c} compact={!you} actions={actions(c.id)} selected={selected(c.id)} {onpick} {oninspect} />
        {/each}
      </div>
    {/if}
    {#if lands.length}
      <div class="row lands">
        {#each lands as c (c.id)}
          <Card card={c} compact actions={actions(c.id)} selected={selected(c.id)} {onpick} {oninspect} />
        {/each}
      </div>
    {/if}
  </div>
</section>

<style>
  .seat {
    display: grid;
    gap: 8px;
    align-content: start;
    min-width: 0;
    padding: 10px 12px 12px;
    border: 1px solid var(--line);
    border-radius: 12px;
    background: var(--surface);
  }
  .seat.active {
    border-color: var(--brass);
    box-shadow: inset 0 3px 0 var(--brass);
  }
  .seat.lost {
    opacity: 0.6;
  }
  header {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
    gap: 8px;
  }
  h2 {
    font-size: 18px;
  }
  .flags {
    display: flex;
    gap: 4px;
    flex-wrap: wrap;
    margin-top: 3px;
  }
  .flag {
    font-size: 11.5px;
    padding: 1px 6px;
    border-radius: 10px;
    border: 1px solid var(--line);
  }
  .flag.turn {
    border-color: var(--brass);
    color: var(--brass);
  }
  .flag.prio {
    border-color: var(--accent);
    color: var(--accent);
  }
  .flag.out {
    border-color: var(--danger);
    color: var(--danger);
  }
  .life {
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    font-family: var(--serif);
  }
  .life span {
    font-size: 40px;
    line-height: 0.9;
    font-weight: 600;
    letter-spacing: -0.02em;
  }
  .you .life span {
    font-size: 48px;
  }
  .life small {
    font: 11px var(--sans);
    color: var(--muted);
  }
  .facts {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 12px;
    font-size: 12.5px;
    color: var(--muted);
  }
  .facts b {
    color: var(--ink);
  }
  .command {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    align-items: center;
  }
  .cz {
    display: flex;
    gap: 8px;
    align-items: center;
    padding: 4px 8px 4px 4px;
    border: 1px dashed var(--brass);
    border-radius: 10px;
  }
  .away {
    font-size: 12px;
    color: var(--muted);
    max-width: 130px;
  }
  .tax {
    font-size: 12px;
    color: var(--muted);
  }
  .tax b {
    color: var(--ink);
    font: 600 16px var(--serif);
  }
  .cdmg {
    list-style: none;
    margin: 0;
    padding: 0;
    font-size: 12px;
    display: grid;
    gap: 2px;
  }
  .cdmg li.near b {
    color: var(--danger);
  }
  .field {
    display: grid;
    gap: 8px;
    padding: 8px;
    border-radius: 10px;
    background: var(--felt);
    min-height: 70px;
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .field:has(.empty) {
    min-height: 0;
    padding: 6px 8px;
  }
  .empty {
    margin: 0;
    font-size: 12.5px;
  }
</style>
