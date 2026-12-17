<script lang="ts">
  import {
    CatalogTable,
    InstalledRow,
    ModelRow,
    ModelCard,
    DetailPane,
    AvailabilityBar,
    TaskFilter,
    SourceRow,
    Switch,
    ProgressBar,
    TransferRow,
    NavItem,
    EmptyState,
  } from '../src';
  import type { Installed, SearchHit, Task } from '../src';
  import { models, source, components, filterModels } from './fixtures';
  const route = window.location.pathname.split('/').pop() ?? '';
  let selected = $state<SearchHit>(models[1]!);
  let query = $state('');
  let task = $state<Task | null>(null);
  let checked = $state(true);
  let shared = $state(false);
  const sampleInstalled: Installed = {
    id: models[1]!.id,
    manifest: models[1]!.entry.manifest,
    path: '/models/huihui-ai/Qwen3-32B-abliterated/1.0',
    managed: true,
  };
  let currentSource = $state(source);
  let installed = $state<Installed[]>([]);
  let message = $state('Sample data · actions stay in this preview');
  let filtered = $derived(filterModels(models, query, task));
  const install = (model: SearchHit) => {
    message = `Install requested: ${model.entry.manifest.name}`;
    installed = [
      ...installed,
      {
        id: model.id,
        manifest: model.entry.manifest,
        path: '/demo/models',
        managed: true,
      },
    ];
  };
  const select = (model: SearchHit) => {
    selected = model;
    message = `Selected ${model.entry.manifest.name}`;
  };
</script>

<svelte:head
  ><title>{route || 'Catalog'} · tornad UI preview</title></svelte:head
>
<div class="shell">
  <aside class="sidebar">
    <a class="brand" href="/"
      ><span class="logo" aria-hidden="true">t<span></span></span>tornad<span
        class="preview">UI preview</span
      ></a
    >
    <nav aria-label="Preview navigation">
      <NavItem label="Catalog" href="/" active={!route} /><NavItem
        label="Model cards"
        href="/cards"
        active={route === 'cards'}
      /><NavItem
        label="Library"
        href="/library"
        active={route === 'library'}
      /><NavItem
        label="Sources"
        href="/sources"
        active={route === 'sources'}
      /><NavItem
        label="Transfers"
        href="/transfers"
        active={route === 'transfers'}
      />
    </nav>
    <h2>COMPONENTS</h2>
    <nav class="components" aria-label="Component demos">
      {#each components as name (name)}<NavItem
          label={name}
          href={`/components/${name}`}
          active={route === name}
        />{/each}
    </nav>
    <p class="note">Shared Svelte 5 components.<br />Data in. Intents out.</p>
  </aside>
  <main>
    <header class="topbar">
      <div>
        <span class="eyebrow">TORNAD / COMPONENT LIBRARY</span>
        <h1>{route || 'Catalog'}</h1>
      </div>
      <span class="badge">Direction C</span>
    </header>
    {#if !route || route === 'CatalogTable'}
      <div class="toolbar">
        <label for="search">Search models</label><input
          id="search"
          type="search"
          bind:value={query}
          placeholder="Search models, publishers or tags"
        /><span>{filtered.length} models</span>
      </div>
      <div class="filters">
        <TaskFilter selected={task} onselect={(value) => (task = value)} />
      </div>
      <div class="catalog">
        <div class="results">
          <CatalogTable
            models={filtered}
            {selected}
            {installed}
            onselect={select}
            oninstall={install}
          />
          <p class="catalog-note">
            Browse the saved catalog. Install actions are simulated in this
            preview.
          </p>
        </div>
        <div class="details">
          <DetailPane
            model={selected}
            installed={installed.some((item) => item.id === selected.id)}
            oninstall={install}
            onfile={(file) => (message = `Open requested: ${file.path}`)}
          />
        </div>
      </div>
    {:else if route === 'cards' || route === 'ModelCard'}<div class="cards">
        {#each models as model (model.id)}<ModelCard
            {model}
            onselect={select}
          />{/each}
      </div>
    {:else if route === 'library' || route === 'InstalledRow'}<div
        class="stage"
      >
        <h2>Installed models</h2>
        <InstalledRow
          model={sampleInstalled}
          status="Ready"
          {shared}
          ontoggleshare={(_, value) => {
            shared = value;
            message = `Sharing ${value ? 'on' : 'off'}`;
          }}
        />
      </div>
    {:else if route === 'sources' || route === 'SourceRow'}<div class="stage">
        <h2>Your sources</h2>
        <p>
          Sources are prioritized locally. The saved catalog remains searchable
          offline.
        </p>
        <SourceRow
          source={currentSource}
          canMoveUp={false}
          canMoveDown={false}
          ontoggle={(_, enabled) => {
            currentSource = { ...currentSource, enabled };
            message = `Source ${enabled ? 'enabled' : 'disabled'}`;
          }}
          onmove={(_, direction) => (message = `Move requested: ${direction}`)}
        />
      </div>
    {:else if route === 'transfers' || route === 'TransferRow'}<div
        class="stage"
      >
        <h2>Transfers</h2>
        <TransferRow
          event={{
            type: 'progress',
            name: 'Qwen3-32B / shard-01.safetensors',
            bytes: 1_400_000_000,
          }}
          total={4_000_000_000}
          oncancel={() => (message = 'Cancel requested')}
        /><TransferRow
          event={{ type: 'finished', name: 'Kokoro-82M / model.onnx' }}
        /><TransferRow
          event={{ type: 'started', name: 'README.md', size: 2048 }}
        />
      </div>
    {:else if route === 'ModelRow'}<div class="stage">
        <table>
          <thead
            ><tr><th>Model</th><th>Task</th><th>Size</th><th>Install</th></tr
            ></thead
          ><tbody
            ><ModelRow
              model={selected}
              selected
              onselect={select}
              oninstall={install}
            /></tbody
          >
        </table>
      </div>
    {:else if route === 'DetailPane'}<div class="narrow">
        <DetailPane model={selected} oninstall={install} />
      </div>
    {:else if route === 'AvailabilityBar'}<div class="stage examples">
        <AvailabilityBar
          seeders={128}
          parts={[3, 5, 2, 7, 3, 1, 2, 5, 8, 2, 3, 4]}
        /><AvailabilityBar seeders={0} /><AvailabilityBar />
      </div>
    {:else if route === 'TaskFilter'}<div class="stage">
        <TaskFilter
          selected={task}
          onselect={(value) => {
            task = value;
            message = `Task selected: ${value ?? 'all'}`;
          }}
        />
      </div>
    {:else if route === 'Switch'}<div class="stage examples">
        <span>Share installed models (preview)</span><Switch
          label="Share installed models"
          {checked}
          ontoggle={(value) => {
            checked = value;
            message = `Sharing ${value ? 'on' : 'off'}`;
          }}
        /><Switch
          label="Disabled example"
          checked={false}
          disabled
          ontoggle={() => {}}
        />
      </div>
    {:else if route === 'ProgressBar'}<div class="stage examples">
        <span>Download · 35%</span><ProgressBar
          label="Download"
          bytes={35}
          total={100}
        /><span>Upload · 60%</span><ProgressBar
          label="Upload"
          bytes={60}
          total={100}
          direction="upload"
        /><span>Total unknown</span><ProgressBar
          label="Unknown total"
          bytes={0}
        />
      </div>
    {:else if route === 'NavItem'}<nav
        class="stage"
        aria-label="Navigation example"
      >
        <NavItem label="Catalog" href="/" active /><NavItem
          label="Transfers"
          href="/transfers"
          count={2}
        />
      </nav>
    {:else if route === 'EmptyState'}<EmptyState
        title="No models installed"
        description="Browse your catalog to find a model for your next project."
        actionLabel="Explore catalog"
        onaction={() => (message = 'Explore catalog requested')}
      />
    {:else}<EmptyState
        title="Demo not found"
        description="Choose a component from the sidebar."
      />{/if}
    <footer role="status">{message}</footer>
  </main>
</div>

<style>
  :global(body) {
    margin: 0;
    background: var(--tn-page);
    color: var(--tn-text);
    font: 14px var(--tn-font);
  }
  :global(*) {
    box-sizing: border-box;
  }
  .shell {
    display: grid;
    grid-template-columns: 220px minmax(0, 1fr);
    min-height: 100vh;
  }
  .sidebar {
    background: var(--tn-sidebar);
    border-right: 1px solid var(--tn-border);
    padding: 24px 12px 16px;
  }
  .brand {
    display: flex;
    align-items: center;
    gap: 9px;
    text-decoration: none;
    color: var(--tn-text);
    font-size: 20px;
    font-weight: 800;
    letter-spacing: -0.04em;
    margin: 0 6px 28px;
    min-height: var(--tn-target);
  }
  .logo {
    width: 30px;
    height: 30px;
    border-radius: var(--tn-radius-control);
    background: var(--tn-text);
    color: white;
    font: 800 29px/28px var(--tn-font);
    padding-left: 7px;
    position: relative;
  }
  .logo span {
    position: absolute;
    right: 3px;
    bottom: 5px;
    width: 6px;
    height: 6px;
    border-radius: var(--tn-radius-pill);
    background: var(--tn-brand);
  }
  .preview {
    margin-left: auto;
    letter-spacing: 0;
    font-size: 10px;
    color: var(--tn-muted);
    font-weight: 500;
  }
  .sidebar h2 {
    margin: 28px 12px 8px;
    font-size: 11px;
    letter-spacing: 0.08em;
    color: var(--tn-muted);
  }
  .note {
    font-size: 12px;
    line-height: 1.8;
    color: var(--tn-muted);
    margin: 28px 12px 0;
  }
  main {
    min-width: 0;
    background: var(--tn-surface);
    display: flex;
    flex-direction: column;
  }
  .topbar {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 16px;
    padding: 26px 28px 22px;
    border-bottom: 1px solid var(--tn-border);
  }
  .eyebrow {
    font-size: 10px;
    font-weight: 600;
    color: var(--tn-muted);
    letter-spacing: 0.1em;
  }
  h1 {
    margin: 8px 0 0;
    font-size: 24px;
    letter-spacing: -0.03em;
  }
  .badge {
    font-size: 12px;
    padding: 6px 10px;
    border: 1px solid var(--tn-border);
    border-radius: var(--tn-radius-pill);
    color: var(--tn-muted);
    white-space: nowrap;
  }
  .toolbar {
    display: flex;
    align-items: center;
    gap: 16px;
    padding: 16px 24px 8px;
  }
  .toolbar label {
    position: absolute;
    clip-path: inset(50%);
    height: 1px;
    width: 1px;
    overflow: hidden;
  }
  input {
    flex: 1;
    min-width: 0;
    min-height: var(--tn-target);
    border: 1px solid var(--tn-control-border);
    border-radius: var(--tn-radius-control);
    padding: 0 12px;
    background: var(--tn-page);
    font: inherit;
  }
  input:focus-visible {
    outline: 2px solid var(--tn-link);
  }
  .toolbar span {
    color: var(--tn-muted);
    font-size: 13px;
    white-space: nowrap;
  }
  .filters {
    padding: 4px 24px 16px;
    border-bottom: 1px solid var(--tn-border);
  }
  .catalog {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 300px;
    flex: 1;
  }
  .results {
    min-width: 0;
  }
  .details {
    border-left: 1px solid var(--tn-border);
  }
  .catalog-note {
    margin: 28px 16px;
    color: var(--tn-muted);
    font-size: 12px;
    line-height: 1.6;
  }
  .cards {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(260px, 1fr));
    gap: 20px;
    padding: 28px;
  }
  .stage {
    margin: 28px;
    max-width: 900px;
  }
  .stage h2 {
    font-size: 20px;
  }
  .stage p {
    color: var(--tn-muted);
    line-height: 1.7;
  }
  .narrow {
    max-width: 380px;
    margin: 24px;
    border: 1px solid var(--tn-border);
    border-radius: var(--tn-radius-panel);
    overflow: hidden;
  }
  .examples {
    display: flex;
    flex-direction: column;
    gap: 20px;
    min-width: 240px;
  }
  table {
    width: 100%;
    border-collapse: collapse;
  }
  th {
    text-align: left;
    padding: 12px;
    color: var(--tn-muted);
    font-weight: 500;
  }
  footer {
    margin-top: auto;
    min-height: var(--tn-target);
    display: flex;
    align-items: center;
    padding: 12px 24px;
    border-top: 1px solid var(--tn-border);
    background: var(--tn-page);
    color: var(--tn-muted);
    font-size: 12px;
    overflow-wrap: anywhere;
  }
  @media (max-width: 1100px) {
    .catalog {
      grid-template-columns: minmax(0, 1fr);
    }
    .details {
      border-left: 0;
      border-top: 1px solid var(--tn-border);
    }
  }
  @media (max-width: 700px) {
    .shell {
      grid-template-columns: minmax(0, 1fr);
    }
    .sidebar {
      border-right: 0;
      border-bottom: 1px solid var(--tn-border);
      padding: 12px;
    }
    .brand {
      margin-bottom: 8px;
    }
    .sidebar nav {
      display: flex;
      overflow-x: auto;
    }
    .sidebar .components {
      display: flex;
    }
    .sidebar h2 {
      margin-top: 12px;
    }
    .note {
      display: none;
    }
    .topbar {
      padding: 20px;
    }
    .toolbar,
    .filters {
      padding-left: 16px;
      padding-right: 16px;
    }
    .stage {
      margin: 20px;
    }
  }
</style>
