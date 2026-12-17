<script lang="ts">
  let {
    title,
    description,
    actionLabel,
    onaction,
  }: {
    title: string;
    description: string;
    actionLabel?: string;
    onaction?: () => void;
  } = $props();
</script>

<section aria-label={title}>
  <h2>{title}</h2>
  <p>{description}</p>
  {#if actionLabel && onaction}<button type="button" onclick={onaction}
      >{actionLabel}</button
    >{/if}
</section>

<style>
  section {
    text-align: center;
    padding: 40px 24px;
    font: 14px var(--tn-font);
    color: var(--tn-text);
  }
  h2 {
    margin: 0 0 8px;
    font-size: 18px;
  }
  p {
    margin: 0 0 16px;
    color: var(--tn-muted);
    line-height: 1.6;
  }
  button {
    min-height: var(--tn-target);
    border: 1px solid var(--tn-control-border);
    border-radius: var(--tn-radius-control);
    padding: 0 16px;
    background: var(--tn-surface);
    color: var(--tn-text);
    font: inherit;
    cursor: pointer;
  }
  button:focus-visible {
    outline: 2px solid var(--tn-link);
    outline-offset: 2px;
  }
</style>
