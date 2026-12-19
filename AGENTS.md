# Tornad clients

Read [CONTRIBUTING.md](CONTRIBUTING.md) before changes. Inspect the worktree
and preserve unrelated work. Keep English copy, focused changes, pure decisions
and tests for success, boundaries and failure. Do not add co-author trailers.

## Required before changing Studio or shared UI

1. Read [the Coast brand kit](packages/ui/src/brand/README.md) and its tokens.
   Reuse the exported components, semantic colors and local artwork. Do not
   introduce a separate client palette or redesign a single page in isolation.
2. Keep desktop dragging, keyboard controls, offline discovery, source identity,
   sharing, cancel and retry usable. The website can be offline.
3. Exercise light and dark modes at 860 × 560 and 1180 × 760. Test long names,
   slow transfers and an empty catalog. Run `pnpm check`, `pnpm lint`,
   `pnpm test`, `pnpm build` and `pnpm smoke` for package changes.
4. Update the brand contract alongside intentional changes. Web consumes
   the package by immutable Git revision. Document needed consumer updates.

Follow [the release procedure](docs/releases.md) for a requested release.
Never use private records in fixtures or publish local credentials.
