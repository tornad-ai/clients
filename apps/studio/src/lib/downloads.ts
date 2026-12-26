// Download tracking. The daemon installs one model at a time in request order, and file
// events carry no model id, so events apply to the running download, the oldest one started.
// A stopped download keeps its row, so it can be resumed or its bytes deleted.
import type { Event, ModelFile } from '@tornad/ui';

export type Download = {
  id: string;
  name: string;
  official?: boolean;
  /** The files to get, which can be a part of the model. */
  files: { path: string; size: number }[];
  received: Record<string, number>;
  state: 'queued' | 'active' | 'stopping' | 'stopped';
  error: string | null;
  /** Bytes per second, smoothed. */
  speed: number;
  sampleBytes: number;
  sampleAt: number;
};

export function queued(
  id: string,
  name: string,
  files: readonly ModelFile[],
  now: number,
): Download {
  return {
    id,
    name,
    files: files.map((f) => ({ path: f.path, size: f.size })),
    received: {},
    state: 'queued',
    error: null,
    speed: 0,
    sampleBytes: 0,
    sampleAt: now,
  };
}

export const total = (d: Download) => d.files.reduce((s, f) => s + f.size, 0);
export const received = (d: Download) =>
  Object.values(d.received).reduce((s, b) => s + b, 0);
/** Fraction done, 0 to 1. */
export const fraction = (d: Download) =>
  total(d) > 0 ? Math.min(1, received(d) / total(d)) : 0;
/** Seconds left at the current speed, or null while unknown. */
export const eta = (d: Download) =>
  d.speed > 0 ? Math.max(0, (total(d) - received(d)) / d.speed) : null;

const running = (d: Download) => d.state === 'active' || d.state === 'stopping';

/** Make the oldest queued download active when none is running. */
export function activate(downloads: readonly Download[]): Download[] {
  if (downloads.some(running)) return [...downloads];
  const index = downloads.findIndex((d) => d.state === 'queued');
  return downloads.map((d, i) => (i === index ? { ...d, state: 'active' } : d));
}

/** Apply a client event to the active download. */
export function apply(
  downloads: readonly Download[],
  event: Event,
  now: number,
): Download[] {
  return downloads.map((d) => {
    if (!running(d) || !('name' in event)) return d;
    const file = d.files.find((f) => f.path === event.name);
    if (!file) return d;
    const bytes =
      event.type === 'started'
        ? 0
        : event.type === 'progress'
          ? Math.min(event.bytes, file.size)
          : event.type === 'finished' || event.type === 'cached'
            ? file.size
            : (d.received[file.path] ?? 0);
    const next = { ...d, received: { ...d.received, [file.path]: bytes } };
    const elapsed = now - d.sampleAt;
    if (elapsed < 250) return next;
    const instant = ((received(next) - d.sampleBytes) / elapsed) * 1000;
    return {
      ...next,
      speed: d.speed > 0 ? d.speed * 0.7 + instant * 0.3 : instant,
      sampleBytes: received(next),
      sampleAt: now,
    };
  });
}

/** Ask to stop: a running download winds down, a queued one stops at once. */
export function stop(downloads: readonly Download[], id: string): Download[] {
  return downloads.map((d) =>
    d.id !== id
      ? d
      : d.state === 'active'
        ? { ...d, state: 'stopping' }
        : d.state === 'queued'
          ? { ...d, state: 'stopped' }
          : d,
  );
}

/** The install call ended without a model: stopped on request, or failed with `error`. */
export function ended(
  downloads: readonly Download[],
  id: string,
  error: string,
): Download[] {
  return activate(
    downloads.map((d) =>
      d.id !== id
        ? d
        : {
            ...d,
            state: 'stopped',
            speed: 0,
            error:
              d.state === 'stopping' || d.state === 'stopped' ? null : error,
          },
    ),
  );
}

/** Queue a stopped download again; bytes already received count. */
export function resume(
  downloads: readonly Download[],
  id: string,
  now: number,
): Download[] {
  return activate(
    downloads.map((d) =>
      d.id === id && d.state === 'stopped'
        ? {
            ...d,
            state: 'queued',
            error: null,
            sampleBytes: received(d),
            sampleAt: now,
          }
        : d,
    ),
  );
}

const KEY = 'tornad-stopped';

/** Stopped downloads still hold bytes on disk, so their rows outlive a restart. */
export function saveStopped(downloads: readonly Download[], storage: Storage) {
  const stopped = downloads.filter((d) => d.state === 'stopped');
  try {
    storage.setItem(KEY, JSON.stringify(stopped));
  } catch {
    // Without storage the rows only last this session.
  }
}

/** Rows saved by {@link saveStopped}, every one stopped. Unreadable data gives none. */
export function loadStopped(storage: Storage): Download[] {
  try {
    const rows: unknown = JSON.parse(storage.getItem(KEY) ?? '[]');
    if (!Array.isArray(rows)) return [];
    return rows
      .filter(
        (d): d is Download =>
          typeof d?.id === 'string' && Array.isArray(d?.files),
      )
      .map((d) => ({ ...d, state: 'stopped', speed: 0 }));
  } catch {
    return [];
  }
}

/** Human duration such as "2 min" or "40 s". */
export function formatEta(seconds: number | null): string {
  if (seconds === null || !Number.isFinite(seconds)) return '';
  if (seconds < 60) return `${Math.ceil(seconds)} s`;
  if (seconds < 3600) return `${Math.ceil(seconds / 60)} min`;
  return `${(seconds / 3600).toFixed(1)} h`;
}
