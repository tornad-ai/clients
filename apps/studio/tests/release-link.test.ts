import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { beforeEach, expect, test, vi } from 'vitest';
import type { SearchHit } from '@tornad/ui';
import App from '../src/App.svelte';
import { api, type Link } from '../src/lib/api';

vi.mock('../src/lib/api', () => ({
  api: {
    initialLink: vi.fn(),
    onLink: vi.fn(),
    onEvent: async () => () => {},
    onStatus: async () => () => {},
    status: async () => ({
      sharing: true,
      serving: null,
      error: null,
      problems: [],
    }),
    search: async () => [],
    installed: vi.fn(),
    sources: async () => [],
    seeders: async () => null,
    install: vi.fn(),
    release: vi.fn(),
    discussion: vi.fn(),
    addSource: vi.fn(),
  },
}));
function pending<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => {
    resolve = done;
  });
  return { resolve, promise };
}
let follow: (link: Link) => void;
const model = (id: string, name: string): SearchHit => ({
  id,
  source: 'coast',
  source_info: {
    name: null,
    homepage: null,
    ping_url: null,
    takedown_url: null,
  },
  publisher: null,
  entry: {
    manifest: {
      v: 1,
      name,
      version: 'v1',
      license: 'mit',
      description: 'A drawing model.',
      files: [{ path: 'image.gguf', hash: 'c'.repeat(64), size: 1024 }],
    },
    metadata: null,
    published: 1,
    providers: [],
  },
});
const first = model('a'.repeat(64), 'team/Sketch');
const second = model('b'.repeat(64), 'team/Paint');
const paths = first.entry.manifest.files.map((file) => file.path);
const link = (value: string): Link => ({ kind: 'model', value });
const installed = {
  id: first.id,
  manifest: first.entry.manifest,
  path: '/test/Sketch',
  managed: true,
};
const click = async (name: RegExp) =>
  fireEvent.click(await screen.findByRole('button', { name }));
beforeEach(() => {
  localStorage.clear();
  vi.resetAllMocks();
  vi.mocked(api.initialLink).mockResolvedValue(link(first.id));
  vi.mocked(api.onLink).mockImplementation(async (handle) => {
    follow = handle;
    return () => {};
  });
  vi.mocked(api.installed).mockResolvedValue([]);
  vi.mocked(api.release).mockResolvedValue(first);
  vi.mocked(api.discussion).mockResolvedValue();
});
test('a startup link previews the exact release and only downloads on confirmation', async () => {
  vi.mocked(api.install)
    .mockRejectedValueOnce('Offline')
    .mockResolvedValue(installed);
  render(App);
  expect(await screen.findByText('image.gguf')).toBeTruthy();
  expect(api.release).toHaveBeenCalledWith(first.id);
  expect(api.install).not.toHaveBeenCalled();
  expect(api.addSource).not.toHaveBeenCalled();
  await click(/Discussion/);
  expect(api.discussion).toHaveBeenCalledWith(first.id);
  await click(/^Download ·/);
  expect(api.install).toHaveBeenCalledWith('tornad:' + first.id, paths, true);
  await click(/^Resume team/);
  expect(api.install).toHaveBeenLastCalledWith(
    'tornad:' + first.id,
    paths,
    true,
  );
});
test('a running app ignores duplicate events, late startup links and late lookups', async () => {
  const startup = pending<Link>();
  const lookup = pending<SearchHit>();
  vi.mocked(api.initialLink).mockReturnValue(startup.promise);
  vi.mocked(api.release)
    .mockReturnValueOnce(lookup.promise)
    .mockResolvedValue(second);
  render(App);
  await waitFor(() => expect(api.initialLink).toHaveBeenCalled());
  follow(link(first.id));
  follow(link(first.id));
  expect(await screen.findByText(/Finding this version/)).toBeTruthy();
  follow(link(second.id));
  expect(await screen.findByRole('heading', { name: 'Paint' })).toBeTruthy();
  startup.resolve(link(first.id));
  lookup.resolve(first);
  await Promise.all([startup.promise, lookup.promise]);
  expect(api.release).toHaveBeenCalledTimes(2);
  expect(screen.getByRole('heading', { name: 'Paint' })).toBeTruthy();
  expect(api.install).not.toHaveBeenCalled();
});
test('a missing or mismatched release never falls back to another version', async () => {
  vi.mocked(api.release)
    .mockRejectedValueOnce('No signed release')
    .mockResolvedValueOnce(second);
  render(App);
  expect(await screen.findByText('No signed release')).toBeTruthy();
  await click(/Try again/);
  expect(await screen.findByText(/a different version/)).toBeTruthy();
  await click(/Back to Discover/);
  expect(screen.queryByText(/a different version/)).toBeNull();
  expect(api.install).not.toHaveBeenCalled();
});
test('an installed release only offers its existing local copy', async () => {
  vi.mocked(api.installed).mockResolvedValue([installed]);
  render(App);
  expect(
    await screen.findByRole('button', { name: 'Open folder' }),
  ).toBeTruthy();
  expect(screen.queryByRole('button', { name: /^Download ·/ })).toBeNull();
  expect(api.install).not.toHaveBeenCalled();
});
test('closing a pending release prevents a late result from replacing Discover', async () => {
  const request = pending<SearchHit>();
  vi.mocked(api.release).mockReturnValue(request.promise);
  render(App);
  await click(/Back to Discover/);
  request.resolve(first);
  await request.promise;
  expect(await screen.findByRole('heading', { name: 'Discover' })).toBeTruthy();
  expect(screen.queryByText('image.gguf')).toBeNull();
});
test('a stopped official transfer stays scoped after a restart', async () => {
  localStorage.setItem(
    'tornad-stopped',
    JSON.stringify([
      {
        id: first.id,
        name: first.entry.manifest.name,
        official: true,
        state: 'stopped',
        files: first.entry.manifest.files,
        received: {},
        speed: 0,
        error: null,
      },
    ]),
  );
  vi.mocked(api.install).mockResolvedValue(installed);
  render(App);
  await click(/Resume team/);
  expect(api.install).toHaveBeenCalledWith('tornad:' + first.id, paths, true);
});
