<!-- SPDX-License-Identifier: Apache-2.0
  A small drawn icon for a card's main type, with its name for screen readers. -->
<script lang="ts">
  let { types = '', size = 14 }: { types?: string; size?: number } = $props();
  const kind = $derived(
    /Creature/.test(types) ? 'creature'
    : /Land/.test(types) ? 'land'
    : /Planeswalker/.test(types) ? 'planeswalker'
    : /Instant/.test(types) ? 'instant'
    : /Sorcery/.test(types) ? 'sorcery'
    : /Artifact/.test(types) ? 'artifact'
    : /Enchantment/.test(types) ? 'enchantment'
    : /Battle/.test(types) ? 'battle'
    : 'card',
  );
</script>

<svg class="ti" width={size} height={size} viewBox="0 0 16 16" role="img" aria-label={kind}>
  <title>{kind}</title>
  {#if kind === 'creature'}
    <path d="M3 13 L5 3 L7 9 L9 2 L10.5 9 L13 4 L13 13 Z" />
  {:else if kind === 'land'}
    <path d="M1 14 L6 5 L8.5 9 L10.5 6 L15 14 Z" />
  {:else if kind === 'planeswalker'}
    <path d="M8 1 L14 6 L11.5 15 L4.5 15 L2 6 Z M8 5 L5 8 L8 12 L11 8 Z" fill-rule="evenodd" />
  {:else if kind === 'instant'}
    <path d="M9.5 1 L3.5 9 L7.5 9 L6 15 L12.5 6.5 L8.5 6.5 Z" />
  {:else if kind === 'sorcery'}
    <path d="M8 1 C 10 5, 13 6, 13 10 A 5 5 0 0 1 3 10 C 3 7.5, 5 6.5, 5.5 4.5 C 6.5 6, 7.5 6, 8 1 Z" />
  {:else if kind === 'artifact'}
    <path d="M8 1 L14 4.5 L14 11.5 L8 15 L2 11.5 L2 4.5 Z M8 5 L5 7 L5 10 L8 12 L11 10 L11 7 Z" fill-rule="evenodd" />
  {:else if kind === 'enchantment'}
    <path d="M8 1 L9.8 6.2 L15 8 L9.8 9.8 L8 15 L6.2 9.8 L1 8 L6.2 6.2 Z" />
  {:else if kind === 'battle'}
    <path d="M2 2 L14 2 L14 9 L8 15 L2 9 Z" />
  {:else}
    <rect x="3" y="1.5" width="10" height="13" rx="1.5" />
  {/if}
</svg>

<style>
  .ti {
    fill: currentColor;
    flex: none;
  }
</style>
