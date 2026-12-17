import type { Snippet } from 'svelte';
import type { SearchHit } from '../generated';

export type BuiltinColumn =
  'model' | 'task' | 'size' | 'parameters' | 'install';
export type CustomColumn = {
  /** Unique within the table. The host owns data and rendering for additional columns. */
  id: string;
  label: string;
  align?: 'start' | 'end';
  cell: Snippet<[SearchHit]>;
};
export type CatalogColumn = BuiltinColumn | CustomColumn;
export type ResolvedColumn = {
  id: string;
  label: string;
  align?: 'start' | 'end';
  field?: BuiltinColumn;
  cell?: Snippet<[SearchHit]>;
};
export const defaultColumns: readonly CatalogColumn[] = [
  'model',
  'task',
  'size',
  'install',
];
const builtins: Record<BuiltinColumn, ResolvedColumn> = {
  model: { id: 'model', label: 'Model', field: 'model' },
  task: { id: 'task', label: 'Task', field: 'task' },
  size: { id: 'size', label: 'Size', field: 'size', align: 'end' },
  parameters: {
    id: 'parameters',
    label: 'Params',
    field: 'parameters',
    align: 'end',
  },
  install: { id: 'install', label: 'Install', field: 'install', align: 'end' },
};
/** Headers and rows share this projection, so omitted actions never leave empty cells. */
export function resolveColumns(
  columns: readonly CatalogColumn[],
  canInstall: boolean,
): ResolvedColumn[] {
  return columns
    .filter((column) => column !== 'install' || canInstall)
    .map((column) => (typeof column === 'string' ? builtins[column] : column));
}
