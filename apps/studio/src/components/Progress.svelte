<script lang="ts">
  import { formatBytes } from '@tornad/ui';
  import { formatEta } from '../lib/downloads';
  let {
    value,
    label,
    speed = 0,
    eta = null,
    queued = false,
    stopped = false,
    large = false,
  }: {
    value: number;
    label: string;
    speed?: number;
    eta?: number | null;
    queued?: boolean;
    stopped?: boolean;
    large?: boolean;
  } = $props();

  const amount = $derived(
    Number.isFinite(value) ? Math.min(1, Math.max(0, value)) : 0,
  );
  const starting = $derived(!queued && !stopped && amount === 0);
  const percent = $derived(Math.floor(amount * 100));
  const subtitle = $derived(
    stopped
      ? `Stopped at ${percent}%`
      : queued
        ? 'Waiting'
        : starting
          ? 'Connecting…'
          : amount === 1
            ? 'Finishing…'
            : `${percent}%`,
  );
</script>

<div class="progress" class:large>
  <div
    class="track"
    role="progressbar"
    aria-label={label}
    aria-valuemin="0"
    aria-valuemax="100"
    aria-valuenow={starting || queued ? undefined : percent}
    aria-valuetext={subtitle}
  >
    <div
      class="fill"
      class:starting
      class:muted={stopped || queued}
      style:transform={'scaleX(' + amount + ')'}
    ></div>
  </div>
  <div class="meta">
    <span>{subtitle}</span>
    {#if !stopped && !queued && amount > 0 && amount < 1}
      {#if speed > 0}<span>{formatBytes(speed)}/s</span>{/if}
      {#if eta !== null && eta >= 1}<span>{formatEta(eta)} left</span>{/if}
    {/if}
  </div>
</div>

<style>
  .progress {
    flex: 1;
    min-width: 0;
    display: grid;
    gap: 4px;
    animation: fade-in 150ms ease-out;
  }
  .track {
    height: 5px;
    background: var(--divider);
    border-radius: 6px;
    overflow: hidden;
  }
  .large .track {
    height: 7px;
  }
  .fill {
    height: 100%;
    background: var(--accent);
    border-radius: inherit;
    transform-origin: left center;
    transition: transform 160ms linear;
  }
  .starting {
    width: 35%;
    animation: searching 1.4s ease-in-out infinite;
  }
  @keyframes searching {
    from {
      transform: translateX(-100%);
    }
    to {
      transform: translateX(290%);
    }
  }
  .muted {
    background: var(--faint);
  }
  .meta {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
    font-size: 11px;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }
  .meta span:first-child {
    color: var(--secondary);
    font-weight: 550;
  }
</style>
