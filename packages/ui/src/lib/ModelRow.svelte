<script lang="ts">
  import {
    defaultColumns,
    resolveColumns,
    type CatalogColumn,
  } from './columns';
  import type { SearchHit } from '../generated';
  import {
    formatBytes,
    modelName,
    modelSize,
    taskLabel,
    formatCount,
  } from './presentation';
  let {
    model,
    columns = defaultColumns,
    selected = false,
    installed = false,
    onselect,
    oninstall,
  }: {
    model: SearchHit;
    columns?: readonly CatalogColumn[];
    selected?: boolean;
    installed?: boolean;
    onselect: (model: SearchHit) => void;
    oninstall?: (model: SearchHit) => void;
  } = $props();
  let visibleColumns = $derived(
    resolveColumns(columns, oninstall !== undefined),
  );
  let name = $derived(modelName(model.entry.manifest.name));
</script>

<tr class:selected>
  {#each visibleColumns as column (column.id)}
    <td class:end={column.align === 'end'} class:task={column.field === 'task'}>
      {#if column.cell}{@render column.cell(model)}
      {:else if column.field === 'model'}
        <button
          class="name"
          type="button"
          aria-current={selected ? 'true' : undefined}
          onclick={() => onselect(model)}
          ><span class="namespace">{name.namespace}</span><strong
            >{name.model}</strong
          ></button
        >
      {:else if column.field === 'task'}{taskLabel(model.entry.metadata?.task)}
      {:else if column.field === 'size'}{formatBytes(
          modelSize(model.entry.manifest),
        )}
      {:else if column.field === 'parameters'}{formatCount(
          model.entry.metadata?.parameters,
        )}
      {:else if column.field === 'install' && oninstall}
        <button
          class="install"
          type="button"
          aria-label={`${installed ? 'Installed' : 'Install'} ${model.entry.manifest.name}`}
          disabled={installed}
          onclick={() => oninstall?.(model)}
          >{installed ? 'Installed' : 'Install'}</button
        >
      {/if}
    </td>
  {/each}
</tr>

<style>
  tr {
    background: var(--tn-surface);
    color: var(--tn-text);
    font: 13px var(--tn-font);
  }
  tr.selected {
    background: var(--tn-selected);
  }
  td {
    padding: 2px 12px;
    border-bottom: 1px solid var(--tn-divider);
  }
  td:first-child {
    padding-left: 16px;
  }
  .name {
    text-align: left;
    min-height: var(--tn-target);
    border: 0;
    background: transparent;
    color: inherit;
    font: inherit;
    padding: 4px 0;
    cursor: pointer;
    overflow-wrap: anywhere;
  }
  .namespace {
    color: var(--tn-faint);
  }
  .selected .namespace {
    color: var(--tn-muted);
  }
  strong {
    font-weight: 600;
  }
  .task {
    color: var(--tn-muted);
    white-space: nowrap;
  }
  .end {
    text-align: right;
    white-space: nowrap;
    color: var(--tn-secondary);
  }
  .install {
    min-height: var(--tn-target);
    padding: 0 12px;
    border: 1px solid var(--tn-control-border);
    background: var(--tn-surface);
    color: var(--tn-text);
    font: inherit;
    font-weight: 600;
    border-radius: var(--tn-radius-control);
    cursor: pointer;
  }
  button:focus-visible {
    outline: 2px solid var(--tn-link);
    outline-offset: 2px;
  }
  .install:disabled {
    color: var(--tn-muted);
    background: transparent;
    border-color: transparent;
    cursor: default;
  }
</style>
