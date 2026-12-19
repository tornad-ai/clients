<script lang="ts">
  import type { SourceView } from '@tornad/ui';
  import Publisher from './Publisher.svelte';
  import { api, type Invitation } from '../lib/api';
  import Icon from './Icon.svelte';
  import { PublisherGlyph as Glyph } from '@tornad/ui';
  import logo from '../tornad.svg';
  let {
    invitation,
    onreview,
    onrefresh,
    sharing,
    sources,
    busy,
    ontoggle,
    onmove,
    onadd,
    onpublish,
  }: {
    invitation: Invitation | null;
    onreview: (i: Invitation | null) => void;
    onrefresh: () => Promise<void>;
    sharing: boolean;
    sources: readonly SourceView[];
    busy: boolean;
    ontoggle: (source: SourceView, enabled: boolean) => void;
    onmove: (source: SourceView, direction: 'up' | 'down') => void;
    onpublish?: () => void;
    onadd: (name: string, key: string) => void;
  } = $props();
  let name = $state('');
  let key = $state('');
  let link = $state('');
  let error = $state('');
  let selected = $state('');
  async function review() {
    error = '';
    try {
      onreview(await api.invitation(link.trim()));
    } catch (e) {
      error = String(e);
    }
  }
</script>

<section class="page">
  {#if invitation}
    <form
      class="review panel"
      onsubmit={(e) => {
        e.preventDefault();
        onadd(invitation.name, invitation.key);
      }}
    >
      <h2>Trust “{invitation.name}”?</h2>
      <p>
        Verify this key with the publisher. Anyone with the signing key can
        change this catalog.
      </p>
      <code>{invitation.key}</code>
      <div class="fields">
        <button class="control primary" disabled={busy} type="submit"
          >Trust and sync</button
        >
        <button class="control" type="button" onclick={() => onreview(null)}
          >Cancel</button
        >
      </div>
    </form>
  {:else if selected}
    {#key selected}
      <Publisher
        name={selected}
        {sharing}
        {onrefresh}
        onclose={() => (selected = '')}
      />
    {/key}
  {:else}
    <form
      class="fields"
      onsubmit={(e) => {
        e.preventDefault();
        void review();
      }}
    >
      <label class="key"
        >Source invitation<input
          bind:value={link}
          required
          placeholder="Paste a Tornad link"
        /></label
      >
      <button class="control primary" type="submit" disabled={busy}
        >Review key</button
      >
    </form>
    {#if error}<p role="alert">{error}</p>{/if}
    <div class="panel">
      <h2 class="panel-title">
        Catalog priority<small
          >Higher sources take precedence for matching names.</small
        >
      </h2>
      <ul>
        {#each sources as source, i (source.name)}
          <li>
            <div class="order">
              <button
                aria-label={'Move ' + source.name + ' up'}
                disabled={i === 0 || busy}
                onclick={() => onmove(source, 'up')}>↑</button
              >
              <button
                aria-label={'Move ' + source.name + ' down'}
                disabled={i === sources.length - 1 || busy}
                onclick={() => onmove(source, 'down')}>↓</button
              >
            </div>
            {#if source.name === 'tornad'}<img
                alt=""
                src={logo}
                width="20"
                height="20"
              />{:else}<Glyph name={source.name} />{/if}
            <div class="info">
              <strong>{source.name}</strong>
              <span
                >{source.enabled
                  ? source.sequence === null
                    ? 'Never updated'
                    : 'Catalog saved'
                  : 'Disabled'}</span
              >
              <details>
                <summary>Public key</summary><code>{source.public_key}</code>
              </details>
            </div>
            <button
              class="control"
              disabled={!source.enabled || busy}
              onclick={() => (selected = source.name)}
              ><Icon name="share" size="14" />View &amp; share</button
            >
            <button
              class="switch"
              disabled={busy}
              role="switch"
              aria-checked={source.enabled}
              aria-label={'Use ' + source.name}
              onclick={() => ontoggle(source, !source.enabled)}
            ></button>
          </li>
        {:else}<li>No sources added.</li>{/each}
      </ul>
    </div>
    {#if onpublish}
      <div>
        <button class="control" onclick={onpublish}
          ><Icon name="publish" size="15" />Publish a source</button
        >
      </div>
    {/if}
    <details>
      <summary>Add manually</summary>
      <form
        class="fields"
        onsubmit={(e) => {
          e.preventDefault();
          onadd(name.trim(), key.trim());
          name = '';
          key = '';
        }}
      >
        <label
          >Name<input
            bind:value={name}
            required
            pattern={'[a-z0-9_\\-]{1,64}'}
            placeholder="community"
          /></label
        >
        <label class="key"
          >Public key<input
            bind:value={key}
            required
            pattern={'[0-9a-f]{64}'}
            placeholder="64 hex characters"
          /></label
        >
        <button class="control" type="submit" disabled={busy}>Add</button>
      </form>
    </details>
  {/if}
</section>

<style>
  .page {
    display: grid;
    gap: 16px;
    overflow-wrap: anywhere;
    grid-template-columns: minmax(0, 1fr);
  }
  .fields {
    display: flex;
    align-items: end;
    gap: 8px;
  }
  .review {
    display: grid;
    gap: 12px;
    padding: 16px;
  }
  .review h2 {
    font-size: 15px;
  }
  .review code {
    color: var(--accent);
  }
  label {
    display: grid;
    gap: 6px;
    min-width: 0;
    font-size: 12px;
    color: var(--secondary);
    font-weight: 550;
  }
  label.key {
    flex: 1;
  }
  input {
    border: 1px solid var(--border-strong);
    border-radius: 5px;
    font-weight: 400;
    background: var(--surface);
    color: var(--text);
    min-width: 0;
    height: 32px;
    padding: 0 10px;
  }
  form button.control {
    min-height: 32px;
  }
  summary {
    cursor: pointer;
    color: var(--accent);
    font-weight: 550;
    font-size: 12px;
    width: fit-content;
  }
  details .fields {
    margin-top: 12px;
  }
  li {
    display: flex;
    gap: 15px;
    align-items: center;
    padding: 10px 14px;
  }
  li + li {
    border-top: 1px solid var(--divider);
  }
  li:nth-child(even) {
    background: var(--stripe);
  }
  .order {
    display: flex;
    gap: 3px;
    font-size: 14px;
  }
  .order button {
    width: 21px;
    height: 26px;
    border: 1px solid var(--border);
    border-radius: 4px;
  }
  .order button:hover:enabled {
    color: var(--accent);
    border-color: var(--accent);
  }
  .info {
    min-width: 0;
    flex: 1;
  }
  .info span {
    color: var(--muted);
    margin-left: 10px;
    font-size: 11.5px;
  }
  code {
    color: var(--muted);
  }
  li code {
    display: block;
    overflow-wrap: anywhere;
    font-size: 11px;
    margin-top: 2px;
  }
  :global([data-theme='dark']) img {
    filter: brightness(1.47) saturate(0.9);
  }
</style>
