<script lang="ts">
  // ⌘K / Ctrl+K: search every model and run a few app commands from the keyboard.
  import { modelName, type SearchHit } from '@tornad/ui';
  import { PublisherGlyph as Glyph } from '@tornad/ui';
  import Icon from './Icon.svelte';

  import { matchCommands, matchModels, type Command } from '../lib/palette';
  let {
    models,
    commands,
    onpick,
    onrun,
    onclose,
  }: {
    models: readonly SearchHit[];
    commands: readonly Command[];
    onpick: (model: SearchHit) => void;
    onrun: (command: Command) => void;
    onclose: () => void;
  } = $props();
  let query = $state('');
  let index = $state(0);
  let input: HTMLInputElement | undefined = $state();
  let found = $derived(matchModels(models, query));
  let actions = $derived(matchCommands(commands, query));
  let items = $derived([
    ...found.map((m) => ({ kind: 'model' as const, model: m })),
    ...actions.map((c) => ({ kind: 'command' as const, command: c })),
  ]);
  $effect(() => {
    input?.focus();
  });
  $effect(() => {
    if (index >= items.length) index = Math.max(0, items.length - 1);
  });
  $effect(() => {
    document
      .getElementById('palette-' + index)
      ?.scrollIntoView?.({ block: 'nearest' });
  });
  function choose(i: number) {
    const item = items[i];
    if (!item) return;
    if (item.kind === 'model') onpick(item.model);
    else onrun(item.command);
  }
  function key(e: KeyboardEvent) {
    if (e.key === 'Tab') {
      e.preventDefault();
    } else if (e.key === 'ArrowDown') {
      e.preventDefault();
      index = (index + 1) % Math.max(1, items.length);
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      index = (index - 1 + items.length) % Math.max(1, items.length);
    } else if (e.key === 'Enter') {
      e.preventDefault();
      choose(index);
    } else if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      onclose();
    }
  }
</script>

<div class="backdrop">
  <button
    type="button"
    class="dismiss"
    aria-label="Close search"
    onclick={onclose}
  ></button>
  <div class="palette" role="dialog" aria-modal="true" aria-label="Search">
    <label class="field">
      <Icon name="search" size="18px" />
      <span class="visually-hidden">Search models and commands</span>
      <input
        bind:this={input}
        bind:value={query}
        onkeydown={key}
        oninput={() => (index = 0)}
        placeholder="Search models and commands"
        role="combobox"
        aria-label="Search models and commands"
        aria-expanded="true"
        aria-controls="palette-results"
        aria-activedescendant={items.length ? `palette-${index}` : undefined}
      />
      <kbd>esc</kbd>
    </label>
    <ul id="palette-results" role="listbox" aria-label="Results">
      {#each items as item, i (item.kind === 'model' ? item.model.id : item.command.id)}
        <li
          id={`palette-${i}`}
          role="option"
          aria-selected={i === index}
          class:active={i === index}
        >
          <button
            type="button"
            tabindex="-1"
            onmouseenter={() => (index = i)}
            onclick={() => choose(i)}
          >
            {#if item.kind === 'model'}
              <Glyph name={item.model.entry.manifest.name} size={18} />
              <span class="label"
                ><span class="ns"
                  >{modelName(item.model.entry.manifest.name).namespace}</span
                >{modelName(item.model.entry.manifest.name).model}</span
              >
              <span class="hint">Model</span>
            {:else}
              <span class="command-icon"><Icon name="all" /></span>
              <span class="label">{item.command.label}</span>
              <span class="hint">{item.command.hint}</span>
            {/if}
          </button>
        </li>
      {:else}
        <li class="empty">No match</li>
      {/each}
    </ul>
  </div>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 50;
    display: grid;
    justify-items: center;
    align-items: start;
    padding-top: 14vh;
    background: var(--scrim);
    backdrop-filter: blur(6px);
  }
  .dismiss {
    position: absolute;
    inset: 0;
    border: 0;
    background: transparent;
  }
  .palette {
    position: relative;
    width: min(640px, calc(100vw - 32px));
    border-radius: 8px;
    background: var(--raised);
    border: 1px solid var(--border-strong);
    box-shadow: 0 30px 80px rgb(0 0 0 / 45%);
    overflow: hidden;
  }
  .field {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 14px 16px;
    border-bottom: 1px solid var(--border);
    color: var(--muted);
  }
  input {
    flex: 1;
    border: 0;
    outline: 0;
    background: transparent;
    color: var(--text);
    font: inherit;
    font-size: 14px;
  }
  kbd {
    font: 11px var(--font);
    padding: 2px 6px;
    border-radius: 5px;
    border: 1px solid var(--border-strong);
    color: var(--faint);
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 6px;
    max-height: 50vh;
    overflow: auto;
  }
  li button {
    display: flex;
    align-items: center;
    gap: 12px;
    width: 100%;
    padding: 8px 10px;
    border: 0;
    border-radius: 4px;
    background: transparent;
    color: var(--text);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  li.active button {
    background: var(--accent-soft);
  }
  .label {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .ns {
    color: var(--muted);
  }
  .hint {
    font-size: 12px;
    color: var(--faint);
  }
  .command-icon {
    width: 18px;
    display: grid;
    place-items: center;
    color: var(--muted);
  }
  .empty {
    padding: 20px;
    text-align: center;
    color: var(--faint);
  }
  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
  }
</style>
