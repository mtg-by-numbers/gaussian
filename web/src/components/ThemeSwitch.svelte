<!-- SPDX-License-Identifier: Apache-2.0
  Light, dark, or the system's theme. -->
<script lang="ts">
  import { apply, theme, type Theme } from '../lib/theme.svelte';
</script>

<label class="ts">
  <span class="sr-only">Theme</span>
  <select class="field" value={theme.value} onchange={(e) => apply((e.currentTarget as HTMLSelectElement).value as Theme)}>
    <option value="system">System theme</option>
    <option value="light">Light</option>
    <option value="dark">Dark</option>
  </select>
</label>

<style>
  .ts select {
    width: auto;
    min-height: 32px;
    padding: 2px 8px;
    font-size: 13px;
  }
</style>
