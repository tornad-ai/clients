<script lang="ts">
  import {
    Spotlight,
    modelName,
    type Installed,
    type SearchHit,
  } from '@tornad/ui';
  import {
    browse,
    defaultOrder,
    nextOrder,
    indexCatalog,
    counts,
    categories,
    type SortField,
    type Category,
  } from '../lib/catalog';
  import type { Download } from '../lib/downloads';
  import ModelLine from './ModelLine.svelte';
  import Icon from './Icon.svelte';
  let {
    models,
    scoped,
    query = $bindable(''),
    category = $bindable('all'),
    installed,
    downloads,
    seeders,
    onopen,
    oninstall,
    onstop,
    onresume,
    ondiscard,
  }: {
    models: SearchHit[];
    scoped: boolean;
    query: string;
    category: Category;
    installed: Map<string, Installed>;
    downloads: Download[];
    seeders: Record<string, number> | null;
    onopen: (model: SearchHit) => void;
    oninstall: (model: SearchHit) => void;
    onstop: (d: Download) => void;
    onresume: (d: Download) => void;
    ondiscard: (d: Download) => void;
  } = $props();
  const newest = $derived(
    models.reduce<SearchHit | undefined>(
      (best, model) =>
        !best || model.entry.published > best.entry.published ? model : best,
      undefined,
    ),
  );
  const pick = $derived(
    !scoped && !query.trim() && category === 'all' ? newest : undefined,
  );
  const tally = $derived(counts(models));
  const index = $derived(indexCatalog(models));
  const transfers = $derived(new Map(downloads.map((d) => [d.id, d])));
  let order = $state(defaultOrder);
  const effective = $derived(
    order.field === 'seeders' && !seeders ? defaultOrder : order,
  );
  const rows = $derived(
    browse(
      index,
      query,
      category,
      effective,
      effective.field === 'seeders' ? seeders : null,
    ),
  );
  const batch = 100;
  let limit = $state(batch);
  let scroller = $state<HTMLDivElement>();
  function reset() {
    limit = batch;
    if (scroller) scroller.scrollTop = 0;
  }
  $effect(() => {
    void query;
    void category;
    void order;
    reset();
  });
  function clear() {
    query = '';
    category = 'all';
  }
</script>

{#snippet heading(label: string, field: SortField)}
  {@const sorted = effective.field === field}
  <th
    scope="col"
    class:numeric={field !== 'name'}
    aria-sort={sorted
      ? effective.descending
        ? 'descending'
        : 'ascending'
      : 'none'}
  >
    <button onclick={() => (order = nextOrder(effective, field))}
      >{label}{#if sorted}<span aria-hidden="true"
          >{effective.descending ? '↓' : '↑'}</span
        >{/if}</button
    >
  </th>
{/snippet}
<div class="board">
  <div class="scroll" bind:this={scroller}>
    {#if pick}
      {@const featured = pick}
      {@const manifest = featured.entry.manifest}
      <Spotlight
        label="Discover a model"
        title={modelName(manifest.name).model}
        description={modelName(manifest.name).namespace.slice(0, -1) +
          ' · ' +
          featured.source}
        onopen={() => onopen(featured)}
      />
    {/if}
    <div class="filters">
      <h2>{query.trim() ? 'Search results' : 'Models'}</h2>
      <select aria-label="Model type" bind:value={category}>
        {#each categories.filter((c) => tally[c.id] > 0 || c.id === category) as c (c.id)}
          <option value={c.id}>{c.id === 'all' ? 'All types' : c.label}</option>
        {/each}
      </select>
    </div>
    {#if rows.length}
      <table aria-label="Models">
        <thead>
          <tr>
            {@render heading('Model', 'name')}
            {#if seeders !== null}{@render heading('Sharing', 'seeders')}{/if}
            {@render heading('Size', 'size')}
            <th scope="col" class="actions" aria-label="Actions"></th>
          </tr>
        </thead>
        <tbody>
          {#each rows.slice(0, limit) as row (row.model.id)}
            <ModelLine
              model={row.model}
              bytes={row.bytes}
              installed={installed.get(row.model.id)}
              download={transfers.get(row.model.id)}
              seeders={seeders === null ? null : (seeders[row.model.id] ?? 0)}
              {onopen}
              {oninstall}
              {onstop}
              {onresume}
              {ondiscard}
            />
          {/each}
        </tbody>
      </table>
      {#if rows.length > limit}<button
          class="more"
          onclick={() => (limit += batch)}
          >Show {Math.min(rows.length - limit, batch)} more</button
        >{/if}
    {:else}
      <div class="empty">
        <Icon name="search" size="26" />
        <h2>No matching models</h2>
        <button class="control" onclick={clear}>Clear filters</button>
      </div>
    {/if}
  </div>
</div>

<style>
  .board {
    display: flex;
    flex-direction: column;
    max-height: 100%;
    margin: auto;
    max-width: calc(var(--tn-canvas) + var(--gutter) * 2);
    padding: 0 var(--gutter) var(--gutter);
  }
  .scroll {
    animation: fade-in 165ms ease-out;
  }
  .filters {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin: 18px 0 6px;
  }
  .filters:first-child {
    margin-top: 0;
  }
  h2 {
    font-size: 18px;
    letter-spacing: -0.034em;
    font-weight: 675;
  }
  select {
    font: 500 12.5px var(--font);
    color: var(--secondary);
    border: 1px solid var(--border);
    background: var(--bg);
    border-radius: var(--tn-radius-control);
    padding: 6px 10px;
  }
  .scroll {
    overflow: auto;
    min-height: 0;
  }
  table {
    width: 100%;
    border-spacing: 0;
    table-layout: fixed;
    text-align: left;
  }
  thead {
    position: sticky;
    top: 0;
    z-index: 2;
    background: var(--surface);
    color: var(--muted);
  }
  th {
    height: 32px;
    border-bottom: 1px solid var(--divider);
    padding: 0 10px;
    font-size: 11.5px;
    font-weight: 570;
  }
  th:first-child {
    padding-left: 2px;
  }
  .actions {
    width: 98px;
  }
  .numeric {
    text-align: right;
    width: 86px;
  }
  th button {
    font-weight: inherit;
    height: 32px;
  }
  th button:hover,
  th span {
    color: var(--accent);
  }
  th span {
    margin-left: 5px;
  }
  .more {
    width: 100%;
    padding: 10px;
    border-top: 1px solid var(--border);
    color: var(--accent);
  }
</style>
