<!-- SPDX-License-Identifier: Apache-2.0
  The pending decision and its legal choices, as the server listed them.
  Every kind gx-web poses is answered here: priority, mulligan, choose
  (yes or no, X, divide, a mana payment), target, modes (one pick each);
  attackers and blockers (any number, then Confirm); trigger_order (a
  full order, then Confirm). Keys: 1 to 9 pick or toggle the numbered
  choice, P passes, Enter confirms. The server checks every answer. -->
<script lang="ts">
  import type { Decision, Option } from '../lib/types';
  import Mana from './Mana.svelte';

  let {
    d,
    busy,
    chosen = $bindable([]),
    order = $bindable([]),
    names,
    onanswer,
  }: {
    d: Decision;
    busy: boolean;
    chosen: number[];
    order: number[];
    names: (id: number | undefined) => string;
    onanswer: (choices: number[]) => void;
  } = $props();

  const multi = $derived(d.kind === 'attackers' || d.kind === 'blockers');
  const ordering = $derived(d.kind === 'trigger_order');

  const groups = $derived.by(() => {
    const g: { title: string; opts: Option[]; fold?: boolean }[] = [];
    const by = (k: (o: Option) => boolean) => d.options.filter(k);
    if (d.kind !== 'priority') return [{ title: '', opts: d.options }];
    const pass = by((o) => o.kind === 'pass');
    const play = by((o) => o.kind === 'play_land' || o.kind === 'cast');
    const act = by((o) => o.kind === 'ability');
    const mana = by((o) => o.kind === 'mana');
    const rest = by((o) => !['pass', 'play_land', 'cast', 'ability', 'mana'].includes(o.kind));
    if (play.length) g.push({ title: 'Play and cast', opts: play });
    if (act.length) g.push({ title: 'Activate', opts: act });
    if (rest.length) g.push({ title: 'Other', opts: rest });
    if (pass.length) g.push({ title: '', opts: pass });
    if (mana.length) g.push({ title: `Tap for mana (${mana.length})`, opts: mana, fold: true });
    return g;
  });

  /** The options in shown order: number keys follow it. */
  export function shown(): Option[] {
    return groups.filter((g) => !g.fold).flatMap((g) => g.opts);
  }

  function pick(o: Option) {
    if (busy) return;
    if (multi) {
      chosen = chosen.includes(o.index) ? chosen.filter((i) => i !== o.index) : [...chosen, o.index];
    } else if (!ordering) {
      onanswer([o.index]);
    }
  }

  function move(i: number, by: number) {
    const j = i + by;
    if (j < 0 || j >= order.length) return;
    const next = [...order];
    [next[i], next[j]] = [next[j], next[i]];
    order = next;
  }

  function key(o: Option): string {
    const i = shown().indexOf(o);
    return i >= 0 && i < 9 ? String(i + 1) : '';
  }

  function roving(e: KeyboardEvent) {
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
    const all = [...(e.currentTarget as HTMLElement).querySelectorAll<HTMLButtonElement>('button.opt')];
    const at = all.indexOf(document.activeElement as HTMLButtonElement);
    const next = all[(at + (e.key === 'ArrowDown' ? 1 : -1) + all.length) % all.length];
    next?.focus();
    e.preventDefault();
  }

  const pay = $derived(d.mana_payment);
  const costText = (c: { generic: number; mana: number[] }) =>
    (c.generic ? `{${c.generic}}` : '') +
    c.mana.map((n, i) => `{${'WUBRGC'[i]}}`.repeat(Math.max(0, n))).join('');
</script>

<section class="dock" aria-labelledby="dq" data-kind={d.kind}>
  <h2 id="dq">{d.prompt.replace(/^turn \d+ — /, '')}</h2>
  {#if d.topic === 'commander'}
    <p class="muted">{names(d.obj)} would leave the battlefield. Move it to the command zone instead?</p>
  {/if}
  {#if pay}
    <p class="pay">
      Cost <Mana cost={costText(pay.cost)} /> · still owed <Mana cost={costText(pay.owed)} />
    </p>
  {/if}
  {#if multi}
    <p class="muted">
      {d.kind === 'attackers' ? 'Choose any attackers' : 'Choose any blocks'}, then confirm. None is a legal answer.
    </p>
  {/if}

  {#if ordering}
    <p class="muted">The first is put on the stack first, so it resolves last.</p>
    <ol class="order">
      {#each order as idx, i (idx)}
        <li>
          <span>{d.options[idx]?.label}</span>
          <button class="btn quiet" aria-label="Move up" disabled={i === 0 || busy} onclick={() => move(i, -1)}>↑</button>
          <button class="btn quiet" aria-label="Move down" disabled={i === order.length - 1 || busy} onclick={() => move(i, 1)}>↓</button>
        </li>
      {/each}
    </ol>
    <button class="btn primary" disabled={busy} onclick={() => onanswer(order)}>Confirm order <kbd>Enter</kbd></button>
  {:else}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="groups" onkeydown={roving}>
      {#each groups as g, gi (gi)}
        {#if g.fold}
          <details>
            <summary>{g.title}</summary>
            <div class="opts">
              {#each g.opts as o (o.index)}
                <button class="btn opt" disabled={busy} data-opt={o.index} onclick={() => pick(o)}>{o.label}</button>
              {/each}
            </div>
          </details>
        {:else}
          {#if g.title}<h3>{g.title}</h3>{/if}
          <div class="opts">
            {#each g.opts as o (o.index)}
              <button
                class="btn opt"
                class:primary={o.kind === 'pass' || o.kind === 'keep' || o.kind === 'done' || o.kind === 'yes'}
                class:on={multi && chosen.includes(o.index)}
                aria-pressed={multi ? chosen.includes(o.index) : undefined}
                disabled={busy}
                data-opt={o.index}
                data-kind={o.kind}
                onclick={() => pick(o)}
              >
                {#if multi}<span class="box" aria-hidden="true">{chosen.includes(o.index) ? '✓' : ''}</span>{/if}
                <span class="lbl">{o.label}</span>
                {#if key(o)}<kbd>{key(o)}</kbd>{/if}
              </button>
            {/each}
          </div>
        {/if}
      {/each}
    </div>
    {#if multi}
      <button class="btn primary confirm" disabled={busy} onclick={() => onanswer(chosen)}>
        {chosen.length ? `Confirm ${chosen.length}` : d.kind === 'attackers' ? 'No attacks' : 'No blocks'}
        <kbd>Enter</kbd>
      </button>
    {/if}
  {/if}
</section>

<style>
  .dock {
    display: grid;
    gap: 8px;
  }
  h2 {
    font-size: 20px;
  }
  h2::first-letter {
    text-transform: uppercase;
  }
  h3 {
    font: 600 12px/1.2 var(--sans);
    color: var(--muted);
    margin-top: 4px;
  }
  .groups {
    display: grid;
    gap: 6px;
  }
  .opts {
    display: grid;
    gap: 4px;
  }
  .opt {
    justify-content: space-between;
    text-align: left;
    width: 100%;
  }
  .opt .lbl {
    flex: 1;
  }
  .opt.on {
    border-color: var(--brass);
    background: var(--brass-soft);
  }
  .box {
    width: 18px;
    height: 18px;
    border: 1.5px solid currentColor;
    border-radius: 4px;
    display: inline-grid;
    place-items: center;
    font-size: 12px;
  }
  .order {
    margin: 0;
    padding-left: 22px;
    display: grid;
    gap: 4px;
  }
  .order li span {
    margin-right: 6px;
  }
  .pay {
    margin: 0;
  }
  details summary {
    cursor: pointer;
    color: var(--muted);
    font-size: 13px;
  }
  .confirm {
    justify-self: start;
  }
</style>
