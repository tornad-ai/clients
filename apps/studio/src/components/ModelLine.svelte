<script lang="ts">
  import {
    formatBytes,
    modelName,
    taskLabel,
    type SearchHit,
  } from '@tornad/ui';
  import { taskOf } from '../lib/catalog';
  import type { Download } from '../lib/downloads';
  import Glyph from './Glyph.svelte';
  import Icon from './Icon.svelte';
  import Transfer from './Transfer.svelte';
  let {
    model,
    bytes,
    installed,
    download,
    seeders,
    onopen,
    oninstall,
    onstop,
    onresume,
    ondiscard,
  }: {
    model: SearchHit;
    bytes: number;
    installed: boolean;
    download: Download | undefined;
    seeders: number | null;
    onopen: (m: SearchHit) => void;
    oninstall: (m: SearchHit) => void;
    onstop: (d: Download) => void;
    onresume: (d: Download) => void;
    ondiscard: (d: Download) => void;
  } = $props();
  const manifest = $derived(model.entry.manifest);
  const name = $derived(modelName(manifest.name));
  const meta = $derived(model.entry.metadata);
  const task = $derived(taskOf(model));
  const format = $derived(meta?.formats.join(', ') || '—');

  // Route clicks on the actual cells. A stretched button can cover the
  // entire WebView when WebKit ignores a positioned table row.
  function openRow(event: MouseEvent) {
    if (!(event.target instanceof Element)) return;
    if (event.target.closest('button, .actions, .progress')) return;
    onopen(model);
  }
</script>

<tr onclick={openRow}>
  <td>
    <button
      class="identity"
      aria-label={'Open ' + manifest.name}
      title={manifest.name + ' · ' + model.source}
      onclick={() => onopen(model)}
    >
      <Glyph name={manifest.name} size={18} /><span class="full"
        ><span class="namespace">{name.namespace}</span>{name.model}</span
      >
    </button>
  </td>
  <td
    ><span class="task"
      ><Icon name={task} size="14" />{task === 'text-generation'
        ? 'Text'
        : task === 'vision-language'
          ? 'Vision'
          : taskLabel(task)}</span
    ></td
  >
  {#if !download}
    <td class="format" title={format}>{format}</td>
    {#if seeders !== null}<td class="numeric" class:available={seeders > 0}
        >{seeders}</td
      >{/if}
    <td class="numeric">{formatBytes(bytes)}</td>
    <td class="actions">
      {#if installed}
        <button
          class="done"
          title="View installed model"
          onclick={() => onopen(model)}
          ><Icon name="check" size="15" />Installed</button
        >
      {:else}
        <button
          class="get"
          aria-label={'Get ' + manifest.name}
          title={'Download ' + manifest.name}
          onclick={() => oninstall(model)}>Get</button
        >
      {/if}
    </td>
  {:else}
    <td class="progress" colspan={seeders === null ? 3 : 4}
      ><Transfer compact {download} {onstop} {onresume} {ondiscard} /></td
    >
  {/if}
</tr>

<style>
  td:not(.actions, .progress) {
    cursor: pointer;
  }
  tr:nth-child(even) {
    background: var(--stripe);
  }
  tr:hover,
  tr:focus-within {
    background: var(--selected);
  }
  td {
    padding: 0 10px;
    height: var(--row);
    font-size: 12px;
    color: var(--muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  tr:not(:first-child) td {
    border-top: 1px solid var(--divider);
  }
  td:first-child {
    padding-left: 13px;
  }
  .identity {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    height: 100%;
    min-height: var(--row);
    text-align: left;
    color: var(--text);
    font-size: 13px;
    font-weight: 600;
    letter-spacing: -0.012em;
  }
  .identity:focus-visible {
    outline-offset: -2px;
  }
  .full {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .namespace {
    font-weight: 425;
    color: var(--muted);
    margin-right: 2px;
  }
  .task,
  .get,
  .done {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    vertical-align: middle;
  }
  .task :global(svg) {
    color: var(--faint);
  }
  .numeric {
    text-align: right;
    font-variant-numeric: tabular-nums;
    color: var(--secondary);
  }
  .available,
  .done {
    color: var(--success);
  }
  .actions {
    text-align: right;
    padding-right: 13px;
  }
  .progress {
    padding: 6px 12px;
    white-space: normal;
  }
  .get {
    padding: 5px 16px;
    background: var(--accent-soft);
    border-radius: 5px;
    font-weight: 600;
    color: var(--accent);
    line-height: 1.3;
  }
  .get:hover {
    background: var(--accent);

    color: var(--ink);
  }
  @media (max-width: 960px) {
    .format {
      display: none;
    }
  }
</style>
