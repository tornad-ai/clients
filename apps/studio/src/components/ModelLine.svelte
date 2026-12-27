<script lang="ts">
  import {
    fileCount,
    formatBytes,
    modelName,
    taskLabel,
    type Installed,
    type SearchHit,
  } from '@tornad/ui';
  import { taskOf } from '../lib/catalog';
  import type { Download } from '../lib/downloads';
  import { PublisherGlyph as Glyph } from '@tornad/ui';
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
    installed: Installed | undefined;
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

  const task = $derived(taskOf(model));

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
      title={manifest.name + ' · ' + model.source}
      onclick={() => onopen(model)}
    >
      <Glyph name={manifest.name} size={36} />
      <span class="full">
        <strong>{name.model}</strong>
        <small
          >{name.namespace.slice(0, -1)} · {task === 'text-generation'
            ? 'Text'
            : task === 'vision-language'
              ? 'Vision'
              : taskLabel(task)} · {model.source}</small
        >
      </span>
    </button>
  </td>
  {#if !download}
    {#if seeders !== null}<td class="numeric" class:available={seeders > 0}
        ><span title="People sharing this model">{seeders}</span></td
      >{/if}
    <td class="numeric"><span>{formatBytes(bytes)}</span></td>
    <td class="actions">
      {#if installed}
        <button
          class="done"
          title={installed.files
            ? fileCount(installed) + ' installed'
            : 'View installed model'}
          onclick={() => onopen(model)}
          ><Icon name="check" size="15" />{installed.files
            ? 'Partial'
            : 'Installed'}</button
        >
      {:else}
        <button
          class="get"
          aria-label={'Get ' + manifest.name}
          title={'Download ' + manifest.name}
          onclick={() => oninstall(model)}
          ><Icon name="download" size="17" /></button
        >
      {/if}
    </td>
  {:else}
    <td class="progress" colspan={seeders === null ? 2 : 3}
      ><Transfer compact {download} {onstop} {onresume} {ondiscard} /></td
    >
  {/if}
</tr>

<style>
  td:not(.actions, .progress) {
    cursor: pointer;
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
    padding-left: 2px;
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
  small,
  strong {
    display: block;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  strong {
    font-size: 14.5px;
    font-weight: 630;
    letter-spacing: -0.02em;
  }
  small {
    font-size: 12px;
    color: var(--muted);
    font-weight: 450;
    margin-top: 2px;
  }
  .get,
  .done {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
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
    padding-right: 2px;
  }
  .progress {
    padding: 6px 12px;
    white-space: normal;
  }
  .get {
    width: 36px;
    height: 34px;
    border-radius: var(--tn-radius-control);
    border: 1px solid var(--border);
    color: var(--secondary);
    background: var(--surface);
  }
  .get:hover {
    color: var(--accent);
    background: var(--selected);
  }
</style>
