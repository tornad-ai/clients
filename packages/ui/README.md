# @tornad/ui

Presentational Svelte 5 components for the tornad site and studio. Data comes through
props; callbacks express intents. There is no fetch, Tauri invoke, global store,
filesystem access, or automatic font download. The host application owns all effects.

## Develop

From the repository root, with Node 22 and pnpm 10.18.3:

```sh
pnpm install --frozen-lockfile
pnpm dev
pnpm lint
pnpm check
pnpm test
pnpm build
pnpm smoke
```

`pnpm check` runs strict TypeScript and svelte-check with warnings treated as errors.
`pnpm smoke` snapshots the current working sources into a disposable local Git commit
and installs `git+file://…#<sha>&path:packages/ui` into two independent consumers:
Vite and SvelteKit with adapter-node. Both use the exact peer floor, Svelte 5.46.4,
and import every public component plus the CSS/type exports. Each consumer passes
svelte-check and a production build; the SvelteKit server must also return populated
HTML before any client JavaScript executes. SvelteKit 2 supports this peer floor;
SvelteKit 3 requires a newer Svelte. The root `svelte-peer-floor` alias populates the
pnpm store so consumer installs run offline. Temporary repositories, consumers and
the loopback HTTP server are cleaned up, including on failure. No publish or push
takes place, and the working branch is never committed by the smoke test.

The gallery starts at `/`. Each component also has a dedicated route:
`/components/CatalogTable`, `/components/ModelRow`, `/components/ModelCard`,
`/components/DetailPane`, `/components/AvailabilityBar`, `/components/TaskFilter`,
`/components/InstalledRow`, `/components/SourceRow`, `/components/Switch`, `/components/ProgressBar`,
`/components/TransferRow`, `/components/NavItem`, `/components/EmptyState`.

## Consume

The package distributes `.svelte` and `.ts` sources via the `svelte` export condition.
It has no build or prepare hook. Pack with `pnpm --dir packages/ui pack` and install
the resulting tarball, or use a pnpm git dependency pinned to a reviewed tag with
`#path:packages/ui` (add the tag as a `#tag&path:packages/ui` git fragment;
see [pnpm package sources](https://pnpm.io/package-sources#install-from-a-git-repository-combining-different-parameters)).
The consuming application needs Svelte 5.46.4 or later and a Svelte-aware bundler.

```svelte
<script lang="ts">
  import { CatalogTable } from '@tornad/ui';
  import type { SearchHit } from '@tornad/ui/types';
  import '@tornad/ui/tokens.css';

  let { models, onselect, oninstall }: {
    models: SearchHit[];
    onselect: (model: SearchHit) => void;
    oninstall: (model: SearchHit) => void;
  } = $props();
</script>

<CatalogTable {models} {onselect} {oninstall} />
```

Import `tokens.css` once in the host application. The tokens reproduce direction C;
Inter and JetBrains Mono use system fallbacks unless the host supplies those fonts.
Custom properties may be overridden by the host. The brand gradient is for the logo
only. Namespace faint text is only used on white; selected rows use the darker muted
text. Controls have a minimum 44px target and explicit focus indicators. The catalog
scroll region is keyboard-focusable so columns remain accessible on narrow screens;
its targeted Svelte accessibility suppression documents this intentional behavior.

## Contracts and ownership

`src/generated` is owned by `tornad-client` and must not be edited or reformatted by
hand. The CLI JSON and components use these contracts. Regenerate/check with:

```sh
cargo run --locked -p tornad-client --features ts --example export_types
cargo run --locked -p tornad-client --features ts --example export_types -- --check
```

| Component | Data and intents |
|---|---|
| CatalogTable | `SearchHit[]`, selected `SearchHit`, `Installed[]`; `columns`, `onselect`, optional `oninstall` |
| ModelRow / ModelCard | `SearchHit`; selection and install intents |
| DetailPane | `ModelDetail`, optional `seeders` and `parts`; `oninstall`, optional `onfile(ModelFile)` |
| InstalledRow | `Installed`, `shared`, optional `status`; `ontoggleshare(model, shared)` |
| SourceRow | `SourceView`; `ontoggle`, `onmove` |
| TransferRow | the client's `Event` JSON union, optional known total; `oncancel` |
| TaskFilter | generated `Task` or null; `onselect` |
| AvailabilityBar | optional reported seeder count and per-part observations |
| Switch | controlled checked state; `ontoggle` (hosts can map it to `ontoggleshare`) |
| ProgressBar | byte count and nullable total; download/upload appearance |
| NavItem | destination, current page and optional count |
| EmptyState | description and optional recovery intent |

The transfer view consumes the same events as CLI JSON. The application may retain
a size from a `started` event and pass it as `total` with later progress events.
Unknown totals remain indeterminate. Cached/finished events end progress, while
warnings display their actual diagnostic. A provider hint is never treated as a
live seeder count. Availability is unknown until the host supplies observations;
these observations are display-only and are not possession proofs.

The gallery's model names and figures are sample data. Install, source, file,
cancellation and sharing callbacks only update preview state. The desktop app,
network discovery, statistics adapters and per-model sharing remain later milestones.

## Host-defined catalog columns

`CatalogTable` and `ModelRow` accept an ordered `columns` array. Built-ins are
`model`, `task`, `size`, `parameters` and `install`; the default is model/task/size/install.
Without `oninstall`, the install header and cells are omitted. Custom columns supply
a unique `id`, `label`, optional `align` (`start` or `end`), and a Svelte snippet
receiving the generated `SearchHit`. IDs must be unique across built-in and custom
columns. The host owns statistics and date formatting, so the shared catalog does
not require stats fields to be added to the protocol:

```svelte
{#snippet downloads(row: SearchHit)}
  {statistics[row.id]?.downloads ?? 'Unknown'}
{/snippet}
<CatalogTable
  {models}
  {onselect}
  columns={['model', 'parameters', { id: 'downloads', label: 'Downloads', align: 'end', cell: downloads }]}
/>
```

Seeders and Updated use the same snippet contract. `InstalledRow` derives size from
the generated installed manifest and displays the host's status string. Its sharing
switch is controlled by `shared`: emitting `ontoggleshare` does not alter that prop.
The gallery demonstrates this at `/library` and `/components/InstalledRow`.
