<script lang="ts">
  import { formatBytes } from '@tornad/ui';
  import { total, received, type Download } from '../lib/downloads';
  import { PublisherGlyph as Glyph } from '@tornad/ui';
  import Transfer from './Transfer.svelte';
  import Icon from './Icon.svelte';
  let {
    downloads,
    onstop,
    onresume,
    ondiscard,
    ondiscover,
    onlibrary,
  }: {
    downloads: Download[];
    onstop: (d: Download) => void;
    onresume: (d: Download) => void;
    ondiscard: (d: Download) => void;
    ondiscover: () => void;
    onlibrary: () => void;
  } = $props();
</script>

<section class="page">
  {#if downloads.length}
    <div class="panel">
      <h2 class="panel-title">Downloads <small>{downloads.length}</small></h2>
      <ul>
        {#each downloads as d (d.id)}
          <li>
            <div>
              <Glyph name={d.name} size={32} /><strong>{d.name}</strong><span
                >{formatBytes(received(d))} / {formatBytes(total(d))}</span
              >
            </div>
            <Transfer download={d} {onstop} {onresume} {ondiscard} />
          </li>
        {/each}
      </ul>
    </div>
  {:else}
    <div class="panel empty">
      <Icon name="transfers" size="26" />
      <h2>No pending transfers</h2>
      <p>
        Downloads appear here while they run. Completed models go to your
        library.
      </p>
      <div>
        <button class="control primary" onclick={ondiscover}
          >Browse models</button
        ><button class="control" onclick={onlibrary}>Open library</button>
      </div>
    </div>
  {/if}
</section>

<style>
  li {
    padding: 16px;
  }
  li + li {
    border-top: 1px solid var(--divider);
  }
  li div {
    display: flex;
    align-items: center;
    gap: 9px;
    margin-bottom: 12px;
  }
  strong {
    overflow-wrap: anywhere;
    font-weight: 600;
  }
  span {
    margin-left: auto;
    font-size: 12px;
    color: var(--muted);
    white-space: nowrap;
  }
</style>
