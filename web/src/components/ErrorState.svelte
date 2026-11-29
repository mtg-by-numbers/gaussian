<!-- SPDX-License-Identifier: Apache-2.0
  An honest error: what happened and what to do next. -->
<script lang="ts">
  import { go } from '../lib/nav.svelte';
  let {
    title,
    body,
    retry,
  }: { title: string; body: string; retry?: () => void } = $props();
</script>

<section class="err" role="alert" aria-labelledby="et">
  <svg viewBox="0 0 120 40" width="120" height="40" aria-hidden="true">
    <path d="M4 34 C 30 34, 40 6, 60 6 S 90 34, 116 34" fill="none" stroke="currentColor" stroke-width="2" stroke-dasharray="4 5" />
  </svg>
  <h1 id="et">{title}</h1>
  <p>{body}</p>
  <div class="acts">
    {#if retry}<button class="btn primary" onclick={retry}>Try again</button>{/if}
    <button class="btn" onclick={() => go('/')}>Back to the lobby</button>
  </div>
</section>

<style>
  .err {
    max-width: 520px;
    margin: 12vh auto 0;
    padding: 0 16px;
    display: grid;
    gap: 12px;
    color: var(--ink);
  }
  svg {
    color: var(--muted);
  }
  h1 {
    font-size: 30px;
  }
  p {
    margin: 0;
    color: var(--muted);
    max-width: 60ch;
  }
  .acts {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
  }
</style>
