<script lang="ts">
  import {
    fileCount,
    filesSize,
    formatBytes,
    installedFiles,
    modelName,
    modelSize,
    taskLabel,
    type Installed,
    type ModelFile,
    type SearchHit,
  } from '@tornad/ui';
  import { SvelteSet } from 'svelte/reactivity';
  import { PublisherGlyph as Glyph } from '@tornad/ui';
  import Icon from './Icon.svelte';
  import Seeders from './Seeders.svelte';
  import Transfer from './Transfer.svelte';

  import type { Download } from '../lib/downloads';
  let {
    model,
    installed,
    download,
    seeders,
    oninstall,
    onfolder,
    onremove,
    onstop,
    onresume,
    ondiscard,
  }: {
    model: SearchHit;
    /** Can hold a part of the files. */
    installed: Installed | undefined;
    download: Download | undefined;
    /** Live seeders, or null when no indexer counts them. */
    seeders: number | null;
    oninstall: (model: SearchHit, files: ModelFile[]) => void;
    onfolder: (id: string) => void;
    onremove: (model: SearchHit) => void;
    onstop: (download: Download) => void;
    onresume: (download: Download) => void;
    ondiscard: (download: Download) => void;
  } = $props();
  let name = $derived(modelName(model.entry.manifest.name));
  let meta = $derived(model.entry.metadata);
  let confirming = $state(false);
  let copyLabel = $state('Copy ID');
  const manifest = $derived(model.entry.manifest);
  const placeholder = $derived(
    manifest.upstream?.repo === manifest.name &&
      manifest.description.startsWith(`Mirror of ${manifest.name} from `),
  );
  let fileLimit = $state(100);
  const present = $derived(
    new Set(installed ? installedFiles(installed).map((f) => f.path) : []),
  );
  const missing = $derived(manifest.files.filter((f) => !present.has(f.path)));
  // A new model starts with every file, an installed one with nothing to add.
  const skipped = new SvelteSet<string>();
  const added = new SvelteSet<string>();
  const chosen = $derived(
    missing.filter((f) =>
      installed ? added.has(f.path) : !skipped.has(f.path),
    ),
  );
  const selected = $derived(
    new Set((download?.files ?? chosen).map((f) => f.path)),
  );
  const choosing = $derived(manifest.files.length > 1 && missing.length > 0);
  function choose(files: ModelFile[], on: boolean) {
    for (const { path } of files) {
      if (on) {
        added.add(path);
        skipped.delete(path);
      } else {
        added.delete(path);
        skipped.add(path);
      }
    }
  }
  const files = (count: number) => (count === 1 ? '1 file' : `${count} files`);
  const facts = $derived([
    [
      'Size',
      installed?.files
        ? `${formatBytes(filesSize(installedFiles(installed)))} of ${formatBytes(modelSize(manifest))}`
        : formatBytes(modelSize(manifest)),
    ],
    [
      'Files',
      installed?.files ? fileCount(installed) : String(manifest.files.length),
    ],
    ['License', model.entry.manifest.license],
    ['Formats', meta?.formats.join(', ') || 'Unknown'],
    ['Source', model.source],
    ['Version', manifest.version],
  ]);
  async function copyId() {
    try {
      await navigator.clipboard.writeText('tornad:' + model.id);
      copyLabel = 'Copied';
    } catch {
      copyLabel = 'Select ID to copy';
    }
    setTimeout(() => (copyLabel = 'Copy ID'), 1800);
  }
</script>

<section class="page">
  <header>
    <Glyph name={manifest.name} size={48} />
    <div class="title">
      <h1 class="selectable">{name.model}</h1>
      <div class="byline">{name.namespace.slice(0, -1)} · {model.source}</div>
      <div class="tags">
        <span>{taskLabel(meta?.task)}</span>
        {#if seeders !== null}<Seeders count={seeders} />{/if}
        {#each meta?.tags ?? [] as tag (tag)}<span>{tag}</span>{/each}
      </div>
    </div>
    {#if installed}
      {#if confirming}
        <button
          class="control danger"
          onclick={() => {
            confirming = false;
            onremove(model);
          }}>Confirm removal</button
        >
        <button class="control" onclick={() => (confirming = false)}
          >Cancel</button
        >
      {:else}
        <button class="control" onclick={() => onfolder(model.id)}
          ><Icon name="folder" size="15" />Open folder</button
        >
        <button
          class="icon-button"
          title="Remove from library"
          aria-label="Remove from library"
          onclick={() => (confirming = true)}><Icon name="trash" /></button
        >
      {/if}
    {:else if !download}
      <button
        class="control primary"
        disabled={!chosen.length}
        onclick={() => oninstall(model, chosen)}
        ><Icon name="download" size="15" />
        {#if !chosen.length}Select a file{:else}Download{chosen.length <
          manifest.files.length
            ? ' ' + files(chosen.length)
            : ''} · {formatBytes(filesSize(chosen))}{/if}</button
      >
    {/if}
  </header>
  {#if download}<Transfer {download} {onstop} {onresume} {ondiscard} />{/if}
  {#if manifest.description && !placeholder}<p class="selectable">
      {manifest.description}
    </p>{/if}
  <dl class="panel">
    {#each facts as [label, value] (label)}
      <div>
        <dt>{label}</dt>
        <dd class="selectable" title={value}>{value}</dd>
      </div>
    {/each}
  </dl>
  <section class="panel">
    <div class="panel-title">
      {#if choosing}
        <input
          type="checkbox"
          aria-label={installed
            ? 'Select all missing files'
            : 'Select all files'}
          disabled={!!download}
          checked={chosen.length === missing.length}
          indeterminate={chosen.length > 0 && chosen.length < missing.length}
          onchange={(e) => choose(missing, e.currentTarget.checked)}
        />
      {/if}
      <h2>Files</h2>
      <small
        >{choosing && !download
          ? `${chosen.length} of ${missing.length} selected`
          : manifest.files.length}</small
      >
      {#if installed && chosen.length && !download}
        <button class="control primary" onclick={() => oninstall(model, chosen)}
          ><Icon name="download" size="15" /> Add {files(chosen.length)} · {formatBytes(
            filesSize(chosen),
          )}</button
        >
      {/if}
    </div>
    <ul>
      {#each manifest.files.slice(0, fileLimit) as file (file.path)}
        {@const here = present.has(file.path)}
        <li>
          {#if choosing}
            <label
              ><input
                type="checkbox"
                disabled={here || !!download}
                checked={here || selected.has(file.path)}
                onchange={(e) => choose([file], e.currentTarget.checked)}
              /><code>{file.path}</code></label
            >
          {:else}<code>{file.path}</code>{/if}
          <span
            >{installed?.files && here ? 'Installed · ' : ''}{formatBytes(
              file.size,
            )}</span
          >
        </li>
      {/each}
    </ul>
    {#if manifest.files.length > fileLimit}<button
        class="more"
        onclick={() => (fileLimit += 100)}>Show more files</button
      >{/if}
  </section>
  <details>
    <summary>Model ID</summary>
    <div class="id">
      <code>tornad:{model.id}</code><button class="control" onclick={copyId}
        ><Icon name="copy" size="14" />{copyLabel}</button
      >
    </div>
  </details>
</section>

<style>
  .page {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 16px;
    overflow-wrap: anywhere;
  }
  header,
  .tags,
  li,
  .id {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .title {
    flex: 1;
    min-width: 0;
  }
  h1 {
    font-size: 24px;
    font-weight: 650;
    letter-spacing: -0.03em;
    line-height: 1.28;
  }
  .byline {
    color: var(--muted);
    font-weight: 420;
    margin-top: 3px;
  }
  .tags {
    flex-wrap: wrap;
    gap: 5px;
    margin-top: 8px;
    font-size: 11.5px;
  }
  .tags span {
    border-radius: 4px;
    padding: 2px 6px;
    background: var(--chip);
    color: var(--muted);
  }
  .tags span:first-child {
    background: var(--accent-soft);
    color: var(--accent);
  }
  p {
    line-height: 1.6;
    color: var(--secondary);
  }
  dl {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 1px;
    background: var(--divider);
    margin: 0;
  }
  dl div {
    background: var(--surface);
    padding: 10px 14px;
  }
  dt {
    font-size: 11.5px;
    color: var(--muted);
  }
  dd {
    margin: 2px 0 0;
    font-weight: 540;
  }
  .panel-title h2 {
    font: inherit;
  }
  input {
    flex: none;
    width: 15px;
    height: 15px;
    margin: 0;
    accent-color: var(--accent);
  }
  label {
    display: flex;
    align-items: center;
    gap: 10px;
    flex: 1;
    min-width: 0;
    /* The whole row, not only the box. */
    margin: -9px 0 -9px -14px;
    padding: 9px 0 9px 14px;
  }
  label:has(input:enabled) {
    cursor: pointer;
  }
  li {
    padding: 9px 14px;
    color: var(--secondary);
  }
  li + li {
    border-top: 1px solid var(--divider);
  }
  li:nth-child(even) {
    background: var(--stripe);
  }
  li span {
    white-space: nowrap;
    font-variant-numeric: tabular-nums;
    margin-left: auto;
    font-size: 12px;
    color: var(--muted);
  }
  .more {
    padding: 8px 14px;
    color: var(--accent);
  }
  summary {
    cursor: pointer;
    color: var(--muted);
    font-size: 12px;
  }
  .id {
    margin-top: 6px;
    color: var(--muted);
  }
  .id code {
    font-size: 11.5px;
  }
</style>
