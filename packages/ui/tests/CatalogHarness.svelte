<script lang="ts">
  import { CatalogTable } from '../src';
  import type { SearchHit } from '../src';
  let { model }: { model: SearchHit } = $props();
  const statistics = { downloads: 123, seeders: 7, updated: '2026-10-28' };
</script>

{#snippet downloads(row: SearchHit)}<span
    aria-label={`Downloads for ${row.entry.manifest.name}`}
    >{statistics.downloads} downloads</span
  >{/snippet}
{#snippet seeders(row: SearchHit)}<span
    aria-label={`Seeders for ${row.entry.manifest.name}`}
    >{statistics.seeders} seeders</span
  >{/snippet}
{#snippet updated(row: SearchHit)}<time
    aria-label={`Updated ${row.entry.manifest.name}`}
    datetime={statistics.updated}>{statistics.updated}</time
  >{/snippet}
<CatalogTable
  models={[model]}
  columns={[
    'model',
    { id: 'downloads', label: 'Downloads', cell: downloads, align: 'end' },
    { id: 'seeders', label: 'Seeders', cell: seeders },
    { id: 'updated', label: 'Updated', cell: updated },
  ]}
  onselect={() => {}}
/>
