<script lang="ts">
  import type { Installed } from '../generated';
  import {
    filesSize,
    formatBytes,
    installedFiles,
    modelName,
  } from './presentation';
  import Switch from './Switch.svelte';
  let {
    model,
    shared,
    status = 'Installed',
    ontoggleshare,
  }: {
    model: Installed;
    shared: boolean;
    status?: string;
    ontoggleshare: (model: Installed, shared: boolean) => void;
  } = $props();
  let name = $derived(modelName(model.manifest.name));
</script>

<article aria-label={`Installed model ${model.manifest.name}`}>
  <div class="model">
    <h3><span>{name.namespace}</span>{name.model}</h3>
    <code>{model.path}</code>
  </div>
  <span class="size">{formatBytes(filesSize(installedFiles(model)))}</span>
  <span class="status">{status}</span>
  <Switch
    label={`Share ${model.manifest.name}`}
    checked={shared}
    ontoggle={(enabled) => ontoggleshare(model, enabled)}
  />
</article>

<style>
  article {
    display: flex;
    align-items: center;
    gap: 16px;
    flex-wrap: wrap;
    padding: 12px 16px;
    border-bottom: 1px solid var(--tn-divider);
    background: var(--tn-surface);
    color: var(--tn-text);
    font: 13px var(--tn-font);
  }
  .model {
    flex: 1 1 220px;
    min-width: 0;
  }
  h3 {
    font-size: 14px;
    font-weight: 600;
    margin: 0 0 6px;
    overflow-wrap: anywhere;
  }
  h3 span {
    color: var(--tn-faint);
    font-weight: 400;
  }
  code {
    font: 12px var(--tn-mono);
    color: var(--tn-muted);
    overflow-wrap: anywhere;
  }
  .size,
  .status {
    color: var(--tn-muted);
  }
</style>
