<script lang="ts">
  import {
    availabilityLabel,
    partAvailability,
    partsLabel,
  } from './presentation';
  let {
    seeders = null,
    parts = [],
  }: { seeders?: number | null; parts?: readonly (number | null)[] } = $props();
  let label = $derived(availabilityLabel(seeders));
</script>

<span class="availability"
  ><span
    class="dot"
    class:known={seeders !== null && seeders > 0}
    aria-hidden="true"
  ></span>{label}</span
>

{#if parts.length}
  <div class="parts" role="img" aria-label={partsLabel(parts)}>
    {#each parts as copies, index (index)}<span class={partAvailability(copies)}
      ></span>{/each}
  </div>
{/if}

<style>
  .parts {
    display: flex;
    gap: 2px;
    margin-top: 10px;
  }
  .parts span {
    flex: 1;
    height: 18px;
    border-radius: var(--tn-radius-part);
  }
  .unknown {
    background: var(--tn-border);
  }
  .missing {
    background: var(--tn-warning-dot);
  }
  .single {
    background: var(--tn-success-dot);
  }
  .replicated {
    background: var(--tn-success);
  }

  .availability {
    display: inline-flex;
    gap: 7px;
    align-items: center;
    color: var(--tn-muted);
    font: 13px var(--tn-font);
  }
  .dot {
    height: 7px;
    width: 7px;
    flex: none;
    border-radius: var(--tn-radius-pill);
    background: var(--tn-control-border);
  }
  .dot.known {
    background: var(--tn-success-dot);
  }
</style>
