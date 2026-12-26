import type {
  Event,
  Installed,
  Manifest,
  ModelFile,
  SearchHit,
  Task,
  SourceView,
} from '../generated';

export const tasks: readonly Task[] = [
  'text-generation',
  'image',
  'video',
  'speech',
  'vision-language',
  'other',
];
const labels: Record<Task, string> = {
  'text-generation': 'Text generation',
  image: 'Image',
  video: 'Video',
  speech: 'Speech',
  'vision-language': 'Vision-language',
  other: 'Other',
};
export function taskLabel(task: Task | null | undefined): string {
  return task ? labels[task] : 'Unknown task';
}
export function formatBytes(bytes: number | null | undefined): string {
  if (bytes == null || !Number.isFinite(bytes) || bytes < 0) return 'Unknown';
  const units = ['B', 'KB', 'MB', 'GB', 'TB', 'PB'];
  const index =
    bytes === 0
      ? 0
      : Math.max(
          0,
          Math.min(Math.floor(Math.log10(bytes) / 3), units.length - 1),
        );
  return `${new Intl.NumberFormat('en', { maximumFractionDigits: index ? 1 : 0 }).format(bytes / 1000 ** index)} ${units[index]}`;
}
export function modelSize(manifest: Manifest): number {
  return filesSize(manifest.files);
}
/** The files of an installation, which can be a part of the model. */
export function installedFiles(model: Installed): ModelFile[] {
  if (!model.files) return model.manifest.files;
  const paths = new Set(model.files);
  return model.manifest.files.filter((file) => paths.has(file.path));
}
/** Such as "2 files", or "2 of 7 files" for a part of the model. */
export function fileCount(model: Installed): string {
  const all = model.manifest.files.length;
  const count = model.files ? `${model.files.length} of ${all}` : `${all}`;
  return `${count} ${all === 1 ? 'file' : 'files'}`;
}
export function filesSize(files: readonly ModelFile[]): number {
  return files.reduce((sum, file) => sum + file.size, 0);
}
export function modelName(name: string): { namespace: string; model: string } {
  const slash = name.indexOf('/');
  return slash < 0
    ? { namespace: '', model: name }
    : { namespace: name.slice(0, slash + 1), model: name.slice(slash + 1) };
}
export function progressPercent(
  bytes: number,
  total: number | null,
): number | undefined {
  if (
    total === null ||
    !Number.isFinite(total) ||
    total <= 0 ||
    !Number.isFinite(bytes)
  )
    return undefined;
  return Math.min(100, Math.max(0, (bytes / total) * 100));
}
export function availabilityLabel(copies: number | null): string {
  if (copies === null || !Number.isFinite(copies) || copies < 0)
    return 'Availability unknown';
  if (copies === 0) return 'No known seeders';
  return `${Math.floor(copies)} reported ${Math.floor(copies) === 1 ? 'seeder' : 'seeders'}`;
}
export function modelKey(model: SearchHit): string {
  return `${model.source}:${model.id}`;
}
/** Render actual client events without manufacturing speed, peers or completion. */
export function transferPresentation(event: Event): {
  name: string;
  status: string;
  bytes: number;
  total: number | null;
  complete: boolean;
} {
  switch (event.type) {
    case 'started':
      return {
        name: event.name,
        status: 'Starting',
        bytes: 0,
        total: event.size,
        complete: false,
      };
    case 'progress':
      return {
        name: event.name,
        status: `${formatBytes(event.bytes)} received`,
        bytes: event.bytes,
        total: null,
        complete: false,
      };
    case 'cached':
      return {
        name: event.name,
        status: 'Already available locally',
        bytes: 0,
        total: null,
        complete: true,
      };
    case 'finished':
      return {
        name: event.name,
        status: 'Transfer verified',
        bytes: 0,
        total: null,
        complete: true,
      };
    case 'warning':
      return {
        name: 'Warning',
        status: event.message,
        bytes: 0,
        total: null,
        complete: false,
      };
    case 'synced':
      return {
        name: event.source,
        status: `Catalog synced · sequence ${event.seq}`,
        bytes: 0,
        total: null,
        complete: true,
      };
    case 'published':
      return {
        name: event.name,
        status: event.created ? 'Published' : 'Already published',
        bytes: 0,
        total: null,
        complete: true,
      };
    case 'serving':
      return {
        name: event.id,
        status: 'Sharing',
        bytes: 0,
        total: null,
        complete: false,
      };
  }
}

/** Optional chunk observations supplied by an app adapter; null stays unknown. */
export function partAvailability(
  copies: number | null,
): 'unknown' | 'missing' | 'single' | 'replicated' {
  if (copies === null || !Number.isFinite(copies) || copies < 0)
    return 'unknown';
  if (copies === 0) return 'missing';
  return copies < 2 ? 'single' : 'replicated';
}
export function partsLabel(parts: readonly (number | null)[]): string {
  return parts
    .map((copies, index) => `Part ${index + 1}: ${availabilityLabel(copies)}`)
    .join('; ');
}
export function installedIds(
  models: readonly import('../generated').Installed[],
): ReadonlySet<string> {
  return new Set(models.map((model) => model.id));
}

export function namespace(name: string): string {
  return name.split('/')[0] ?? '';
}
export function formatCount(count: number | null | undefined): string {
  return count == null ? 'Unknown' : count.toLocaleString('en');
}
export function sourceStatus(source: SourceView): string {
  if (!source.enabled) return 'Disabled';
  return source.sequence === null
    ? 'Not synced yet'
    : `Saved catalog · sequence ${source.sequence}`;
}
