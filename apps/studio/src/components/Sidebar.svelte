<script lang="ts">
  import type { SourceView } from '@tornad/ui';
  import Icon, { type IconName } from './Icon.svelte';
  import { PublisherGlyph as Glyph } from '@tornad/ui';
  import Progress from './Progress.svelte';
  import { fraction, type Download } from '../lib/downloads';
  import type { View } from '../lib/catalog';
  import type { Status } from '../lib/api';
  import { sharingLabel } from '../lib/sharing';
  import logo from '../tornad.svg';
  let {
    view,
    installed,
    downloading,
    sources,
    status,
    onview,
    onsharing,
    active,
    syncing,
  }: {
    view: View;
    installed: number;
    downloading: number;
    sources: readonly SourceView[];
    status: Status;
    onview: (v: View) => void;
    onsharing: (on: boolean) => void;
    active: Download | undefined;
    syncing: boolean;
  } = $props();
  const mac = navigator.platform.toLowerCase().includes('mac');
  const pages: { target: View; label: string; icon: IconName }[] = [
    {
      target: { kind: 'catalog', category: 'all' },
      label: 'Discover',
      icon: 'discover',
    },
    { target: { kind: 'library' }, label: 'Library', icon: 'library' },
    { target: { kind: 'transfers' }, label: 'Transfers', icon: 'transfers' },
  ];
  const filtered = $derived(view.kind === 'catalog' ? view.source : undefined);
</script>

<aside>
  <div class="brand" class:mac data-tauri-drag-region>
    <img alt="" width="24" height="24" src={logo} /><strong>tornad</strong><span
      >studio</span
    >
  </div>
  <nav aria-label="Studio">
    {#each pages as page (page.label)}
      {@const count =
        page.target.kind === 'library'
          ? installed
          : page.target.kind === 'transfers'
            ? downloading
            : 0}
      <button
        class="item"
        aria-current={page.target.kind === view.kind && !filtered
          ? 'page'
          : undefined}
        onclick={() => onview(page.target)}
      >
        <Icon name={page.icon} size="17" />{page.label}
        {#if count}<span class="count">{count}</span>{/if}
      </button>
    {/each}
  </nav>
  <section>
    <h2>
      <button
        class="manage"
        aria-current={view.kind === 'sources' ? 'page' : undefined}
        onclick={() => onview({ kind: 'sources' })}>Sources</button
      ><button
        aria-label="Add source"
        title="Add source"
        class="icon-button"
        onclick={() => onview({ kind: 'sources' })}><Icon name="plus" /></button
      >
    </h2>
    <div class="catalogs">
      {#each sources.filter((s) => s.enabled) as source (source.name)}
        <button
          class="item"
          class:unsynced={source.sequence === null}
          title={source.sequence === null
            ? 'Update this catalog to see models'
            : source.name}
          aria-current={filtered === source.name ? 'page' : undefined}
          onclick={() =>
            onview({ kind: 'catalog', category: 'all', source: source.name })}
        >
          {#if source.name === 'tornad'}<img
              src={logo}
              width="17"
              height="17"
              alt=""
            />{:else}<Glyph name={source.name} size={17} />{/if}
          <span class="source">{source.name}</span>
        </button>
      {:else}
        <button class="item" onclick={() => onview({ kind: 'sources' })}
          >Manage sources</button
        >
      {/each}
    </div>
  </section>
  <footer>
    {#if active}
      <button
        class="running"
        title={active.name}
        aria-label="View active download"
        onclick={() => onview({ kind: 'transfers' })}
      >
        <strong>{active.name.split('/').pop()}</strong>
        <Progress
          label={`Downloading ${active.name}`}
          value={fraction(active)}
          speed={active.speed}
        />
      </button>
    {/if}
    <button
      class="item"
      aria-current={view.kind === 'publish' ? 'page' : undefined}
      onclick={() => onview({ kind: 'publish' })}
      ><Icon name="publish" size="17" />Publish</button
    >
    <button
      class="item"
      aria-current={view.kind === 'settings' ? 'page' : undefined}
      onclick={() => onview({ kind: 'settings' })}
      ><Icon name="settings" size="17" />Settings</button
    >
    <div class="sharing">
      <button
        class="details"
        onclick={() =>
          onview({ kind: status.problems.length ? 'library' : 'settings' })}
        title={status.problems.length
          ? 'See what needs attention'
          : 'Sharing settings'}
      >
        <Icon name="sources" size="17" />
        <span
          >{sharingLabel(status, !!active || syncing)}
          {#if status.problems.length}<small class="attention"
              >See Library</small
            >{:else if status.local_only}<small>Local mode</small>{/if}
        </span>
      </button>
      <button
        class="switch"
        aria-label="Share models"
        role="switch"
        aria-checked={status.sharing}
        disabled={!!status.error}
        onclick={() => onsharing(!status.sharing)}
      ></button>
      <!-- Browsers ignore a live region inside a button. A stop has its own notice. -->
      <span class="visually-hidden" role="status"
        >{status.sharing && status.problems.length
          ? 'Sharing needs attention. See Library.'
          : ''}</span
      >
    </div>
  </footer>
</aside>

<style>
  aside {
    display: flex;
    flex-direction: column;
    min-height: 0;
    background: var(--sidebar);
    border-right: 1px solid var(--border);
    padding: 0 10px;
  }
  .brand {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 21px 8px 20px;
    color: var(--muted);
    font-size: 15px;
    letter-spacing: -0.04em;
  }
  .brand.mac {
    padding-top: 37px;
  }
  .brand > * {
    pointer-events: none;
  }
  .brand strong {
    margin-left: 2px;
    color: var(--text);
    letter-spacing: -0.065em;
    font-weight: 760;
    font-size: 22px;
  }
  .brand span {
    margin-top: 2px;
    font-weight: 440;
  }
  :global([data-theme='dark']) img {
    filter: brightness(1.47) saturate(0.9);
  }
  .item,
  .details {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 37px;
    color: var(--secondary);
    font-weight: 500;
    min-width: 0;
  }
  .item {
    width: 100%;
    padding: 0 10px;
    border-radius: var(--tn-radius-control);
    margin-bottom: 1px;
  }
  .item :global(svg) {
    flex: none;
  }
  .item:hover {
    background: var(--hover);
  }
  .item[aria-current] {
    background: var(--selected);
    color: var(--accent);
    font-weight: 650;
  }
  .count {
    margin-left: auto;
    font-size: 11.5px;
    color: var(--muted);
  }
  section {
    margin-top: 14px;
    border-top: 1px solid var(--border);
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  h2 {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 11.5px;
    font-weight: 600;
    color: var(--faint);
    margin: 8px 2px 3px 10px;
  }
  .catalogs {
    overflow: auto;
  }
  .catalogs .item {
    min-height: 34px;
    font-size: 12.5px;
  }
  .source {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .unsynced {
    color: var(--faint);
  }
  footer {
    margin-top: auto;
    padding-top: 8px;
  }
  .sharing {
    margin: 9px -10px 0;
    padding: 0 18px;
    min-height: 55px;
    border-top: 1px solid var(--border);
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  .details {
    color: var(--muted);
    font-size: 12px;
  }
  .manage {
    text-align: left;
    flex: 1;
    padding-block: 4px;
    font-size: 12px;
  }
  .manage[aria-current],
  .manage:hover {
    color: var(--accent);
  }
  .running {
    width: 100%;
    padding: 9px 10px;
    text-align: left;
    border-radius: 6px;
    margin-bottom: 5px;
    animation: fade-in 170ms ease-out;
  }
  .running:hover {
    background: var(--hover);
  }
  .running strong {
    display: block;
    font-size: 12px;
    font-weight: 550;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    margin-bottom: 6px;
  }
  .details span {
    text-align: left;
  }
  .details small {
    display: block;
    font-size: 10.5px;
    color: var(--faint);
  }
  .details small.attention {
    color: var(--warning);
  }
  .details:hover {
    color: var(--text);
  }
  @media (max-height: 620px) {
    .brand {
      padding-bottom: 8px;
    }
    section {
      margin-top: 4px;
    }
    h2 {
      margin-top: 2px;
    }
  }
</style>
