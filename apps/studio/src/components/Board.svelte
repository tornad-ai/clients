<script lang="ts">
  import type { SearchHit } from '@tornad/ui';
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
    query: string;
    category: Category;
    installed: Set<string>;
    downloads: Download[];
    seeders: Record<string, number> | null;
    onopen: (model: SearchHit) => void;
    oninstall: (model: SearchHit) => void;
    onstop: (d: Download) => void;
    onresume: (d: Download) => void;
    ondiscard: (d: Download) => void;
  } = $props();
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
  <div class="filters" role="group" aria-label="Task">
    {#each categories.filter((c) => tally[c.id] > 0 || c.id === category) as c (c.id)}
      <button aria-pressed={category === c.id} onclick={() => (category = c.id)}
        >{c.id === 'all' ? 'All' : c.label}</button
      >
    {/each}
    <span class="result" aria-live="polite"
      >{rows.length} {rows.length === 1 ? 'model' : 'models'}</span
    >
  </div>
  <div class="panel scroll" bind:this={scroller}>
    {#if rows.length}
      <table aria-label="Models">
        <thead>
          <tr>
            {@render heading('Model', 'name')}
            <th scope="col" class="task">Task</th>
            <th scope="col" class="format">Format</th>
            {#if seeders !== null}{@render heading('Seeders', 'seeders')}{/if}
            {@render heading('Size', 'size')}
            <th scope="col" class="actions" aria-label="Actions"></th>
          </tr>
        </thead>
        <tbody>
          {#each rows.slice(0, limit) as row (row.model.id)}
            <ModelLine
              model={row.model}
              bytes={row.bytes}
              installed={installed.has(row.model.id)}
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
    max-width: 1260px;
    padding: 0 var(--gutter) var(--gutter);
  }
  .scroll {
    animation: fade-in 165ms ease-out;
  }
  .filters {
    display: flex;
    align-items: center;
    gap: 3px;
    margin: 0 0 11px;
  }
  .filters button {
    font-size: 12px;
    padding: 5px 11px;
    font-weight: 510;
    color: var(--muted);
    border-radius: 5px;
  }
  .filters button:hover:enabled {
    background: var(--hover);
    color: var(--text);
  }
  .filters button[aria-pressed='true'] {
    background: var(--selected);
    color: var(--accent);
    font-weight: 635;
  }
  .result {
    margin-left: auto;
    color: var(--muted);
    font-size: 12px;
    font-variant-numeric: tabular-nums;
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
    background: var(--board);
    color: #e8f0f3;
  }
  th {
    height: 33px;
    padding: 0 10px;
    font-size: 11.5px;
    font-weight: 570;
  }
  th:first-child {
    padding-left: 14px;
  }
  .format {
    width: 16%;
  }
  .task {
    width: 92px;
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
    color: #99f2db;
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
  @media (max-width: 960px) {
    .format {
      display: none;
    }
  }
</style>
