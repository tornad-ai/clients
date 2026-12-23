<script lang="ts">
  let {
    label,
    href,
    active = false,
    count,
    onselect,
  }: {
    label: string;
    href: string;
    active?: boolean;
    count?: number;
    onselect?: () => void;
  } = $props();
</script>

<a
  {href}
  aria-label={count === undefined ? label : `${label}, ${count}`}
  aria-current={active ? 'page' : undefined}
  onclick={onselect}
  ><span>{label}</span>{#if count !== undefined}<span class="count"
      >{count}</span
    >{/if}</a
>

<style>
  a {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    min-height: var(--tn-target);
    box-sizing: border-box;
    padding: 8px 12px;
    border-radius: var(--tn-radius-control);
    color: var(--tn-secondary);
    font: 14px var(--tn-font);
    text-decoration: none;
  }
  a[aria-current] {
    background: var(--tn-border);
    color: var(--tn-text);
    font-weight: 600;
  }
  a:hover {
    background: var(--tn-border);
  }
  a:focus-visible {
    outline: 2px solid var(--tn-link);
    outline-offset: 2px;
  }
  .count {
    color: var(--tn-muted);
    font-size: 13px;
  }
  /* Muted text is too light on the hairline color. */
  a[aria-current] .count,
  a:hover .count {
    color: inherit;
  }
</style>
