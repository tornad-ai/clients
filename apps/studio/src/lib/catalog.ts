// Categories are the catalog tasks; models without one go to Other.
import { modelSize, type SearchHit, type Task } from '@tornad/ui';

export type Category = Task | 'all';

/** What the main area shows. */
export type View =
  | { kind: 'catalog'; category: Category; source?: string }
  | { kind: 'library' }
  | { kind: 'transfers' }
  | { kind: 'settings' }
  | { kind: 'publish' }
  | { kind: 'sources' };

export const categories: { id: Category; label: string }[] = [
  { id: 'all', label: 'All models' },
  { id: 'text-generation', label: 'Text' },
  { id: 'image', label: 'Image' },
  { id: 'video', label: 'Video' },
  { id: 'speech', label: 'Speech' },
  { id: 'vision-language', label: 'Vision' },
  { id: 'other', label: 'Other' },
];

export const taskOf = (model: SearchHit): Task =>
  model.entry.metadata?.task ?? 'other';

export function counts(models: readonly SearchHit[]): Record<Category, number> {
  const result = Object.fromEntries(categories.map((c) => [c.id, 0])) as Record<
    Category,
    number
  >;
  for (const model of models) {
    result.all += 1;
    result[taskOf(model)] += 1;
  }
  return result;
}

export type SortField = 'name' | 'size' | 'seeders';
export type Order = { field: SortField; descending: boolean };
export const defaultOrder: Order = { field: 'name', descending: false };

export function nextOrder(current: Order, field: SortField): Order {
  return {
    field,
    descending:
      current.field === field ? !current.descending : field !== 'name',
  };
}

const collate = new Intl.Collator('en', { numeric: true, sensitivity: 'base' });

/** Prepare the expensive file sizes once per snapshot, outside the sort comparator. */
export function indexCatalog(models: readonly SearchHit[]) {
  return models.map((model) => {
    const { manifest, metadata } = model.entry;
    return {
      model,
      bytes: modelSize(manifest),
      text: [
        manifest.name,
        manifest.version,
        manifest.license,
        model.source,
        'tornad:' + model.id,
        ...(metadata?.tags ?? []),
        ...(metadata?.formats ?? []),
      ]
        .join(' ')
        .toLowerCase(),
    };
  });
}
export type Index = ReturnType<typeof indexCatalog>;

export function browse(
  index: Index,
  query: string,
  category: Category,
  order: Order,
  seeders: Record<string, number> | null,
) {
  const words = query.toLowerCase().trim().split(/\s+/).filter(Boolean);
  return index
    .filter(
      (row) =>
        (category === 'all' || taskOf(row.model) === category) &&
        words.every((part) => row.text.includes(part)),
    )
    .sort((a, b) => {
      const byName = () =>
        collate.compare(
          a.model.entry.manifest.name,
          b.model.entry.manifest.name,
        );
      const difference =
        order.field === 'size'
          ? a.bytes - b.bytes
          : order.field === 'seeders'
            ? (seeders?.[a.model.id] ?? 0) - (seeders?.[b.model.id] ?? 0)
            : byName();
      return (
        (order.descending ? -difference : difference) ||
        byName() ||
        a.model.id.localeCompare(b.model.id)
      );
    });
}
