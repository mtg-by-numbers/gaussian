<!-- SPDX-License-Identifier: Apache-2.0
  One card, drawn: no art unless the operator enabled it. The frame's
  left edge carries the card's colours as bands (and the cost shows them
  as shaped symbols); type, state and counters are words and icons, not
  colour alone. A card with a legal action is a button. -->
<script lang="ts">
  import type { CardView } from '../lib/types';
  import Mana from './Mana.svelte';
  import TypeIcon from './TypeIcon.svelte';

  let {
    card,
    actions = 0,
    selected = false,
    onpick,
    oninspect,
    compact = false,
  }: {
    card: CardView;
    actions?: number;
    selected?: boolean;
    onpick?: (c: CardView) => void;
    oninspect?: (c: CardView) => void;
    compact?: boolean;
  } = $props();

  const colours = $derived.by(() => {
    const s = new Set((card.mana_cost ?? '').match(/[WUBRG]/g) ?? []);
    return ['W', 'U', 'B', 'R', 'G'].filter((c) => s.has(c));
  });
  const creature = $derived(/Creature/.test(card.types));
  const state = $derived(
    [
      card.tapped ? 'tapped' : '',
      card.attacking ? 'attacking' : '',
      card.summon_sick && creature ? 'summoning sick' : '',
      card.commander ? 'commander' : '',
      card.is_token ? 'token' : '',
    ].filter(Boolean),
  );
  const counters = $derived(Object.entries(card.counters ?? {}));
  const label = $derived(
    `${card.name}${card.types ? ', ' + card.types : ''}${creature ? `, ${card.power}/${card.toughness}` : ''}${state.length ? ', ' + state.join(', ') : ''}${actions ? `, ${actions} action${actions > 1 ? 's' : ''}` : ''}`,
  );

  function click() {
    if (actions && onpick) onpick(card);
    else oninspect?.(card);
  }
</script>

<button
  type="button"
  class="card"
  class:tapped={card.tapped}
  class:act={actions > 0}
  class:sel={selected}
  class:atk={card.attacking}
  class:compact
  class:down={card.face_down}
  aria-label={label}
  aria-pressed={selected || undefined}
  data-card={card.id}
  onclick={click}
>
  <span class="band" aria-hidden="true">
    {#each colours.length ? colours : ['N'] as c (c)}
      <span class="b b-{c}"></span>
    {/each}
  </span>
  <span class="head">
    <span class="name">{card.face_down ? 'Face-down card' : card.name}</span>
    {#if card.mana_cost && !compact}<Mana cost={card.mana_cost} size={13} />{/if}
  </span>
  {#if !compact}
    <span class="type"><TypeIcon types={card.types} size={12} /><span>{card.types || 'Card'}</span></span>
  {/if}
  <span class="foot">
    {#if counters.length}
      <span class="ctr">
        {#each counters as [k, n] (k)}
          <span class="chip" title="{n} {k} counters">{k === 'P1P1' ? '+1/+1' : k === 'M1M1' ? '−1/−1' : k.toLowerCase()} ×{n}</span>
        {/each}
      </span>
    {/if}
    {#if card.attacking}<span class="chip atk-chip">Attacking</span>{/if}
    {#if card.commander}<span class="chip cmd-chip">Commander</span>{/if}
    {#if creature}
      <span class="pt num" class:hurt={card.damage > 0}
        >{card.power}/{card.toughness - card.damage}{#if card.damage > 0}<span class="sr-only"> after {card.damage} damage</span>{/if}</span
      >
    {/if}
  </span>
  {#if actions > 0}<span class="dot" aria-hidden="true">{actions}</span>{/if}
</button>

<style>
  .card {
    position: relative;
    display: grid;
    grid-template-rows: auto auto 1fr;
    gap: 2px;
    width: 128px;
    min-height: 88px;
    padding: 6px 7px 6px 13px;
    text-align: left;
    border: 1px solid var(--line);
    border-radius: 7px;
    background: var(--raised);
    color: var(--ink);
    cursor: default;
    transition: transform 160ms ease, box-shadow 160ms ease;
  }
  .card.compact {
    width: 112px;
    min-height: 52px;
  }
  .card.act {
    cursor: pointer;
    border-color: var(--accent);
    box-shadow: 0 0 0 1px var(--accent);
  }
  .card.act:hover {
    transform: translateY(-2px);
  }
  .card.sel {
    box-shadow: 0 0 0 3px var(--brass);
    border-color: var(--brass);
  }
  .card.tapped {
    transform: rotate(6deg);
    opacity: 0.78;
  }
  .card.atk {
    border-style: dashed;
    border-color: var(--danger);
  }
  .card.down {
    background: repeating-linear-gradient(45deg, var(--felt), var(--felt) 6px, var(--surface) 6px, var(--surface) 12px);
  }
  .band {
    position: absolute;
    left: 0;
    top: 0;
    bottom: 0;
    width: 7px;
    display: flex;
    flex-direction: column;
    border-radius: 6px 0 0 6px;
    overflow: hidden;
  }
  .b {
    flex: 1;
  }
  .b-W { background: var(--mana-w); }
  .b-U { background: var(--mana-u); }
  .b-B { background: var(--mana-b); }
  .b-R { background: var(--mana-r); }
  .b-G { background: var(--mana-g); }
  .b-N { background: var(--mana-c); }
  .head {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
    gap: 4px;
  }
  .name {
    font: 600 12.5px/1.2 var(--serif);
    overflow-wrap: anywhere;
  }
  .type {
    display: flex;
    gap: 4px;
    align-items: center;
    font-size: 10.5px;
    color: var(--muted);
    line-height: 1.2;
  }
  .foot {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-end;
    justify-content: flex-end;
    gap: 3px;
  }
  .ctr {
    display: flex;
    gap: 2px;
    flex-wrap: wrap;
    margin-right: auto;
  }
  .chip {
    font-size: 10px;
    padding: 0 4px;
    border-radius: 3px;
    background: var(--surface);
    border: 1px solid var(--line);
  }
  .atk-chip {
    color: var(--danger);
    border-color: var(--danger);
  }
  .cmd-chip {
    color: var(--brass);
    border-color: var(--brass);
  }
  .pt {
    font: 700 13px/1 var(--serif);
    padding: 2px 5px;
    border-radius: 4px;
    background: var(--surface);
    border: 1px solid var(--line);
  }
  .pt.hurt {
    color: var(--danger);
  }
  .dot {
    position: absolute;
    top: -7px;
    right: -7px;
    min-width: 18px;
    height: 18px;
    border-radius: 9px;
    background: var(--accent);
    color: var(--accent-ink);
    font: 700 11px/18px var(--sans);
    text-align: center;
  }
</style>
