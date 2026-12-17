<script lang="ts">
  import { progressPercent } from './presentation';
  let {
    label,
    bytes,
    total = null,
    direction = 'download',
  }: {
    label: string;
    bytes: number;
    total?: number | null;
    direction?: 'download' | 'upload';
  } = $props();
  let percentage = $derived(progressPercent(bytes, total));
</script>

<div
  class="track"
  class:upload={direction === 'upload'}
  class:unknown={percentage === undefined}
  role="progressbar"
  aria-label={label}
  aria-valuemin={0}
  aria-valuemax={100}
  aria-valuenow={percentage}
  aria-valuetext={percentage === undefined
    ? 'Total size unknown'
    : `${Math.round(percentage)}%`}
>
  <span style:width={percentage === undefined ? '30%' : `${percentage}%`}
  ></span>
</div>

<style>
  .track {
    height: 5px;
    border-radius: var(--tn-radius-pill);
    background: var(--tn-border);
    overflow: hidden;
  }
  span {
    display: block;
    height: 100%;
    background: var(--tn-link);
    border-radius: inherit;
  }
  .upload span {
    background: var(--tn-upload);
  }
  .unknown span {
    opacity: 0.55;
  }
</style>
