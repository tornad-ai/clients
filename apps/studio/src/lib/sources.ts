// Source ordering: the list shows priorities, moving swaps neighbours.

/** Sources renumbered after moving `name` one step, as `[name, priority]` pairs to save. */
export function moved(
  sources: readonly { name: string; priority: number }[],
  name: string,
  direction: 'up' | 'down',
): [string, number][] {
  const order = [...sources].sort(
    (a, b) => a.priority - b.priority || a.name.localeCompare(b.name),
  );
  const index = order.findIndex((s) => s.name === name);
  const target = direction === 'up' ? index - 1 : index + 1;
  if (index < 0 || target < 0 || target >= order.length) return [];
  const [item] = order.splice(index, 1);
  if (item) order.splice(target, 0, item);
  return order.map((s, i) => [s.name, (i + 1) * 10]);
}
