<script lang="ts">
  import type { ModelDetail, ModelFile } from '../generated';
  import {
    formatBytes,
    modelSize,
    taskLabel,
    namespace,
    formatCount,
  } from './presentation';
  import AvailabilityBar from './AvailabilityBar.svelte';
  let {
    model,
    installed = false,
    oninstall,
    onfile,
    seeders = null,
    parts = [],
  }: {
    model: ModelDetail;
    installed?: boolean;
    seeders?: number | null;
    parts?: readonly (number | null)[];
    oninstall: (model: ModelDetail) => void;
    onfile?: (file: ModelFile) => void;
  } = $props();
</script>

<aside aria-label={`Details for ${model.entry.manifest.name}`}>
  <header>
    <span class="eyebrow">MODEL DETAILS</span>
    <h2>{model.entry.manifest.name}</h2>
    <span class="task">{taskLabel(model.entry.metadata?.task)}</span>
  </header>
  <p>{model.entry.manifest.description}</p>
  <div class="tags">
    {#each model.entry.metadata?.tags ?? [] as tag (tag)}<span
        class:uncensored={tag === 'uncensored'}>{tag}</span
      >{/each}
  </div>
  <dl>
    <dt>Size</dt>
    <dd>{formatBytes(modelSize(model.entry.manifest))}</dd>
    <dt>Files</dt>
    <dd>{model.entry.manifest.files.length}</dd>
    <dt>License</dt>
    <dd>{model.entry.manifest.license}</dd>
    <dt>Version</dt>
    <dd>{model.entry.manifest.version}</dd>
    <dt>Formats</dt>
    <dd>{model.entry.metadata?.formats.join(', ') || 'Unknown'}</dd>
    <dt>Parameters</dt>
    <dd>
      {formatCount(model.entry.metadata?.parameters)}
    </dd>
    <dt>Minimum memory</dt>
    <dd>{formatBytes(model.entry.metadata?.min_memory_bytes)}</dd>
    <dt>Source</dt>
    <dd>{model.source_info.name ?? model.source}</dd>
    <dt>Publisher</dt>
    <dd>
      {model.publisher?.display_name ??
        namespace(model.entry.manifest.name)}{#if model.publisher}<span
          class="kind">{model.publisher.kind}</span
        >{/if}
    </dd>
  </dl>
  <AvailabilityBar {seeders} {parts} />
  <button
    class="install"
    type="button"
    disabled={installed}
    onclick={() => oninstall(model)}
    >{installed ? 'Installed' : 'Install model'}</button
  >
  <span class="eyebrow">CONTENT ID</span><code>tornad:{model.id}</code>
  <h3>Files</h3>
  <ul>
    {#each model.entry.manifest.files as file (file.path)}<li>
        {#if onfile}<button
            class="file"
            type="button"
            onclick={() => onfile?.(file)}>{file.path}</button
          >{:else}<span>{file.path}</span>{/if}<small
          >{formatBytes(file.size)}</small
        >
      </li>{/each}
  </ul>
</aside>

<style>
  aside {
    display: flex;
    flex-direction: column;
    gap: 16px;
    padding: 20px;
    box-sizing: border-box;
    background: var(--tn-surface);
    color: var(--tn-text);
    font: 14px var(--tn-font);
    min-width: 0;
  }
  h2 {
    margin: 12px 0 8px;
    font-size: 19px;
    letter-spacing: -0.02em;
    overflow-wrap: anywhere;
  }
  .eyebrow {
    color: var(--tn-muted);
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.06em;
  }
  .task {
    color: var(--tn-muted);
    font-size: 13px;
  }
  p {
    line-height: 1.6;
    margin: 0;
    color: var(--tn-secondary);
  }
  .tags {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
  }
  .tags span {
    font-size: 13px;
    padding: 4px 8px;
    border-radius: var(--tn-radius-pill);
    background: var(--tn-sidebar);
    color: var(--tn-secondary);
  }
  .tags .uncensored {
    background: var(--tn-tag-bg);
    color: var(--tn-tag-text);
  }
  dl {
    margin: 0;
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    gap: 10px 12px;
    font-size: 13px;
  }
  dt {
    color: var(--tn-muted);
  }
  dd {
    text-align: right;
    margin: 0;
    overflow-wrap: anywhere;
  }
  .kind {
    display: block;
    color: var(--tn-muted);
    margin-top: 3px;
  }
  .install {
    min-height: var(--tn-target);
    border: 0;
    background: var(--tn-text);
    color: var(--tn-surface);
    font: 600 14px var(--tn-font);
    border-radius: var(--tn-radius-control);
    cursor: pointer;
  }
  .install:disabled {
    background: var(--tn-sidebar);
    color: var(--tn-muted);
    cursor: default;
  }
  code {
    overflow-wrap: anywhere;
    color: var(--tn-secondary);
    font: 12px/1.6 var(--tn-mono);
  }
  h3 {
    margin: 6px 0 0;
    font-size: 14px;
  }
  ul {
    list-style: none;
    padding: 0;
    margin: 0;
  }
  li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    border-bottom: 1px solid var(--tn-divider);
    padding: 4px 0;
    overflow-wrap: anywhere;
  }
  li span {
    padding: 8px 0;
  }
  small {
    white-space: nowrap;
    color: var(--tn-muted);
  }
  .file {
    min-height: var(--tn-target);
    font: 13px var(--tn-font);
    text-align: left;
    border: 0;
    background: transparent;
    color: var(--tn-link);
    cursor: pointer;
    overflow-wrap: anywhere;
    padding: 0;
  }
  button:focus-visible {
    outline: 2px solid var(--tn-link);
    outline-offset: 2px;
  }
</style>
