<script lang="ts">
  import type { SearchHit } from '../generated';
  import { formatBytes, modelName, modelSize, taskLabel } from './presentation';
  let {
    model,
    onselect,
  }: { model: SearchHit; onselect: (model: SearchHit) => void } = $props();
  let name = $derived(modelName(model.entry.manifest.name));
</script>

<article>
  <button type="button" onclick={() => onselect(model)}
    ><span>{name.namespace}</span><strong>{name.model}</strong></button
  >
  <p>{model.entry.manifest.description}</p>
  <div class="tags">
    <span>{taskLabel(model.entry.metadata?.task)}</span
    >{#each model.entry.metadata?.tags ?? [] as tag (tag)}<span
        class:uncensored={tag === 'uncensored'}>{tag}</span
      >{/each}
  </div>
  <footer>
    <span>{formatBytes(modelSize(model.entry.manifest))}</span><span
      >{model.entry.manifest.license}</span
    >
  </footer>
</article>

<style>
  article {
    padding: 16px;
    border: 1px solid var(--tn-border);
    border-radius: var(--tn-radius-panel);
    background: var(--tn-surface);
    color: var(--tn-text);
    font: 14px var(--tn-font);
  }
  button {
    min-height: var(--tn-target);
    text-align: left;
    padding: 0;
    border: 0;
    background: transparent;
    color: inherit;
    font: inherit;
    cursor: pointer;
    overflow-wrap: anywhere;
  }
  button span {
    color: var(--tn-faint);
  }
  button:focus-visible {
    outline: 2px solid var(--tn-link);
    outline-offset: 2px;
  }
  p {
    color: var(--tn-secondary);
    line-height: 1.6;
    margin: 8px 0 14px;
  }
  .tags {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .tags span {
    background: var(--tn-sidebar);
    color: var(--tn-secondary);
    padding: 4px 8px;
    border-radius: var(--tn-radius-pill);
    font-size: 13px;
  }
  .tags .uncensored {
    background: var(--tn-tag-bg);
    color: var(--tn-tag-text);
  }
  footer {
    margin-top: 18px;
    display: flex;
    justify-content: space-between;
    gap: 12px;
    color: var(--tn-muted);
    font-size: 13px;
  }
</style>
