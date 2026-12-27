import { describe, expect, it } from 'vitest';
import {
  availabilityLabel,
  fileCount,
  filesSize,
  installedFiles,
  sourceStatus,
  namespace,
  formatCount,
  formatBytes,
  modelKey,
  modelName,
  modelSize,
  progressPercent,
  taskLabel,
  transferPresentation,
} from '../src/lib/presentation';
import { filterModels, models, source } from '../demo/fixtures';
import type { Event } from '../src';
describe('pure presentation', () => {
  it.each([
    [0, '0 B'],
    [0.5, '1 B'],
    [1000, '1 KB'],
    [1_500_000_000, '1.5 GB'],
    [null, 'Unknown'],
    [-1, 'Unknown'],
    [NaN, 'Unknown'],
  ] as const)('formats %s bytes', (input, expected) =>
    expect(formatBytes(input)).toBe(expected),
  );
  it.each([
    [50, 100, 50],
    [200, 100, 100],
    [-1, 100, 0],
    [1, 0, undefined],
    [1, null, undefined],
    [NaN, 100, undefined],
  ] as const)('bounds progress %s / %s', (bytes, total, expected) =>
    expect(progressPercent(bytes, total)).toBe(expected),
  );
  it('counts the installed files, not those of the whole model', () => {
    const { manifest } = models[1]!.entry;
    const file = { path: 'a.gguf', hash: 'a'.repeat(64), size: 5 };
    const model = {
      id: models[1]!.id,
      manifest: { ...manifest, files: [file, { ...file, path: 'b', size: 7 }] },
      path: '/models/a',
      managed: true,
    };
    expect(fileCount(model)).toBe('2 files');
    expect(filesSize(installedFiles(model))).toBe(12);
    const part = { ...model, files: ['a.gguf'] };
    expect(fileCount(part)).toBe('1 of 2 files');
    expect(installedFiles(part)).toEqual([file]);
    const small = { ...model, manifest: { ...manifest, files: [file] } };
    expect(fileCount(small)).toBe('1 file');
  });
  it('does not confuse unknown availability with zero', () => {
    expect(availabilityLabel(null)).not.toBe(availabilityLabel(0));
  });
  it('labels the closed task enum and missing metadata', () => {
    expect(taskLabel('vision-language')).toBe('Vision-language');
    expect(taskLabel(null)).toBe('Unknown task');
  });
  it('separates display names without changing case', () => {
    expect(modelName('Qwen/Image')).toEqual({
      namespace: 'Qwen/',
      model: 'Image',
    });
  });
  it('sums every shard and keeps source-scoped selection keys', () => {
    const m = models[0]!;
    expect(modelSize(m.entry.manifest)).toBe(20000002048);
    expect(modelKey(m)).not.toBe(modelKey({ ...m, source: 'other' }));
  });
  it.each([
    [{ type: 'started', name: 'a', size: 10 }, false, 'Starting'],
    [{ type: 'progress', name: 'a', bytes: 5 }, false, '5 B received'],
    [{ type: 'cached', name: 'a' }, true, 'Already available locally'],
    [{ type: 'finished', name: 'a' }, true, 'Transfer verified'],
    [{ type: 'warning', message: 'Failed' }, false, 'Failed'],
    [
      { type: 'synced', source: 'demo', seq: 2 },
      true,
      'Catalog synced · sequence 2',
    ],
    [{ type: 'serving', id: 'a', address: '{}' }, false, 'Sharing'],
  ] satisfies [Event, boolean, string][])(
    'renders client event %j',
    (event, complete, status) => {
      expect(transferPresentation(event)).toMatchObject({ complete, status });
    },
  );
  it('keeps demo filtering outside components', () => {
    expect(filterModels(models, 'UNCENSORED', 'text-generation')).toHaveLength(
      2,
    );
    expect(filterModels(models, 'uncensored', 'image')).toHaveLength(0);
  });
});

describe('source status', () => {
  it.each([
    [false, 42, 'Disabled'],
    [false, null, 'Disabled'],
    [true, null, 'Not synced yet'],
    [true, 0, 'Saved catalog · sequence 0'],
    [true, 42, 'Saved catalog · sequence 42'],
  ] as const)(
    'renders enabled=%s sequence=%s',
    (enabled, sequence, expected) => {
      expect(sourceStatus({ ...source, enabled, sequence })).toBe(expected);
    },
  );
});
describe('metadata display', () => {
  it('extracts the publisher namespace', () =>
    expect(namespace('Qwen/Image')).toBe('Qwen'));
  it.each([
    [null, 'Unknown'],
    [undefined, 'Unknown'],
    [0, '0'],
    [9_007_199_254_740_991, '9,007,199,254,740,991'],
  ] as const)('formats count %s', (count, expected) =>
    expect(formatCount(count)).toBe(expected),
  );
});
