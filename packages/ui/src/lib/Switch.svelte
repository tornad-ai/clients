<script lang="ts">
  let {
    label,
    checked,
    disabled = false,
    ontoggle,
  }: {
    label: string;
    checked: boolean;
    disabled?: boolean;
    ontoggle: (checked: boolean) => void;
  } = $props();
</script>

<button
  type="button"
  role="switch"
  aria-checked={checked}
  aria-label={label}
  {disabled}
  onclick={() => ontoggle(!checked)}
>
  <span class="track" class:checked aria-hidden="true"><span></span></span>
</button>

<style>
  button {
    min-width: var(--tn-target);
    min-height: var(--tn-target);
    display: inline-grid;
    place-items: center;
    border: 0;
    background: transparent;
    cursor: pointer;
    padding: 0;
    border-radius: var(--tn-radius-control);
  }
  .track {
    width: 40px;
    height: 24px;
    padding: 2px;
    box-sizing: border-box;
    border-radius: var(--tn-radius-pill);
    background: var(--tn-control-border);
  }
  .track.checked {
    background: var(--tn-success-dot);
  }
  .track span {
    display: block;
    height: 20px;
    width: 20px;
    border-radius: var(--tn-radius-pill);
    background: var(--tn-surface);
    box-shadow: var(--tn-shadow-thumb);
  }
  .checked span {
    transform: translateX(16px);
  }
  button:focus-visible {
    outline: 2px solid var(--tn-link);
    outline-offset: 2px;
  }
  button:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }
</style>
