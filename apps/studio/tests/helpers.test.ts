import { describe, expect, it } from 'vitest';
import type { Manifest, SearchHit, Task } from '@tornad/ui';
import {
  activate,
  apply,
  ended,
  eta,
  loadStopped,
  fraction,
  formatEta,
  queued,
  resume,
  saveStopped,
  stop,
} from '../src/lib/downloads';
import {
  browse,
  indexCatalog,
  defaultOrder,
  nextOrder,
  counts,
} from '../src/lib/catalog';
import { matchModels } from '../src/lib/palette';
import { moved } from '../src/lib/sources';
import { sharingLabel } from '../src/lib/sharing';

const manifest = (name: string): Manifest => ({
  v: 1,
  name,
  version: '1',
  license: 'mit',
  description: '',
  files: [
    { path: 'a.safetensors', size: 300, hash: '0'.repeat(64) },
    { path: 'README.md', size: 100, hash: '1'.repeat(64) },
  ],
  upstream: null,
});
const hit = (name: string, task: Task | null): SearchHit =>
  ({
    source: 'nas',
    id: name,
    entry: {
      manifest: manifest(name),
      providers: [],
      metadata:
        task === null
          ? null
          : {
              task,
              tags: ['lora'],
              parameters: null,
              formats: [],
              min_memory_bytes: null,
              readme_path: null,
            },
      published: 1,
    },
    publisher: null,
    source_info: {},
  }) as unknown as SearchHit;

describe('downloads', () => {
  it('applies file events to the active download only, then reports speed', () => {
    let list = activate([
      queued('a', manifest('A/a'), 0),
      queued('b', manifest('B/b'), 0),
    ]);
    expect(list.map((d) => d.state)).toEqual(['active', 'queued']);
    list = apply(
      list,
      { type: 'started', name: 'a.safetensors', size: 300 },
      100,
    );
    list = apply(
      list,
      { type: 'progress', name: 'a.safetensors', bytes: 200 },
      1000,
    );
    list = apply(list, { type: 'cached', name: 'README.md' }, 1100);
    expect(fraction(list[0]!)).toBeCloseTo(0.75);
    expect(list[0]!.speed).toBeGreaterThan(0);
    expect(eta(list[0]!)).toBeGreaterThan(0);
    expect(fraction(list[1]!)).toBe(0);
    expect(activate(list.slice(1))[0]!.state).toBe('active');
  });
  it('stops, keeps the row with its bytes, and resumes after the others', () => {
    let list = activate([
      queued('a', manifest('A/a'), 0),
      queued('b', manifest('B/b'), 0),
      queued('c', manifest('C/c'), 0),
    ]);
    list = apply(
      list,
      { type: 'progress', name: 'a.safetensors', bytes: 150 },
      10,
    );
    list = stop(stop(list, 'a'), 'c');
    expect(list.map((d) => d.state)).toEqual(['stopping', 'queued', 'stopped']);
    // Events still arriving while it winds down count, and b waits for it.
    list = apply(
      list,
      { type: 'progress', name: 'a.safetensors', bytes: 200 },
      20,
    );
    expect(fraction(list[0]!)).toBeCloseTo(0.5);
    list = ended(list, 'a', 'stopped; get the model again to resume');
    expect(list.map((d) => d.state)).toEqual(['stopped', 'active', 'stopped']);
    expect(list[0]!.error).toBeNull();
    list = resume(list, 'a', 30);
    expect(list[0]!.state).toBe('queued');
    expect(fraction(list[0]!)).toBeCloseTo(0.5);
  });
  it('keeps the error of a download that failed on its own', () => {
    const list = ended(
      activate([queued('a', manifest('A/a'), 0)]),
      'a',
      'not enough disk space',
    );
    expect(list[0]!.state).toBe('stopped');
    expect(list[0]!.error).toBe('not enough disk space');
  });
  it('keeps stopped rows across a restart, and only those', () => {
    const items = new Map<string, string>();
    const storage = {
      getItem: (k: string) => items.get(k) ?? null,
      setItem: (k: string, v: string) => void items.set(k, v),
    } as Storage;
    let list = activate([
      queued('a', manifest('A/a'), 0),
      queued('b', manifest('B/b'), 0),
    ]);
    list = stop(list, 'b');
    saveStopped(list, storage);
    expect(loadStopped(storage).map((d) => [d.id, d.state])).toEqual([
      ['b', 'stopped'],
    ]);
    items.set('tornad-stopped', '{not json');
    expect(loadStopped(storage)).toEqual([]);
  });
  it('formats the time left', () => {
    expect(formatEta(null)).toBe('');
    expect(formatEta(12.2)).toBe('13 s');
    expect(formatEta(600)).toBe('10 min');
  });
});

describe('catalog', () => {
  const models = [
    hit('A/image-one', 'image'),
    hit('B/chat', 'text-generation'),
    hit('C/odd', null),
  ];
  it('puts models without a task in Other and counts every category', () => {
    const tally = counts(models);
    expect(tally.all).toBe(3);
    expect(tally.image).toBe(1);
    expect(tally.other).toBe(1);
    expect(
      browse(
        indexCatalog(models),
        '',
        'text-generation',
        defaultOrder,
        null,
      ).map((r) => r.model.id),
    ).toEqual(['B/chat']);
  });
  it('ranks names that start with the query first', () => {
    expect(matchModels(models, 'chat').map((m) => m.id)).toEqual(['B/chat']);
    // Names rank first; B/chat matches 'o' only through its 'lora' tag.
    expect(matchModels(models, 'o').map((m) => m.id)).toEqual([
      'C/odd',
      'A/image-one',
      'B/chat',
    ]);
    expect(matchModels(models, 'lora')).toHaveLength(2);
  });
});

describe('moved', () => {
  const sources = [
    { name: 'b', priority: 100 },
    { name: 'a', priority: 100 },
    { name: 'c', priority: 5 },
  ];
  it('swaps a source with its neighbour and renumbers the list', () => {
    expect(moved(sources, 'b', 'up')).toEqual([
      ['c', 10],
      ['b', 20],
      ['a', 30],
    ]);
  });
  it('does nothing at either end', () => {
    expect(moved(sources, 'c', 'up')).toEqual([]);
    expect(moved(sources, 'b', 'down')).toEqual([]);
  });
});

describe('catalog board', () => {
  const small = hit('first/Orion-2', 'image');
  const large = hit('second/Orion-10', 'text-generation');
  large.entry.manifest.files[0]!.size = 600;
  const index = indexCatalog([large, small]);
  const names = (rows: typeof index) => rows.map((r) => r.model.id);
  it('matches across fields and combines terms with the selected task', () => {
    expect(
      names(browse(index, ' LORA  FIRST ', 'image', defaultOrder, null)),
    ).toEqual([small.id]);
    expect(
      browse(index, 'first', 'text-generation', defaultOrder, null),
    ).toEqual([]);
    expect(browse([], '', 'all', defaultOrder, null)).toEqual([]);
  });
  it('sorts numerically, reverses a column and keeps its input untouched', () => {
    const size = nextOrder(defaultOrder, 'size');
    expect(names(browse(index, '', 'all', size, null))).toEqual([
      large.id,
      small.id,
    ]);
    expect(
      names(browse(index, '', 'all', nextOrder(size, 'size'), null)),
    ).toEqual([small.id, large.id]);
    expect(
      names(
        browse(index, '', 'all', nextOrder(size, 'seeders'), { [small.id]: 2 }),
      ),
    ).toEqual([small.id, large.id]);
    expect(names(index)).toEqual([large.id, small.id]);
  });
});

describe('sharing label', () => {
  const on = {
    sharing: true,
    serving: 'key',
    error: null,
    local_only: false,
    problems: [],
  };
  it('tells a pause from a stop', () => {
    const off = { ...on, sharing: false, serving: null };
    expect(sharingLabel(off, false)).toBe('Paused');
    const stopped = { ...off, problems: ['Sharing stopped: disk full'] };
    expect(sharingLabel(stopped, false)).toBe('Stopped');
  });
  it('keeps sharing visible when a model was left out', () => {
    const partial = { ...on, problems: ['Not shared: team/A is damaged'] };
    expect(sharingLabel(partial, true)).toBe('Sharing');
  });
  it('explains the wait before sharing', () => {
    const starting = { ...on, serving: null };
    expect(sharingLabel(starting, true)).toBe('Waiting');
    expect(sharingLabel(starting, false)).toBe('Connecting…');
    expect(sharingLabel({ ...starting, error: 'locked' }, false)).toBe(
      'Unavailable',
    );
  });
});
