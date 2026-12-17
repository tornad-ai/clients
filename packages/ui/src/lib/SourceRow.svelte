<script lang="ts">
  import type { SourceView } from '../generated';
  import { sourceStatus } from './presentation';
  import Switch from './Switch.svelte';
  let {
    source,
    canMoveUp = true,
    canMoveDown = true,
    ontoggle,
    onmove,
  }: {
    source: SourceView;
    canMoveUp?: boolean;
    canMoveDown?: boolean;
    ontoggle: (source: SourceView, enabled: boolean) => void;
    onmove: (source: SourceView, direction: 'up' | 'down') => void;
  } = $props();
</script>

<article aria-label={`Source ${source.name}`}>
  <div class="priority">
    <button
      type="button"
      aria-label={`Move ${source.name} up`}
      disabled={!canMoveUp}
      onclick={() => onmove(source, 'up')}>↑</button
    ><span>{source.priority}</span><button
      type="button"
      aria-label={`Move ${source.name} down`}
      disabled={!canMoveDown}
      onclick={() => onmove(source, 'down')}>↓</button
    >
  </div>
  <div class="info">
    <h3>{source.info.name ?? source.name}</h3>
    <code>{source.public_key}</code>
    <p>
      {sourceStatus(source)}
    </p>
  </div>
  <Switch
    label={`Enable ${source.name}`}
    checked={source.enabled}
    ontoggle={(enabled) => ontoggle(source, enabled)}
  />
</article>

<style>
  article {
    display: flex;
    align-items: center;
    gap: 16px;
    padding: 16px;
    border-bottom: 1px solid var(--tn-divider);
    color: var(--tn-text);
    font: 14px var(--tn-font);
    background: var(--tn-surface);
  }
  .priority {
    display: flex;
    flex-direction: column;
    align-items: center;
    color: var(--tn-muted);
    font-size: 13px;
  }
  .priority button {
    min-width: var(--tn-target);
    min-height: var(--tn-target);
    border: 0;
    background: transparent;
    color: var(--tn-text);
    font-size: 18px;
    border-radius: var(--tn-radius-control);
    cursor: pointer;
  }
  button:disabled {
    opacity: 0.4;
    cursor: default;
  }
  button:focus-visible {
    outline: 2px solid var(--tn-link);
  }
  .info {
    flex: 1;
    min-width: 0;
  }
  h3 {
    margin: 0 0 8px;
    font-size: 15px;
  }
  code {
    font: 12px/1.7 var(--tn-mono);
    color: var(--tn-muted);
    overflow-wrap: anywhere;
  }
  p {
    margin: 8px 0 0;
    font-size: 13px;
    color: var(--tn-muted);
  }
</style>
