<!-- SPDX-License-Identifier: Apache-2.0
  The turn's twelve steps on one curve (CR 500.1): the combat steps ride
  its crest. The current step is a filled marker and is named in words. -->
<script lang="ts">
  let { step = '', turn = 0, who = '' }: { step?: string; turn?: number; who?: string } = $props();
  const steps = [
    ['untap', 'Untap'], ['upkeep', 'Upkeep'], ['draw', 'Draw'], ['main1', 'First main'],
    ['begin-combat', 'Beginning of combat'], ['declare-attackers', 'Declare attackers'],
    ['declare-blockers', 'Declare blockers'], ['combat-damage', 'Combat damage'],
    ['end-combat', 'End of combat'], ['main2', 'Second main'], ['end', 'End step'], ['cleanup', 'Cleanup'],
  ];
  const W = 260;
  const H = 34;
  const x = (i: number) => 8 + (i * (W - 16)) / (steps.length - 1);
  const y = (i: number) => {
    const t = (i - 6.5) / 2.4;
    return H - 6 - (H - 14) * Math.exp(-0.5 * t * t);
  };
  const path = Array.from({ length: 81 }, (_, k) => {
    const i = (k / 80) * (steps.length - 1);
    return `${k ? 'L' : 'M'}${x(i).toFixed(1)} ${y(i).toFixed(1)}`;
  }).join(' ');
  const at = $derived(steps.findIndex(([k]) => k === step));
</script>

<div class="track">
  <svg viewBox="0 0 {W} {H}" width={W} height={H} aria-hidden="true">
    <path d={path} class="curve" />
    {#each steps as s, i (s[0])}
      <circle cx={x(i)} cy={y(i)} r={i === at ? 5 : 2.4} class:now={i === at} class:past={i < at} />
    {/each}
  </svg>
  <p aria-live="polite"><b>Turn {turn}</b>, {at >= 0 ? steps[at][1].toLowerCase() : 'starting'}{who ? `, ${who}` : ''}</p>
</div>

<style>
  .track {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }
  svg {
    flex: none;
    max-width: 40vw;
    height: auto;
  }
  .curve {
    fill: none;
    stroke: var(--line);
    stroke-width: 1.5;
  }
  circle {
    fill: var(--surface);
    stroke: var(--muted);
    stroke-width: 1;
  }
  circle.past {
    fill: var(--muted);
  }
  circle.now {
    fill: var(--brass);
    stroke: var(--brass);
  }
  p {
    margin: 0;
    font-size: 13.5px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
</style>
