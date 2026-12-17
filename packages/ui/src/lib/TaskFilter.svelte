<script lang="ts">
  import type { Task } from '../generated';
  import { tasks, taskLabel } from './presentation';
  let {
    selected = null,
    onselect,
  }: { selected?: Task | null; onselect: (task: Task | null) => void } =
    $props();
</script>

<div role="group" aria-label="Filter by task">
  <button
    type="button"
    aria-pressed={selected === null}
    onclick={() => onselect(null)}>All tasks</button
  >
  {#each tasks as task (task)}<button
      type="button"
      aria-pressed={selected === task}
      onclick={() => onselect(task)}>{taskLabel(task)}</button
    >{/each}
</div>

<style>
  div {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }
  button {
    min-height: var(--tn-target);
    padding: 0 12px;
    border: 1px solid transparent;
    border-radius: var(--tn-radius-control);
    font: 13px var(--tn-font);
    color: var(--tn-muted);
    background: transparent;
    cursor: pointer;
  }
  button[aria-pressed='true'] {
    background: var(--tn-sidebar);
    color: var(--tn-text);
    border-color: var(--tn-border);
    font-weight: 600;
  }
  button:focus-visible {
    outline: 2px solid var(--tn-link);
    outline-offset: 2px;
  }
</style>
