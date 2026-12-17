// Command palette matching: names that start with the query first, then those containing it.
import type { SearchHit } from '@tornad/ui';

export type Command = { id: string; label: string; hint: string };

export function matchModels(
  models: readonly SearchHit[],
  query: string,
  limit = 8,
): SearchHit[] {
  const q = query.trim().toLowerCase();
  if (!q) return models.slice(0, limit);
  const scored: [number, SearchHit][] = [];
  for (const model of models) {
    const name = model.entry.manifest.name.toLowerCase();
    const short = name.slice(name.indexOf('/') + 1);
    const tags = (model.entry.metadata?.tags ?? []).join(' ');
    const rank = short.startsWith(q)
      ? 0
      : name.startsWith(q)
        ? 1
        : name.includes(q)
          ? 2
          : tags.includes(q)
            ? 3
            : -1;
    if (rank >= 0) scored.push([rank, model]);
  }
  scored.sort(
    (a, b) =>
      a[0] - b[0] ||
      a[1].entry.manifest.name.localeCompare(b[1].entry.manifest.name),
  );
  return scored.slice(0, limit).map(([, m]) => m);
}

export function matchCommands(
  commands: readonly Command[],
  query: string,
): Command[] {
  const q = query.trim().toLowerCase();
  return commands.filter((c) => !q || c.label.toLowerCase().includes(q));
}
