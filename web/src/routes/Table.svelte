<!-- SPDX-License-Identifier: Apache-2.0
  The four-seat Commander table: three opponents across the top, your
  seat and hand below, and at the side the pending decision, the stack
  and the game's log. The board is re-read after every answer (the
  server runs the bots to your next decision before it replies). -->
<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import { call, tablePath } from '../lib/api';
  import { go } from '../lib/nav.svelte';
  import type { CardFacts, CardView, LogEntry, Option, View } from '../lib/types';
  import Card from '../components/Card.svelte';
  import CardFactsView from '../components/CardFacts.svelte';
  import Decision from '../components/Decision.svelte';
  import ErrorState from '../components/ErrorState.svelte';
  import Seat from '../components/Seat.svelte';
  import StepTrack from '../components/StepTrack.svelte';
  import ThemeSwitch from '../components/ThemeSwitch.svelte';

  let { id, token }: { id: string; token: string } = $props();

  let view = $state<View | null>(null);
  let log = $state<LogEntry[]>([]);
  let fail = $state<{ status: number; message: string } | null>(null);
  let note = $state('');
  let busy = $state(false);
  let chosen = $state<number[]>([]);
  let order = $state<number[]>([]);
  let inspect = $state<CardFacts | null>(null);
  let conceding = $state(false);
  let seed = $state<string | null>(null);
  let dock: Decision | undefined = $state();
  let lastSeq = -1;
  let timer: ReturnType<typeof setTimeout> | undefined;

  const d = $derived(view?.decision ?? null);
  const me = $derived(view?.players.find((p) => p.seat === view?.viewer));
  const others = $derived(view?.players.filter((p) => p.seat !== view?.viewer) ?? []);

  async function load() {
    clearTimeout(timer);
    if (!token) {
      fail = { status: 401, message: '' };
      return;
    }
    const r = await call<View>(tablePath(id, 'view', token));
    if (!r.ok) {
      fail = { status: r.status, message: r.message };
      return;
    }
    fail = null;
    view = r.data;
    const dec = r.data.decision;
    if (dec && dec.seq !== lastSeq) {
      lastSeq = dec.seq;
      chosen = [];
      order = dec.options.map((o) => o.index);
    }
    const since = log.length ? log[log.length - 1].event.seq + 1 : 1;
    const ev = await call<LogEntry[]>(tablePath(id, 'events', token, `&since=${since}`));
    if (ev.ok) log = [...log, ...ev.data].slice(-400);
    if (r.data.over && seed === null) {
      // The seed is a 64-bit number: read its digits from the text, since
      // a JavaScript number would round it.
      try {
        const t = await (await fetch(`/api/tables/${encodeURIComponent(id)}/matches`, { cache: 'no-store' })).text();
        const d = t.match(/"seed":(-?\d+)/)?.[1];
        if (d) seed = BigInt.asUintN(64, BigInt(d)).toString();
      } catch {
        /* the seed stays unshown */
      }
    }
    if (!r.data.over && !dec) timer = setTimeout(load, 800);
  }

  async function answer(choices: number[]) {
    if (!d || busy) return;
    busy = true;
    note = '';
    const r = await call(tablePath(id, 'intent', token), {
      method: 'POST',
      token,
      body: { seq: d.seq, player: view?.viewer ?? 0, choices },
    });
    if (!r.ok) note = r.status === 0 ? 'The server did not answer. Try again.' : `Not accepted: ${r.message}`;
    await load();
    busy = false;
  }

  async function concede() {
    busy = true;
    const r = await call(`/api/concede?token=${encodeURIComponent(token)}`, { method: 'POST', body: {} });
    if (!r.ok) note = `Not accepted: ${r.message}`;
    conceding = false;
    await load();
    busy = false;
  }

  function optionsOf(cardId: number): Option[] {
    return d ? d.options.filter((o) => o.obj === cardId) : [];
  }

  function pickCard(c: CardView) {
    const opts = optionsOf(c.id);
    if (!d || !opts.length) return;
    if (opts.length > 1) {
      document.querySelector<HTMLButtonElement>(`[data-opt="${opts[0].index}"]`)?.focus();
      return;
    }
    const o = opts[0];
    if (d.kind === 'attackers' || d.kind === 'blockers') {
      chosen = chosen.includes(o.index) ? chosen.filter((i) => i !== o.index) : [...chosen, o.index];
    } else if (d.kind !== 'trigger_order') {
      answer([o.index]);
    }
  }

  async function inspectCard(c: CardView) {
    if (c.face_down) return;
    const r = await call<CardFacts>(`/api/card?name=${encodeURIComponent(c.name)}`);
    inspect = r.ok
      ? r.data
      : { oracle_id: '', name: c.name, supported: true, reasons: [], type_line: c.types, mana_cost: c.mana_cost };
  }

  function names(objId: number | undefined): string {
    for (const p of view?.players ?? []) {
      for (const z of [p.battlefield, p.hand, p.command, p.commanders, p.graveyard]) {
        const c = z.find((x) => x.id === objId);
        if (c) return c.name;
      }
    }
    return 'The card';
  }

  function cmdFrom(key: string): string {
    const m = key.match(/^seat(\d+):/);
    if (m) return view?.players[+m[1]]?.name ?? `Seat ${m[1]}`;
    for (const p of view?.players ?? []) {
      if (p.commanders.some((c) => String(c.id) === key)) return `${p.commanders[0]?.name ?? 'Commander'} (${p.name})`;
    }
    return 'A commander';
  }

  function onkey(e: KeyboardEvent) {
    const t = e.target as HTMLElement;
    if (t.closest('input, textarea, select') || e.ctrlKey || e.metaKey || e.altKey) return;
    if (e.key === 'Escape') {
      inspect = null;
      conceding = false;
      return;
    }
    if (!d || busy) return;
    if (/^[1-9]$/.test(e.key)) {
      const o = dock?.shown()[+e.key - 1];
      if (!o) return;
      e.preventDefault();
      if (d.kind === 'attackers' || d.kind === 'blockers') {
        chosen = chosen.includes(o.index) ? chosen.filter((i) => i !== o.index) : [...chosen, o.index];
      } else if (d.kind !== 'trigger_order') answer([o.index]);
    } else if (e.key === 'p' || e.key === 'P') {
      const pass = d.options.find((o) => o.kind === 'pass');
      if (pass) {
        e.preventDefault();
        answer([pass.index]);
      }
    } else if (e.key === 'Enter' && !t.closest('button, a, summary')) {
      if (d.kind === 'attackers' || d.kind === 'blockers') answer(chosen);
      else if (d.kind === 'trigger_order') answer(order);
    }
  }

  const result = $derived.by(() => {
    if (!view?.over) return '';
    if (view.winner === undefined || view.winner === null) return view.draw ? 'The game is a draw' : 'The game is over';
    return view.winner === view.viewer ? 'You won' : `${view.players[view.winner]?.name ?? 'Another seat'} won`;
  });

  onMount(() => {
    addEventListener('keydown', onkey);
    load();
  });
  onDestroy(() => {
    removeEventListener('keydown', onkey);
    clearTimeout(timer);
  });
</script>

{#if fail}
  {#if fail.status === 0}
    <ErrorState title="The server is unreachable" body="Nothing answered at this address. Check that gx-web is still running, then try again." retry={load} />
  {:else if fail.status === 401 || fail.status === 403}
    <ErrorState title="This link's seat token is not valid" body="The link is missing its token or holds another table's. Use the exact join link the lobby or the server printed." />
  {:else if fail.status === 404}
    <ErrorState title="This table is gone" body="It ended and made room for another, or the server restarted. Start a new table from the lobby." />
  {:else}
    <ErrorState title="The table could not be read" body={fail.message} retry={load} />
  {/if}
{:else if !view}
  <p class="loading">Seating the table…</p>
{:else}
  <div class="table">
    <header class="bar">
      <a class="mark" href="/" onclick={(e) => { e.preventDefault(); go('/'); }}>gaussian</a>
      <StepTrack step={view.step} turn={view.turn} who={view.players[view.active]?.name === 'You' ? 'your turn' : `${view.players[view.active]?.name}'s turn`} />
      <div class="tools">
        <ThemeSwitch />
        {#if !view.over}
          {#if conceding}
            <span class="sure">Concede this game?</span>
            <button class="btn danger" disabled={busy} onclick={concede}>Concede</button>
            <button class="btn quiet" onclick={() => (conceding = false)}>Keep playing</button>
          {:else}
            <button class="btn quiet" onclick={() => (conceding = true)}>Concede…</button>
          {/if}
        {/if}
      </div>
    </header>

    <div class="opps">
      {#each others as p (p.seat)}
        <Seat {p} active={view.active === p.seat} priority={view.priority === p.seat}
          actions={(i) => optionsOf(i).length} selected={(i) => optionsOf(i).some((o) => chosen.includes(o.index))}
          onpick={pickCard} oninspect={inspectCard} {cmdFrom} />
      {/each}
    </div>

    {#if me}
      <div class="mine">
        <section class="hand" aria-label="Your hand, {me.hand.length} cards">
          <h2>Your hand <span class="muted num">{me.hand.length}</span></h2>
          <div class="cards">
            {#each me.hand as c (c.id)}
              <Card card={c} actions={optionsOf(c.id).length} selected={optionsOf(c.id).some((o) => chosen.includes(o.index))} onpick={pickCard} oninspect={inspectCard} />
            {:else}
              <p class="muted small">No cards in hand</p>
            {/each}
          </div>
        </section>
        <Seat p={me} you active={view.active === me.seat} priority={view.priority === me.seat}
          actions={(i) => optionsOf(i).length} selected={(i) => optionsOf(i).some((o) => chosen.includes(o.index))}
          onpick={pickCard} oninspect={inspectCard} {cmdFrom} />
      </div>
    {/if}

    <aside class="side">
      <div class="decision" class:waiting={!d}>
        {#if view.over}
          <section class="end" aria-labelledby="endh">
            <h2 id="endh">{result}</h2>
            <ul>
              {#each view.players as p (p.seat)}
                <li>
                  <b>{p.name}</b>: {p.lost ? (p.lost_to === 'commander_damage' ? '21 commander damage' : p.lost_to === 'empty_library' ? 'drew from an empty library' : p.lost_to === 'life' ? 'out of life' : (p.lost_to ?? 'left')) : `${p.life} life`}
                </li>
              {/each}
            </ul>
            {#if seed !== null}<p class="muted small">Game seed {seed}: the deal can be replayed with it.</p>{/if}
            <div class="acts">
              <button class="btn primary" onclick={() => go('/')}>Start another table</button>
            </div>
          </section>
        {:else if d}
          <Decision bind:this={dock} {d} {busy} bind:chosen bind:order {names} onanswer={answer} />
        {:else}
          <p class="muted">The other seats are playing…</p>
        {/if}
        {#if note}<p class="note" role="status">{note}</p>{/if}
      </div>

      <section class="stack" aria-label="The stack">
        <h2>Stack</h2>
        {#if view.stack.length}
          <ol>
            {#each view.stack as s (s.id)}
              <li><b>{s.name}</b> <span class="muted">{s.kind}, {view.players[s.controller]?.name}</span></li>
            {/each}
          </ol>
        {:else}
          <p class="muted small">Empty</p>
        {/if}
      </section>

      <section class="log" aria-label="Game log">
        <h2>Log</h2>
        <ol>
          {#each log.filter((l) => l.event.kind !== 'decision_ask' && l.event.to !== 'none').slice(-60) as l (l.event.seq)}
            <li class="k-{l.event.kind}">{l.line}</li>
          {/each}
        </ol>
      </section>
    </aside>

    {#if inspect}
      <div class="inspect" role="dialog" aria-modal="false" aria-label="Card details">
        <CardFactsView c={inspect} carddb={inspect.commander_legality !== undefined} onclose={() => (inspect = null)} />
      </div>
    {/if}
  </div>
{/if}

<style>
  .loading {
    margin: 30vh auto;
    text-align: center;
    font-family: var(--serif);
    font-size: 22px;
  }
  .table {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 340px;
    grid-template-areas: 'bar bar' 'opps side' 'mine side';
    grid-template-rows: auto auto 1fr;
    gap: var(--gap);
    padding: 10px 14px 14px;
    min-height: 100vh;
  }
  .bar {
    grid-area: bar;
    display: flex;
    align-items: center;
    gap: 16px;
    min-width: 0;
  }
  .mark {
    font: 600 22px var(--serif);
    color: var(--ink);
    text-decoration: none;
  }
  .tools {
    margin-left: auto;
    display: flex;
    gap: 6px;
    align-items: center;
  }
  .sure {
    font-size: 13px;
  }
  .opps {
    grid-area: opps;
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: var(--gap);
  }
  .mine {
    grid-area: mine;
    display: grid;
    gap: var(--gap);
    align-content: start;
  }
  .hand h2,
  .side h2 {
    font-size: 15px;
    margin-bottom: 6px;
  }
  .hand {
    padding: 10px 12px 12px;
    border: 1px solid var(--brass);
    border-radius: 12px;
    background: var(--surface);
  }
  .hand .cards {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .side {
    grid-area: side;
    display: flex;
    flex-direction: column;
    gap: var(--gap);
    min-width: 0;
  }
  .decision {
    padding: 14px;
    border: 2px solid var(--accent);
    border-radius: 12px;
    background: var(--raised);
  }
  .decision.waiting {
    border-color: var(--line);
  }
  .note {
    margin: 8px 0 0;
    color: var(--danger);
    font-size: 13.5px;
  }
  .stack,
  .log {
    padding: 10px 12px;
    border: 1px solid var(--line);
    border-radius: 12px;
    background: var(--surface);
  }
  .stack ol,
  .log ol {
    margin: 0;
    padding-left: 18px;
    font-size: 13px;
  }
  .log {
    flex: 1;
    min-height: 140px;
    max-height: 46vh;
    overflow: auto;
  }
  .log li {
    margin: 1px 0;
  }
  .log .k-decision_ask {
    color: var(--accent);
  }
  .log .k-player_lost {
    color: var(--danger);
    font-weight: 600;
  }
  .small {
    font-size: 12.5px;
    margin: 0;
  }
  .end {
    display: grid;
    gap: 8px;
  }
  .end h2 {
    font-size: 28px;
  }
  .end ul {
    margin: 0;
    padding-left: 18px;
  }
  .acts {
    display: flex;
    gap: 8px;
  }
  .inspect {
    position: fixed;
    right: 14px;
    bottom: 14px;
    width: min(380px, calc(100vw - 28px));
    max-height: 80vh;
    overflow: auto;
    padding: 14px;
    border: 1px solid var(--line);
    border-radius: 12px;
    background: var(--surface);
    box-shadow: 0 12px 40px rgb(0 0 0 / 0.25);
    z-index: 5;
  }
  @media (max-width: 1100px) {
    .opps {
      grid-template-columns: minmax(0, 1fr);
    }
  }
  @media (max-width: 820px) {
    .table {
      grid-template-columns: minmax(0, 1fr);
      grid-template-areas: 'bar' 'side' 'mine' 'opps';
      padding: 8px 16px 16px;
    }
    .bar {
      flex-wrap: wrap;
      gap: 8px;
    }
    .decision {
      position: sticky;
      top: 0;
      z-index: 3;
      max-height: 55vh;
      overflow: auto;
    }
    .log {
      max-height: 30vh;
    }
  }
</style>
