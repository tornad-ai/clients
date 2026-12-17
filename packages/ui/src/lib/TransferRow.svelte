<script lang="ts">
  import type { Event } from '../generated';
  import { transferPresentation } from './presentation';
  import ProgressBar from './ProgressBar.svelte';
  let {
    event,
    total = null,
    direction = 'download',
    oncancel,
  }: {
    event: Event;
    total?: number | null;
    direction?: 'download' | 'upload';
    oncancel?: () => void;
  } = $props();
  let view = $derived(transferPresentation(event));
</script>

<article aria-label={`Transfer ${view.name}`}>
  <div class="heading">
    <strong>{view.name}</strong><span class:complete={view.complete}
      >{view.status}</span
    >{#if oncancel && !view.complete}<button
        type="button"
        aria-label={`Cancel ${view.name}`}
        onclick={oncancel}>Cancel</button
      >{/if}
  </div>
  {#if !view.complete && (event.type === 'started' || event.type === 'progress')}<ProgressBar
      label={`Progress for ${view.name}`}
      bytes={view.bytes}
      total={total ?? view.total}
      {direction}
    />{/if}
</article>

<style>
  article {
    padding: 16px;
    border-bottom: 1px solid var(--tn-divider);
    color: var(--tn-text);
    background: var(--tn-surface);
    font: 13px var(--tn-font);
  }
  .heading {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px 16px;
    min-height: var(--tn-target);
    padding-bottom: 8px;
  }
  strong {
    margin-right: auto;
    overflow-wrap: anywhere;
    font-weight: 600;
  }
  span {
    color: var(--tn-muted);
  }
  .complete {
    color: var(--tn-success);
  }
  button {
    min-height: var(--tn-target);
    border: 1px solid var(--tn-control-border);
    background: transparent;
    color: var(--tn-secondary);
    font: inherit;
    padding: 0 12px;
    border-radius: var(--tn-radius-control);
    cursor: pointer;
  }
  button:focus-visible {
    outline: 2px solid var(--tn-link);
    outline-offset: 2px;
  }
</style>
