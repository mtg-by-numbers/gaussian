<!-- SPDX-License-Identifier: Apache-2.0 -->
<script lang="ts">
  import { nav } from './lib/nav.svelte';
  import Lobby from './routes/Lobby.svelte';
  import Table from './routes/Table.svelte';
  import DeckView from './routes/DeckView.svelte';
</script>

{#if nav.route.name === 'table'}
  {#key nav.route.id + nav.route.token}
    <Table id={nav.route.id} token={nav.route.token} />
  {/key}
{:else if nav.route.name === 'deck'}
  {#key nav.route.id}
    <DeckView id={nav.route.id} />
  {/key}
{:else}
  <Lobby />
{/if}
