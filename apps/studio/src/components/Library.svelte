<script lang="ts">
  import {
    fileCount,
    filesSize,
    formatBytes,
    installedFiles,
    type Installed,
  } from '@tornad/ui';
  import { PublisherGlyph as Glyph } from '@tornad/ui';
  import Icon from './Icon.svelte';
  let {
    installed,
    problems,
    onopen,
    onremove,
    onshare,
    onfolder,
    ondiscover,
  }: {
    installed: Installed[];
    /** What sharing left out, or why it stopped. */
    problems: string[];
    onopen: (id: string) => void;
    onshare: (model: Installed) => Promise<void>;
    onremove: (m: Installed) => void;
    onfolder: (id: string) => void;
    ondiscover: () => void;
  } = $props();
  const size = (model: Installed) => filesSize(installedFiles(model));
  const total = $derived(installed.reduce((n, m) => n + size(m), 0));
  let confirming = $state('');
  let saving = $state(false);
  async function toggle(model: Installed) {
    if (saving) return;
    saving = true;
    try {
      await onshare(model);
    } finally {
      saving = false;
    }
  }
</script>

{#snippet reasons(list: string[])}
  {#each list as reason, i (i)}<p class="selectable">{reason}</p>{/each}
{/snippet}

<section class="page">
  {#if problems.length}
    <div class="panel problems">
      <h2 class="panel-title">Sharing needs attention</h2>
      {@render reasons(problems.slice(0, 3))}
      {#if problems.length > 3}
        <details>
          <summary>{problems.length - 3} more</summary>
          {@render reasons(problems.slice(3))}
        </details>
      {/if}
    </div>
  {/if}
  {#if installed.length}
    <div class="panel">
      <h2 class="panel-title">
        Installed<small>{installed.length} · {formatBytes(total)}</small>
      </h2>
      <ul>
        <!-- A version can be in two folders. A folder deleted by hand can come back with
          another version, while the first one is still listed. -->
        {#each installed as model (model.id + model.path)}
          <li>
            <button class="open" onclick={() => onopen(model.id)}
              ><Glyph name={model.manifest.name} size={34} />
              <span class="name"
                ><strong>{model.manifest.name}</strong><small title={model.path}
                  >{fileCount(model)} · Version {model.manifest.version}</small
                ></span
              ></button
            >
            {#if confirming === model.id}
              <button
                class="control danger"
                onclick={() => {
                  confirming = '';
                  onremove(model);
                }}>Confirm removal</button
              >
              <button class="control" onclick={() => (confirming = '')}
                >Cancel</button
              >
            {:else}
              <span class="size">{formatBytes(size(model))}</span>
              <button
                class="share"
                role="switch"
                aria-label={'Share ' + model.manifest.name}
                aria-checked={model.shared === true}
                title={model.files
                  ? 'Share these files with people who connect to you directly. Catalogs list only complete models.'
                  : 'Share this version when background sharing is on'}
                disabled={saving}
                onclick={() => toggle(model)}
              >
                <Icon name="share" size="14" />{model.shared ? 'Shared' : 'Off'}
              </button>
              <button
                class="control"
                title={model.path}
                onclick={() => onfolder(model.id)}
                ><Icon name="folder" size="15" />Open folder</button
              >
              <button
                class="icon-button"
                title="Remove from library"
                aria-label={'Remove ' + model.manifest.name}
                onclick={() => (confirming = model.id)}
                ><Icon name="trash" /></button
              >
            {/if}
          </li>
        {/each}
      </ul>
    </div>
  {:else}
    <div class="panel empty">
      <Icon name="library" size="26" />
      <h2>Your library is empty</h2>
      <p>Models you download appear here once their files are verified.</p>
      <button class="control primary" onclick={ondiscover}>Browse models</button
      >
    </div>
  {/if}
</section>

<style>
  .problems {
    border-color: var(--danger-border);
    margin-bottom: 14px;
  }
  .problems p {
    padding: 10px 14px;
    overflow-wrap: anywhere;
  }
  .problems p + p,
  .problems details,
  .problems summary + p {
    border-top: 1px solid var(--divider);
  }
  .problems summary {
    padding: 10px 14px;
    color: var(--accent);
    /* The panel clips what sticks out. */
    outline-offset: -2px;
  }
  li,
  .open {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  li {
    padding: 10px 12px;
  }
  li + li {
    border-top: 1px solid var(--divider);
  }
  li:nth-child(even) {
    background: var(--stripe);
  }
  .open {
    text-align: left;
    flex: 1;
    min-width: 0;
  }
  .open:hover strong {
    color: var(--accent);
  }
  .name {
    display: grid;
    min-width: 0;
    gap: 3px;
  }
  strong,
  .name small {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  strong {
    font-weight: 600;
  }
  .name small {
    color: var(--muted);
    font-size: 11px;
    text-align: left;
  }
  .share {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-width: 74px;
    padding: 6px;
    border-radius: 5px;
    font-size: 12px;
    color: var(--muted);
  }
  .share:hover {
    background: var(--hover);
  }
  .share[aria-checked='true'] {
    color: var(--accent);
  }
  .size {
    color: var(--muted);
    font-variant-numeric: tabular-nums;
    font-size: 12px;
  }
</style>
