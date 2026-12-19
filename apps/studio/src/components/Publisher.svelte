<script lang="ts">
  import { onMount } from 'svelte';
  import { api, type Repository } from '../lib/api';
  let {
    name,
    onrefresh,
    sharing,
    onclose,
    start = false,
  }: {
    name: string;
    start?: boolean;
    onrefresh: () => Promise<void>;
    sharing: boolean;
    onclose: () => void;
  } = $props();
  let alias = $state('');
  let license = $state('');
  let repo = $state<Repository | null>(null);
  let message = $state('');
  let problem = $state('');
  let code = $state('');
  let busy = $state(false);
  let creating = $state(false);
  let confirm = $state('');
  async function run(task: () => Promise<void>) {
    if (busy) return;
    problem = '';
    message = '';
    busy = true;
    try {
      await task();
    } catch (e) {
      problem = String(e);
    } finally {
      busy = false;
      code = '';
    }
  }
  onMount(() => {
    const stop = api.onVerification((value) => (code = value));
    alias = name;
    creating = start;
    if (name)
      void run(async () => {
        repo = await api.repository(name);
      });
    return () => {
      void stop.then((f) => f());
    };
  });
  function publish() {
    void run(async () => {
      const result = await api.publish(alias, license.trim());
      if (!result) return;
      repo = result;
      creating = false;
      message =
        'Catalog signed. Back up the signing key in your Tornad config folder under publishers/' +
        alias +
        '.key.';
      await onrefresh();
    });
  }
  function submit(id: string) {
    void run(async () => {
      const result = await api.submit(alias, id);
      message = result.created
        ? 'Submitted. The direct link is public. Review progress in My releases.'
        : 'Already submitted.';
      confirm = '';
    });
  }
</script>

<section class="panel">
  <h2 class="panel-title">
    {repo?.invitation.name ?? (start ? 'Publish a source' : 'Open source')}
    <button class="close" disabled={busy} onclick={onclose}>Close</button>
  </h2>
  {#if repo}
    <div class="block">
      <div class="line">
        <strong>Public key</strong>
        <button
          class="control"
          disabled={busy}
          onclick={() =>
            run(async () => {
              await navigator.clipboard.writeText(
                repo!.invitation.preview ?? repo!.invitation.url,
              );
              message = 'Invitation copied.';
            })}>Copy link</button
        >
        <button
          class="control"
          disabled={busy}
          onclick={() =>
            run(async () => {
              await navigator.clipboard.writeText(repo!.invitation.uri);
              message = 'Native link copied.';
            })}>Copy tornad://</button
        >
      </div>
      <code>{repo.invitation.key}</code>
      {#if repo.managed}
        <div class="line">
          <button
            class="control"
            disabled={busy}
            onclick={() => {
              confirm = '';
              creating = !creating;
            }}>{creating ? 'Cancel update' : 'Update catalog'}</button
          >
          {#if !repo.account}
            <button
              class="control"
              disabled={busy}
              onclick={() =>
                run(async () => {
                  const account = await api.connect();
                  if (repo) repo = { ...repo, account };
                })}>Connect beta.tornad.ai</button
            >
          {:else}<span>Connected as {repo.account}</span>{/if}
        </div>
        {#if !sharing}<p>
            Sharing is off. Start sharing to keep the catalog available.
          </p>{/if}
        {#if code}<p role="status">
            Approve {code} at beta.tornad.ai/device. Check the code before confirming.
          </p>{/if}
      {/if}
    </div>
  {/if}
  {#if creating}
    <form
      class="block"
      onsubmit={(e) => {
        e.preventDefault();
        publish();
      }}
    >
      <div class="line">
        <label
          >Source name<input
            bind:value={alias}
            required
            disabled={!!repo || busy}
            pattern={'[a-z0-9_][a-z0-9_\\-]{0,63}'}
            placeholder="studio"
          /></label
        >
        <label
          >Default license<input
            bind:value={license}
            disabled={busy}
            placeholder="From each README"
          /></label
        >
      </div>
      {#if !repo}<p>
          Use your username or organization name if you plan to submit releases
          to Tornad.
        </p>{/if}
      <div class="instructions">
        <strong>Choose a folder with one subfolder per model.</strong>
        <p>
          Include a README with a license in each subfolder or set the default
          above. Keep private files and keys outside this folder.
        </p>
        <p>
          Publishing replaces the whole catalog. You’ll confirm the folder
          before signing.
        </p>
      </div>
      <div>
        <button class="control primary" disabled={busy} type="submit"
          >Choose folder…</button
        >
      </div>
    </form>
  {/if}
  {#if busy && !code}<p class="notice" role="status">Working…</p>{/if}
  {#if message}<p class="notice" role="status">{message}</p>{/if}
  {#if problem}<p class="notice" role="alert">{problem}</p>{/if}
  {#if repo && !creating}
    {#each repo.releases as release (release.id)}
      <div class="line row">
        <strong>{release.name}</strong><code>{release.version}</code>
        {#if repo.managed && repo.account}
          <button
            class="control"
            disabled={busy}
            onclick={() => (confirm = release.id)}>Submit to Tornad</button
          >
        {/if}
      </div>
      {#if confirm === release.id}
        <div class="block">
          <p>
            Send this manifest and provider IDs to beta.tornad.ai? The direct
            link becomes public immediately. Listing requires approval.
          </p>
          <div class="line">
            <button
              class="control primary"
              disabled={busy}
              onclick={() => submit(release.id)}>Confirm submission</button
            >
            <button
              class="control"
              disabled={busy}
              onclick={() => (confirm = '')}>Cancel</button
            >
          </div>
        </div>
      {/if}
    {:else}<p class="notice">Sync this source to see its models.</p>{/each}
  {/if}
</section>

<style>
  section {
    overflow-wrap: anywhere;
  }
  .close {
    font-weight: 500;
    margin-left: auto;
  }
  .close:hover {
    color: var(--accent);
  }
  .block {
    display: grid;
    gap: 12px;
    padding: 16px;
  }
  .line {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }
  .line strong {
    flex: 1;
  }
  .row,
  .notice {
    padding: 10px 16px;
    border-top: 1px solid var(--divider);
  }
  .row:nth-child(odd) {
    background: var(--stripe);
  }
  .instructions {
    padding: 14px;
    background: var(--stripe);
    border: 1px solid var(--divider);
    border-radius: 5px;
  }
  .instructions p {
    margin-top: 5px;
  }
  code,
  p:not([role='alert']),
  span,
  label {
    color: var(--muted);
    font-size: 12px;
  }
  p[role='status'] {
    color: var(--accent);
  }
  label {
    display: grid;
    gap: 7px;
    flex: 1;
    font-weight: 550;
    color: var(--secondary);
  }
  input {
    height: 32px;
    border: 1px solid var(--border-strong);
    color: var(--text);
    background: var(--surface);
    padding: 0 10px;
    border-radius: 5px;
    font-weight: 400;
  }
</style>
