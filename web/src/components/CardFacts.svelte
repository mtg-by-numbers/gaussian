<!-- SPDX-License-Identifier: Apache-2.0
  One card's facts: from the card data set (type line, cost, legality,
  printings) joined by Oracle id to the engine's card (rules text from
  the pinned card release, whether the engine can play it). -->
<script lang="ts">
  import type { CardFacts } from '../lib/types';
  import Mana from './Mana.svelte';
  import TypeIcon from './TypeIcon.svelte';

  let { c, carddb = true, onclose }: { c: CardFacts; carddb?: boolean; onclose?: () => void } = $props();
</script>

<article class="facts" aria-labelledby="cf-name">
  <header>
    <h2 id="cf-name">{c.name}</h2>
    {#if c.mana_cost}<Mana cost={c.mana_cost} size={18} />{/if}
    {#if onclose}<button class="btn quiet x" aria-label="Close card details" onclick={onclose}>✕</button>{/if}
  </header>
  {#if c.art}
    <img src={c.art} alt="" loading="lazy" />
  {/if}
  {#if c.type_line}<p class="type"><TypeIcon types={c.type_line} /> {c.type_line}</p>{/if}
  {#if c.text}<p class="text">{c.text}</p>{/if}
  <dl>
    <dt>In the engine</dt>
    <dd class:bad={!c.supported}>{c.supported ? 'Playable' : `Not yet: ${c.reasons.join(', ')}`}</dd>
    {#if c.commander_legality}
      <dt>Commander</dt>
      <dd class:bad={c.commander_legality !== 'legal'}>{c.commander_legality}</dd>
    {/if}
    {#if c.identity !== undefined}
      <dt>Colour identity</dt>
      <dd>{#if c.identity}<Mana letters={c.identity.replace(/,/g, '')} />{:else}Colourless{/if}</dd>
    {/if}
    {#if c.keywords}
      <dt>Keywords</dt>
      <dd>{c.keywords.replace(/,/g, ', ')}</dd>
    {/if}
    {#if c.printings?.length}
      <dt>Printings</dt>
      <dd>
        {c.printing_count} in all; newest:
        {c.printings.slice(0, 3).map((p) => `${p.set.toUpperCase()} ${p.number} (${p.rarity})`).join(', ')}
      </dd>
    {/if}
  </dl>
  {#if !carddb}<p class="muted small">Card details are unavailable on this server: only the engine's facts are shown.</p>{/if}
</article>

<style>
  .facts {
    display: grid;
    gap: 8px;
  }
  header {
    display: flex;
    gap: 8px;
    align-items: center;
  }
  h2 {
    font-size: 22px;
    margin-right: auto;
  }
  .x {
    min-height: 30px;
    padding: 2px 8px;
  }
  img {
    width: 100%;
    border-radius: 8px;
  }
  .type {
    margin: 0;
    display: flex;
    gap: 6px;
    align-items: center;
    color: var(--muted);
  }
  .text {
    margin: 0;
    white-space: pre-line;
    font-family: var(--serif);
    font-size: 15.5px;
    line-height: 1.5;
    padding: 10px 12px;
    background: var(--raised);
    border: 1px solid var(--line);
    border-radius: 8px;
  }
  dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 4px 12px;
    margin: 0;
    font-size: 13.5px;
  }
  dt {
    color: var(--muted);
  }
  dd {
    margin: 0;
  }
  dd.bad {
    color: var(--danger);
  }
  .small {
    font-size: 12.5px;
    margin: 0;
  }
</style>
