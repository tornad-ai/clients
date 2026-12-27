<script lang="ts">
  import { SvelteSet } from 'svelte/reactivity';
  import {
    formatBytes,
    type Installed,
    type ModelFile,
    type SearchHit,
    type SourceView,
  } from '@tornad/ui';
  import { onMount, tick } from 'svelte';
  import Library from './components/Library.svelte';
  import Board from './components/Board.svelte';
  import Transfers from './components/Transfers.svelte';
  import Settings from './components/Settings.svelte';
  import Publisher from './components/Publisher.svelte';
  import ModelView from './components/ModelView.svelte';
  import Palette from './components/Palette.svelte';
  import Sidebar from './components/Sidebar.svelte';
  import Sources from './components/Sources.svelte';
  import Icon from './components/Icon.svelte';
  import {
    api,
    type Invitation,
    type Link,
    type StudioSource,
    type Status,
  } from './lib/api';
  import { type View } from './lib/catalog';
  import {
    activate,
    apply,
    ended,
    loadStopped,
    queued,
    resume,
    saveStopped,
    stop,
    type Download,
  } from './lib/downloads';
  import type { Command } from './lib/palette';
  import { sharingLabel } from './lib/sharing';
  import { moved } from './lib/sources';
  import {
    applyTheme,
    compactRows,
    saveDensity,
    loadTheme,
    type Theme,
  } from './lib/theme';

  let view = $state<View>({ kind: 'catalog', category: 'all' });
  let models = $state.raw<SearchHit[]>([]);
  let opened = $state<SearchHit | null>(null);
  let linked = $state<{ id: string; error?: string } | null>(null);
  let linkRevision = 0;
  function leaveRelease() {
    ++linkRevision;
    linked = null;
    opened = null;
  }
  let installed = $state<Installed[]>([]);
  let sources = $state<StudioSource[]>([]);
  const officialModel = $derived(
    opened &&
      (linked?.id === opened.id ||
        sources.some((s) => s.official && s.name === opened?.source)),
  );
  let downloads = $state<Download[]>(loadStopped(localStorage));
  let status = $state<Status>({
    sharing: false,
    serving: null,
    error: null,
    local_only: false,
    problems: [],
  });
  let theme = $state<Theme>(loadTheme());
  let palette = $state(false);
  let syncing = $state(false);
  let toast = $state<string | null>(null);
  /** Live seeders per version id, or null when no source counts them. */
  let seeders = $state<Record<string, number> | null>(null);
  const seedersOf = (id: string) => (seeders ? (seeders[id] ?? 0) : null);

  const titles = {
    catalog: 'Discover',
    sources: 'Sources',
    transfers: 'Transfers',
    library: 'Library',
    publish: 'Publish',
    settings: 'Settings',
  };
  let query = $state('');
  let field = $state<HTMLInputElement>();
  let compact = $state(compactRows());
  let loading = $state(true);
  let editingSources = $state(false);
  let scoped = $state.raw<{ name: string; rows: SearchHit[] } | null>(null);
  const scope = $derived(view.kind === 'catalog' ? view.source : undefined);
  const visible = $derived(
    scope ? (scoped?.name === scope ? scoped.rows : []) : models,
  );
  const title = $derived(scope ?? titles[view.kind]);
  const active = $derived(downloads.find((d) => d.state === 'active'));
  function changeDensity() {
    compact = !compact;
    saveDensity(compact);
  }
  // A version can be in several folders. A download adds to the first one.
  let installations = $derived(
    new Map([...installed].reverse().map((m) => [m.id, m])),
  );
  let sorted = $derived(
    [...sources].sort(
      (a, b) => a.priority - b.priority || a.name.localeCompare(b.name),
    ),
  );
  const commands: Command[] = [
    {
      id: 'sync',
      label: 'Update catalogs',
      hint: 'Fetch the latest signed catalogs',
    },
    { id: 'catalog', label: 'Discover', hint: 'Browse all models' },
    { id: 'library', label: 'Library', hint: 'Installed models' },
    { id: 'transfers', label: 'Transfers', hint: 'Download queue' },
    { id: 'settings', label: 'Settings', hint: 'Appearance and sharing' },
    { id: 'publish', label: 'Publish', hint: 'Sign a catalog' },
    { id: 'sources', label: 'Go to Sources', hint: 'Signed catalogs' },
    {
      id: 'sharing',
      label: 'Pause or resume sharing',
      hint: 'Background sharing',
    },
    { id: 'theme', label: 'Switch light and dark', hint: 'Appearance' },
  ];

  $effect(() => saveStopped(downloads, localStorage));

  let toastTimer: ReturnType<typeof setTimeout> | undefined;
  function say(message: string) {
    toast = message;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => (toast = null), 4000);
  }
  const fail = (e: unknown) => say(String(e));

  // A scoped lookup resolves the actual source even if a higher-priority one
  // publishes the same name. Ignore late replies after navigation.
  $effect(() => {
    const source = scope;
    if (!source) {
      scoped = null;
      return;
    }
    const snapshot = models;
    let current = true;
    api.search('', source).then(
      (rows) => {
        if (current && models === snapshot) scoped = { name: source, rows };
      },
      (e) => {
        if (current) {
          fail(e);
          discover();
        }
      },
    );
    return () => {
      current = false;
    };
  });
  let revision = 0;
  async function refresh() {
    const request = ++revision;
    try {
      const latest = await Promise.all([
        api.search(''),
        api.installed(),
        api.sources(),
      ]);
      if (request === revision) [models, installed, sources] = latest;
    } catch (e) {
      if (request === revision) fail(e);
    } finally {
      if (request === revision) loading = false;
    }
  }
  async function openInstalled(id: string) {
    const model = models.find((m) => m.id === id);
    if (model) {
      open(model);
      return;
    }
    const returnView = view;
    try {
      const detail = await api.info('tornad:' + id);
      if (view === returnView) open(detail);
    } catch (e) {
      fail(e);
    }
  }
  function discover() {
    go({ kind: 'catalog', category: 'all' });
  }

  async function install(
    model: SearchHit,
    files: ModelFile[] = model.entry.manifest.files,
  ) {
    if (leaving(model.id, model.entry.manifest.name)) return;
    const existing = downloads.find((d) => d.id === model.id);
    if (existing && existing.state !== 'stopped') return;
    downloads = existing
      ? resume(downloads, model.id, Date.now())
      : activate([
          ...downloads,
          {
            ...queued(model.id, model.entry.manifest.name, files, Date.now()),
            official: linked?.id === model.id,
          },
        ]);
    await download(model.id, model.entry.manifest.name);
  }
  async function download(id: string, name: string) {
    try {
      const row = downloads.find((d) => d.id === id);
      if (!row) return;
      await api.install(
        `tornad:${id}`,
        row.files.map((f) => f.path),
        !!row.official,
      );
      downloads = activate(downloads.filter((d) => d.id !== id));
      say(`${name} is ready`);
    } catch (e) {
      const stopping = downloads.some(
        (d) => d.id === id && (d.state === 'stopping' || d.state === 'stopped'),
      );
      downloads = ended(downloads, id, String(e));
      if (!stopping) fail(e);
    }
    await refresh();
  }
  function stopDownload(d: Download) {
    downloads = stop(downloads, d.id);
    api.cancel(`tornad:${d.id}`).catch(fail);
  }
  function resumeDownload(d: Download) {
    if (leaving(d.id, d.name)) return;
    downloads = resume(downloads, d.id, Date.now());
    if (linked?.id === d.id)
      downloads = downloads.map((item) =>
        item.id === d.id ? { ...item, official: true } : item,
      );
    download(d.id, d.name);
  }
  async function discard(d: Download) {
    try {
      const removed = await api.discard(d.id);
      downloads = downloads.filter((x) => x.id !== d.id);
      say(
        `Deleted the downloaded part of ${d.name} · ${formatBytes(removed.freed)} freed`,
      );
    } catch (e) {
      fail(e);
    }
  }
  // A removal waits for the running transfer, which can take hours. A download that starts
  // meanwhile would bring the model back.
  const removing = new SvelteSet<string>();
  function leaving(id: string, name: string): boolean {
    if (!removing.has(id)) return false;
    say(`${name} is being removed. Try again once it is gone.`);
    return true;
  }
  async function remove(id: string, name: string) {
    if (leaving(id, name)) return;
    removing.add(id);
    try {
      // An addition still to come would hold this up, then bring its files back.
      if (downloads.some((d) => d.id === id && d.state !== 'stopped')) {
        downloads = stop(downloads, id);
        await api.cancel(`tornad:${id}`);
      }
      const removed = await api.remove(`tornad:${id}`);
      // That also freed what the addition had received.
      downloads = activate(downloads.filter((d) => d.id !== id));
      // The page must not offer to add files to it until the library is read again.
      installed = installed.filter((m) => m.id !== id);
      say(`Removed ${name} · ${formatBytes(removed.freed)} freed`);
    } catch (e) {
      fail(e);
    } finally {
      removing.delete(id);
    }
    await refresh();
  }
  async function sync(reload = true) {
    if (syncing) return;
    syncing = true;
    try {
      await api.sync();
      say('Catalogs are up to date');
    } catch (e) {
      fail(e);
    } finally {
      if (reload) await refresh();
      syncing = false;
    }
  }
  async function setSharing(on: boolean) {
    try {
      await api.setSharing(on);
    } catch (e) {
      fail(e);
    }
  }
  function toggleTheme() {
    theme = theme === 'dark' ? 'light' : 'dark';
    applyTheme(theme);
  }
  function go(next: View) {
    query = '';
    view = { ...next };
    leaveRelease();
  }
  function open(model: SearchHit) {
    leaveRelease();
    opened = model;
    palette = false;
  }
  function run(command: Command) {
    palette = false;
    if (command.id === 'sync' && !editingSources) sync();
    else if (command.id === 'catalog') discover();
    else if (
      command.id === 'library' ||
      command.id === 'settings' ||
      command.id === 'transfers' ||
      command.id === 'publish'
    )
      go({ kind: command.id });
    else if (command.id === 'sources') go({ kind: 'sources' });
    else if (command.id === 'sharing') setSharing(!status.sharing);
    else if (command.id === 'theme') toggleTheme();
  }
  async function editSources(write: () => Promise<void>) {
    if (editingSources || syncing) return;
    editingSources = true;
    try {
      await write();
    } catch (e) {
      fail(e);
    } finally {
      await refresh();
      editingSources = false;
    }
  }
  function move(source: SourceView, direction: 'up' | 'down') {
    return editSources(async () => {
      for (const [name, priority] of moved(sources, source.name, direction)) {
        await api.prioritizeSource(name, priority);
      }
    });
  }
  function toggleSource(source: SourceView, enabled: boolean) {
    return editSources(() => api.enableSource(source.name, enabled));
  }
  function addSource(name: string, key: string) {
    return editSources(async () => {
      await api.addSource(name, key);
      invitation = null;
      await sync(false);
    });
  }
  // A control can disappear after the first click (e.g. closing quick find).
  // Keep the rest of that native multi-click on the original control.
  let firstControl: WeakRef<Element> | undefined;
  function guardClick(event: MouseEvent) {
    if (!event.detail || !(event.target instanceof Element)) return;
    const control = event.target.closest('button, summary, tbody tr');
    if (event.detail === 1) {
      firstControl = control ? new WeakRef(control) : undefined;
    } else if (control && firstControl && control !== firstControl.deref()) {
      event.preventDefault();
      event.stopPropagation();
    }
  }

  function keys(e: KeyboardEvent) {
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
      e.preventDefault();
      palette = !palette;
    } else if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'f') {
      e.preventDefault();
      palette = false;
      leaveRelease();
      if (view.kind !== 'catalog') discover();
      void tick().then(() => field?.select());
    } else if (e.key === 'Escape' && (opened || linked) && !palette) {
      leaveRelease();
    }
  }

  let invitation = $state<Invitation | null>(null);
  function reviewInvitation(next: Invitation | null) {
    invitation = next;
    if (!next) return;
    palette = false;
    go({ kind: 'sources' });
  }
  async function openRelease(id: string) {
    if (linked?.id === id && !linked.error) return;
    leaveRelease();
    const current = linkRevision;
    palette = false;
    linked = { id };
    try {
      const model = await api.release(id);
      if (linkRevision !== current) return;
      if (model.id !== id) throw new Error('This is a different version.');
      await refresh();
      if (current === linkRevision) opened = model;
    } catch (error) {
      if (linkRevision === current) linked = { id, error: String(error) };
    }
  }
  function follow(link: Link) {
    if (link.kind === 'source') reviewInvitation(link.value);
    else void openRelease(link.value);
  }
  onMount(() => {
    // Listen first so a running-app event wins over a late startup response.
    const start = linkRevision;
    const listen = api.onLink(follow);
    listen
      .then(() => api.initialLink())
      .then((initial) => {
        if (initial && linkRevision === start) follow(initial);
      })
      .catch(fail);
    const stops = [
      listen,
      api.onEvent((event) => {
        downloads = apply(downloads, event, Date.now());
        if (event.type === 'warning') say(event.message);
      }),
      api.onStatus((next) => (status = next)),
    ];
    api.status().then((s) => (status = s), fail);
    refresh();
    // Indexers count seeders seen in the last 10 minutes; a minute is fresh enough.
    const count = () =>
      api.seeders().then(
        (s) => (seeders = s),
        () => {},
      );
    count();
    const counting = setInterval(count, 60_000);
    return () => {
      ++linkRevision;
      clearInterval(counting);
      clearTimeout(toastTimer);
      stops.forEach((stop) => stop.then((f) => f()));
    };
  });
</script>

<svelte:window onkeydown={keys} onclickcapture={guardClick} />

<div class="app" class:comfortable={!compact} inert={palette}>
  <Sidebar
    {view}
    installed={installed.length}
    downloading={downloads.length}
    {active}
    {syncing}
    sources={sorted}
    {status}
    onview={go}
    onsharing={setSharing}
  />
  <main>
    <header data-tauri-drag-region>
      {#if opened || linked}
        <button class="back control" onclick={leaveRelease}
          ><Icon name="back" size="16" />Back to {title}</button
        >
      {:else}
        <h1 data-tauri-drag-region>{title}</h1>
        {#if scope}<button
            class="icon-button"
            aria-label="All catalogs"
            title="All catalogs"
            onclick={discover}><Icon name="close" /></button
          >{/if}
      {/if}
      <div class="tools" data-tauri-drag-region>
        {#if officialModel && opened}
          {@const id = opened.id}
          <button
            class="control"
            onclick={() => api.discussion(id).catch(fail)}
            title="Open discussion on Tornad">Discussion ↗</button
          >
        {/if}
        {#if view.kind === 'catalog' && !opened && !linked}
          <label class="search"
            ><Icon name="search" size="16" />
            <input
              aria-label="Search models"
              placeholder="Search models or creators"
              bind:this={field}
              bind:value={query}
              onkeydown={(e) => {
                if (e.key === 'Escape') query = '';
              }}
            />
            {#if query}<button
                aria-label="Clear search"
                onclick={() => {
                  query = '';
                  field?.focus();
                }}><Icon name="close" size="14" /></button
              >{/if}
          </label>
        {/if}
        <button
          class="icon-button"
          class:spinning={syncing}
          disabled={syncing || editingSources}
          aria-label="Update catalogs"
          title="Update catalogs"
          onclick={() => sync()}><Icon name="refresh" /></button
        >
        <button
          class="icon-button"
          aria-label={theme === 'dark' ? 'Use light theme' : 'Use dark theme'}
          title="Switch theme"
          onclick={toggleTheme}
          ><Icon name={theme === 'dark' ? 'sun' : 'moon'} /></button
        >
      </div>
    </header>
    {#if status.error}
      <p class="banner" role="alert">
        {status.error}
        <button
          class="control"
          onclick={() =>
            api
              .status()
              .then((s) => (status = s))
              .then(refresh)
              .catch(fail)}>Try again</button
        >
      </p>
    {/if}
    {#if opened}
      <div class="content">
        {#if linked && !installations.has(opened.id) && !downloads.some((d) => d.id === opened?.id)}
          <div class="sharing-note">
            Files are saved to Library. {status.sharing
              ? 'Sharing starts after verification. You can turn it off in Library.'
              : `Sharing is ${sharingLabel(status, false).toLowerCase()}.`}
          </div>
        {/if}
        {#key opened.id}
          <ModelView
            model={opened}
            installed={installations.get(opened.id)}
            download={downloads.find((d) => d.id === opened?.id)}
            seeders={seedersOf(opened.id)}
            oninstall={install}
            onfolder={(id) => api.openFolder(id).catch(fail)}
            onremove={(m) => remove(m.id, m.entry.manifest.name)}
            onstop={stopDownload}
            onresume={resumeDownload}
            ondiscard={discard}
          />
        {/key}
      </div>
    {:else if linked}
      {@const id = linked.id}
      <div class="content">
        <div class="panel empty">
          {#if linked.error}
            <h2>Can’t open this release</h2>
            <p role="alert">{linked.error}</p>
            <div>
              <button class="control primary" onclick={() => openRelease(id)}
                >Try again</button
              >
              <button class="control" onclick={() => go({ kind: 'sources' })}
                >Sources</button
              >
            </div>
          {:else}
            <div class="spinning"><Icon name="refresh" /></div>
            <p role="status">Finding this version in the Tornad catalog…</p>
          {/if}
        </div>
      </div>
    {/if}
    {#key view.kind}
      <div class="content" hidden={!!opened || !!linked}>
        {#if view.kind === 'catalog'}
          {#if loading || (scope && scoped?.name !== scope)}
            <div class="empty" role="status">Reading catalogs…</div>
          {:else if !visible.length}
            <div class="page">
              <div class="panel empty">
                <Icon name="sources" size="28" />
                <h2>{scope ? 'No models in this catalog' : 'No models yet'}</h2>
                <p>
                  Update your catalogs or add a source with a publisher’s
                  invitation.
                </p>
                <div>
                  <button
                    class="control primary"
                    disabled={syncing || editingSources}
                    onclick={() => sync()}
                    >{syncing ? 'Updating…' : 'Update catalogs'}</button
                  >
                  <button
                    class="control"
                    onclick={() => go({ kind: 'sources' })}>Add a source</button
                  >
                </div>
              </div>
            </div>
          {:else}
            <Board
              scoped={!!scope}
              models={visible}
              bind:query
              bind:category={view.category}
              installed={installations}
              {downloads}
              {seeders}
              onopen={open}
              oninstall={(model) => install(model)}
              onstop={stopDownload}
              onresume={resumeDownload}
              ondiscard={discard}
            />
          {/if}
        {:else if view.kind === 'library'}
          <Library
            {installed}
            problems={status.problems}
            onopen={openInstalled}
            onshare={async (model) => {
              try {
                await api.setModelSharing(model.id, !model.shared);
                await refresh();
              } catch (e) {
                fail(e);
              }
            }}
            onremove={(m) => remove(m.id, m.manifest.name)}
            onfolder={(id) => api.openFolder(id).catch(fail)}
            ondiscover={discover}
          />
        {:else if view.kind === 'transfers'}
          <Transfers
            {downloads}
            onstop={stopDownload}
            onresume={resumeDownload}
            ondiscard={discard}
            ondiscover={discover}
            onlibrary={() => go({ kind: 'library' })}
          />
        {:else if view.kind === 'publish'}
          <div class="page">
            <Publisher
              name=""
              start
              sharing={status.sharing}
              onrefresh={refresh}
              onclose={() => go({ kind: 'sources' })}
            />
          </div>
        {:else if view.kind === 'settings'}
          <Settings
            {status}
            {theme}
            {compact}
            onsharing={setSharing}
            ontheme={toggleTheme}
            ondensity={changeDensity}
          />
        {:else}
          <Sources
            sources={sorted}
            {invitation}
            onreview={reviewInvitation}
            onrefresh={refresh}
            sharing={status.sharing}
            busy={syncing || editingSources}
            ontoggle={toggleSource}
            onmove={move}
            onadd={addSource}
            onpublish={() => go({ kind: 'publish' })}
          />
        {/if}
      </div>
    {/key}
  </main>
</div>

{#if palette}
  <Palette
    {models}
    {commands}
    onpick={open}
    onrun={run}
    onclose={() => (palette = false)}
  />
{/if}
{#if toast}
  <div class="toast" role="status">
    {toast}
  </div>
{/if}

<style>
  .app {
    display: grid;
    grid-template-columns: clamp(174px, 16vw, 205px) minmax(0, 1fr);
    height: 100vh;
  }
  .comfortable {
    --row: var(--tn-row);
  }
  main {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
  }
  header,
  .tools,
  .search {
    display: flex;
    align-items: center;
  }
  header {
    height: 69px;
    padding: 0 var(--gutter);
    gap: 8px;
    flex: none;
  }
  h1 {
    font-size: 22px;
    letter-spacing: -0.04em;
    font-weight: 675;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .back {
    max-width: 65%;
    overflow: hidden;
  }
  .tools {
    margin-left: auto;
    gap: 6px;
    flex: none;
  }
  .search {
    width: clamp(226px, 31vw, 400px);
    height: 38px;
    gap: 7px;
    padding: 0 9px;
    border-radius: 11px;
    background: var(--sidebar);
    border: 1px solid var(--border-strong);
    color: var(--muted);
    margin-right: 5px;
  }
  .search:focus-within {
    border-color: var(--accent);
    box-shadow: 0 0 0 2px var(--accent-soft);
  }
  input {
    border: 0;
    outline: 0;
    min-width: 0;
    flex: 1;
    background: none;
    color: var(--text);
    font-size: 12.5px;
  }
  input::placeholder {
    color: var(--faint);
  }
  .search button {
    display: flex;
  }
  .content:not([hidden]) {
    animation: fade-in 165ms ease-out;
  }
  .content {
    flex: 1;
    overflow: auto;
    min-height: 0;
  }
  .spinning :global(svg) {
    animation: spin 1s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  .sharing-note {
    background: var(--tn-sidebar);
    color: var(--tn-secondary);
    padding: 10px 14px;
    margin: 0 var(--gutter) 8px;
    font-size: 13px;
    border-radius: var(--tn-radius-control);
  }
  .banner {
    margin: 0 var(--gutter) 10px;
    padding: 10px 12px;
    border: 1px solid var(--danger-border);
    border-radius: 6px;
  }
  .toast {
    animation: fade-in 155ms ease-out;
    position: fixed;
    left: 50%;
    bottom: 22px;
    transform: translateX(-50%);
    padding: 10px 16px;
    border-radius: 6px;
    background: var(--raised);
    border: 1px solid var(--border-strong);
    box-shadow: var(--shadow);
    max-width: 68vw;
    overflow-wrap: anywhere;
    z-index: 60;
  }
</style>
