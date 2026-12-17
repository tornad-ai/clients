<script lang="ts">
  // A download in progress with its Stop button, or a stopped one with Delete and Resume.
  // Resume takes the place of Stop, so a second click never lands on Delete.
  import Icon from './Icon.svelte';
  import Progress from './Progress.svelte';
  import { eta, fraction, type Download } from '../lib/downloads';
  let {
    download,
    large = false,
    compact = false,
    onstop,
    onresume,
    ondiscard,
  }: {
    download: Download;
    large?: boolean;
    /** Hide the time left, for narrow rows. */
    compact?: boolean;
    onstop: (download: Download) => void;
    onresume: (download: Download) => void;
    ondiscard: (download: Download) => void;
  } = $props();
  let stopped = $derived(download.state === 'stopped');
  let stopping = $derived(download.state === 'stopping');
</script>

<div class="transfer" class:large>
  <div class="row">
    <Progress
      {large}
      {stopped}
      value={fraction(download)}
      speed={stopped ? 0 : download.speed}
      eta={compact || stopped ? null : eta(download)}
      queued={download.state === 'queued'}
      label={`Downloading ${download.name}`}
    />
    {#if stopped}
      <button
        type="button"
        class="round discard"
        aria-label={`Delete the downloaded part of ${download.name}`}
        title="Delete what was downloaded"
        onclick={() => ondiscard(download)}><Icon name="trash" /></button
      >
      <button
        type="button"
        class="round resume"
        aria-label={`Resume ${download.name}`}
        title="Resume"
        onclick={() => onresume(download)}><Icon name="download" /></button
      >
    {:else}
      <button
        type="button"
        class="round stop"
        aria-label={`Stop ${download.name}`}
        title={stopping ? 'Stopping…' : 'Stop'}
        disabled={stopping}
        onclick={() => onstop(download)}><Icon name="stop" /></button
      >
    {/if}
  </div>
  {#if download.error}<p class="error" title={download.error}>
      {download.error}
    </p>{/if}
</div>

<style>
  .transfer {
    position: relative;
    display: grid;
    gap: 6px;
    width: 100%;
    min-width: 0;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .round {
    flex: none;
    display: grid;
    place-items: center;
    width: 26px;
    height: 26px;
    margin-top: 0;
    border-radius: 5px;
    border: 1px solid var(--border);
    background: var(--raised);
    color: var(--muted);
    font-size: 13px;
    cursor: pointer;
    transition:
      background 150ms ease,
      color 150ms ease,
      transform 120ms ease;
  }
  .large .round {
    width: 34px;
    height: 34px;
    margin-top: -8px;
    font-size: 15px;
  }
  .round:hover:not(:disabled) {
    transform: scale(1.06);
    color: var(--text);
  }
  .round:disabled {
    opacity: 0.5;
    cursor: default;
  }
  .stop:hover:not(:disabled),
  .discard:hover {
    background: var(--danger);
    border-color: var(--danger);
    color: white;
  }
  .resume:hover {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--ink);
  }
  .error {
    margin: 0;
    font-size: 12px;
    color: var(--danger);
    overflow: hidden;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
  }
</style>
