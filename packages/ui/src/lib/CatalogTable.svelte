<script lang="ts">
  import {
    defaultColumns,
    resolveColumns,
    type CatalogColumn,
  } from './columns';
  import type { SearchHit, Installed } from '../generated';
  import ModelRow from './ModelRow.svelte';
  import EmptyState from './EmptyState.svelte';
  import { modelKey, installedIds } from './presentation';
  let {
    models,
    columns = defaultColumns,
    selected = null,
    installed = [],
    onselect,
    oninstall,
  }: {
    models: readonly SearchHit[];
    columns?: readonly CatalogColumn[];
    selected?: SearchHit | null;
    installed?: readonly Installed[];
    onselect: (model: SearchHit) => void;
    oninstall?: (model: SearchHit) => void;
  } = $props();
  let visibleColumns = $derived(
    resolveColumns(columns, oninstall !== undefined),
  );
  let ids = $derived(installedIds(installed));
</script>

{#if models.length}
  <!-- svelte-ignore a11y_no_noninteractive_tabindex (Keyboard users must be able to scroll the table at narrow widths.) -->
  <div class="scroll" role="region" aria-label="Catalog models" tabindex="0">
    <table>
      <caption>Models in your catalog</caption>
      <thead
        ><tr
          >{#each visibleColumns as column (column.id)}<th
              scope="col"
              class:end={column.align === 'end'}>{column.label}</th
            >{/each}</tr
        ></thead
      >
      <tbody
        >{#each models as model (modelKey(model))}<ModelRow
            {model}
            {columns}
            selected={selected !== null &&
              modelKey(model) === modelKey(selected)}
            installed={ids.has(model.id)}
            {onselect}
            {oninstall}
          />{/each}</tbody
      >
    </table>
  </div>
{:else}<EmptyState
    title="No models found"
    description="Try another search or add a source and sync its catalog."
  />{/if}

<style>
  .scroll {
    overflow-x: auto;
  }
  .scroll:focus-visible {
    outline: 2px solid var(--tn-link);
    outline-offset: -2px;
  }
  table {
    width: 100%;
    min-width: 620px;
    border-collapse: collapse;
    background: var(--tn-surface);
  }
  caption {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
  }
  th {
    text-align: left;
    padding: 14px 12px;
    border-bottom: 1px solid var(--tn-border);
    color: var(--tn-muted);
    font: 600 13px var(--tn-font);
  }
  th:first-child {
    padding-left: 16px;
  }
  .end {
    text-align: right;
  }
</style>
