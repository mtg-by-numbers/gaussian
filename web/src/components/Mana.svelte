<!-- SPDX-License-Identifier: Apache-2.0
  Mana symbols from a cost text ({2}{G}{G}) or a list of letters. Each
  colour has its own shape as well as its letter, so colour is never the
  only signal: W circle, U drop, B diamond, R triangle, G hexagon,
  C square, a number on a plain disc. -->
<script lang="ts">
  let { cost = '', letters = '', size = 16 }: { cost?: string; letters?: string; size?: number } = $props();

  const syms = $derived(
    letters
      ? [...letters.replace(/[^WUBRGC]/g, '')]
      : [...cost.matchAll(/\{([^}]+)\}/g)].map((m) => m[1]),
  );

  const names: Record<string, string> = {
    W: 'white', U: 'blue', B: 'black', R: 'red', G: 'green', C: 'colourless', S: 'snow', X: 'X',
  };
  const label = $derived(syms.map((s) => names[s] ?? s).join(', '));
</script>

{#if syms.length}
  <span class="mana" role="img" aria-label={label} title={label}>
    {#each syms as s, i (i)}
      <svg width={size} height={size} viewBox="0 0 20 20" aria-hidden="true" class="sym s-{s.length === 1 ? s : 'n'}">
        {#if s === 'W'}
          <circle cx="10" cy="10" r="8.6" />
        {:else if s === 'U'}
          <path d="M10 1.4 C 13 6, 16.4 9, 16.4 12.6 A 6.4 6.4 0 0 1 3.6 12.6 C 3.6 9, 7 6, 10 1.4 Z" />
        {:else if s === 'B'}
          <path d="M10 1 L 19 10 L 10 19 L 1 10 Z" />
        {:else if s === 'R'}
          <path d="M10 1.6 L 19 18 L 1 18 Z" />
        {:else if s === 'G'}
          <path d="M10 1 L 17.8 5.5 L 17.8 14.5 L 10 19 L 2.2 14.5 L 2.2 5.5 Z" />
        {:else if s === 'C'}
          <rect x="2.5" y="2.5" width="15" height="15" rx="2" />
        {:else}
          <circle cx="10" cy="10" r="8.6" />
        {/if}
        <text x="10" y={s === 'R' ? 15.2 : 13.8} text-anchor="middle">{s.length > 2 ? '·' : s}</text>
      </svg>
    {/each}
  </span>
{/if}

<style>
  .mana {
    display: inline-flex;
    gap: 1px;
    vertical-align: -3px;
  }
  .sym :global(text) {
    font: 700 10.5px/1 var(--sans);
  }
  .sym {
    fill: var(--mana-c);
    stroke: rgb(0 0 0 / 0.35);
    stroke-width: 0.8;
  }
  .sym text {
    fill: #1d1d1d;
    stroke: none;
  }
  .s-W { fill: var(--mana-w); }
  .s-U { fill: var(--mana-u); }
  .s-B { fill: var(--mana-b); }
  .s-R { fill: var(--mana-r); }
  .s-G { fill: var(--mana-g); }
  .s-U text, .s-B text, .s-R text, .s-G text { fill: #fff; }
  .s-n { fill: #c9ced6; }
</style>
