<script lang="ts">
  // Live seeders as the indexer counted them: online in the last 10 minutes, files proved.
  let { count }: { count: number } = $props();
</script>

<span class="seeders" class:none={count === 0} title="Seeders online now"
  ><span class="dot" aria-hidden="true"></span>{count === 0
    ? 'No seeders'
    : `${count} seeder${count === 1 ? '' : 's'}`}</span
>

<style>
  .seeders {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    color: var(--success);
    font-variant-numeric: tabular-nums;
  }
  .seeders.none {
    color: var(--faint);
  }
  .dot {
    width: 6px;
    height: 6px;
    border-radius: 999px;
    background: currentColor;
  }
  .seeders:not(.none) .dot {
    box-shadow: 0 0 6px currentColor;
  }
</style>
