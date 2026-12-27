import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { beforeEach, expect, test, vi } from 'vitest';
import type { Installed, SearchHit } from '@tornad/ui';
import capability from '../src-tauri/capabilities/default.json';
import config from '../src-tauri/tauri.conf.json';
import App from '../src/App.svelte';
import Library from '../src/components/Library.svelte';
import Sidebar from '../src/components/Sidebar.svelte';
import { api } from '../src/lib/api';

vi.mock('../src/lib/api', () => ({
  api: {
    initialLink: async () => null,
    onLink: async () => () => {},
    onEvent: async () => () => {},
    onStatus: async () => () => {},
    onVerification: async () => () => {},
    status: vi.fn(async () => ({
      sharing: true,
      serving: null,
      error: null,
      local_only: true,
      problems: [],
    })),
    search: vi.fn(),
    installed: vi.fn(),
    sources: async () =>
      ['first', 'second'].map((name, i) => ({
        name,
        info: {},
        enabled: true,
        priority: i,
        sequence: 1,
      })),
    seeders: async () => null,
    install: vi.fn(),
    remove: vi.fn(),
    discard: vi.fn(),
    cancel: vi.fn(),
    info: vi.fn(),
    openFolder: vi.fn(),
    setModelSharing: vi.fn(),
  },
}));

const hit = (source: string, id: string, name = 'team/Sketch'): SearchHit => ({
  source,
  id,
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
      version: '1',
      license: 'mit',
      description: '',
      files: [{ path: 'sample.json', hash: 'a'.repeat(64), size: 30 }],
    },
    metadata: null,
    providers: [],
    published: 1,
  },
});
const first = hit('first', '1'.repeat(64));
const second = hit('second', '2'.repeat(64));
const installation: Installed = {
  id: second.id,
  manifest: second.entry.manifest,
  path: '/test/Sketch',
  managed: true,
};
const button = (name: string | RegExp) => screen.findByRole('button', { name });
const click = async (name: string | RegExp) =>
  fireEvent.click(await button(name));

beforeEach(() => {
  localStorage.clear();
  vi.resetAllMocks();
  vi.mocked(api.installed).mockResolvedValue([]);
  vi.mocked(api.search).mockImplementation(async (_query, source) =>
    source === 'second' ? [second] : [first],
  );
});

test('scoped Get pins the selected version even when the name is shadowed', async () => {
  vi.mocked(api.install).mockResolvedValue(installation);
  render(App);
  await click('second');
  expect(await screen.findByRole('heading', { name: 'second' })).toBeTruthy();
  await waitFor(() => expect(api.search).toHaveBeenCalledWith('', 'second'));
  await click('Get team/Sketch');
  expect(api.install).toHaveBeenCalledWith(
    'tornad:' + second.id,
    ['sample.json'],
    false,
  );
});

test('model details hide legacy mirror boilerplate without editing the signed manifest', async () => {
  const model = hit('first', first.id);
  const manifest = model.entry.manifest;
  const text = 'Mirror of team/Sketch from Example';
  manifest.description = text;
  manifest.upstream = { repo: manifest.name, revision: manifest.version };
  vi.mocked(api.search).mockResolvedValue([model]);
  render(App);
  await click(/^Sketch team/);
  expect(await screen.findByText('sample.json')).toBeTruthy();
  expect(screen.queryByText(text)).toBeNull();
  expect(manifest.description).toBe(text);
});

test('a late source lookup cannot replace the next catalog', async () => {
  let finish!: (value: SearchHit[]) => void;
  const pending = new Promise<SearchHit[]>((resolve) => (finish = resolve));
  vi.mocked(api.search).mockImplementation(async (_q, source) =>
    source === 'second' ? pending : [first],
  );
  render(App);
  await click('second');
  await click('first');
  expect(await button(/^Sketch team/)).toBeTruthy();
  finish([hit('second', second.id, 'team/Stale')]);
  await pending;
  await waitFor(() =>
    expect(screen.getByRole('heading', { name: 'first' })).toBeTruthy(),
  );
  expect(screen.queryByRole('button', { name: /^Stale team/ })).toBeNull();
});

test('a filter miss is distinct from an empty source and can be cleared', async () => {
  render(App);
  await button('Get team/Sketch');
  await fireEvent.input(
    screen.getByRole('textbox', { name: 'Search models' }),
    { target: { value: 'no match' } },
  );
  expect(await screen.findByText('No matching models')).toBeTruthy();
  await click('Clear filters');
  await click(/^Sketch team/);
  await click('Back to Discover');
  expect(await button('Get team/Sketch')).toBeTruthy();
});

test('failed transfers are resumable across navigation without starting twice', async () => {
  vi.mocked(api.install)
    .mockRejectedValueOnce('Publisher offline')
    .mockResolvedValueOnce(installation);
  render(App);
  await click('Get team/Sketch');
  await click(/^Transfers/);
  await click('Resume team/Sketch');
  expect(api.install).toHaveBeenCalledTimes(2);
  expect(await screen.findByText('No pending transfers')).toBeTruthy();
});

test('an installed model outside the catalog opens by ID and removal needs confirmation', async () => {
  vi.mocked(api.installed).mockResolvedValue([installation]);
  vi.mocked(api.info).mockResolvedValue(second);
  vi.mocked(api.openFolder).mockResolvedValue();
  render(App);
  await click('Library 1');
  await click('Open folder');
  expect(api.openFolder).toHaveBeenCalledWith(second.id);
  await click('Remove team/Sketch');
  await click('Cancel');
  expect(api.remove).not.toHaveBeenCalled();
  await click(/^team\/Sketch/);
  expect(api.info).toHaveBeenCalledWith('tornad:' + second.id);
  expect(await screen.findByText('sample.json')).toBeTruthy();
});

/** A model with two builds of the same weights. */
function builds() {
  const model = hit('first', first.id);
  model.entry.manifest.files = [
    { path: 'README.md', hash: 'a'.repeat(64), size: 1000 },
    { path: 'Q4.gguf', hash: 'b'.repeat(64), size: 4e9 },
    { path: 'Q6.gguf', hash: 'c'.repeat(64), size: 6e9 },
  ];
  const part: Installed = {
    ...installation,
    id: model.id,
    manifest: model.entry.manifest,
    files: ['README.md', 'Q4.gguf'],
  };
  vi.mocked(api.search).mockResolvedValue([model]);
  return { model, part };
}
const box = (name: string) =>
  screen.findByRole<HTMLInputElement>('checkbox', { name });

test('only the selected files are downloaded, and the others can follow', async () => {
  const { model, part } = builds();
  let complete!: (result: Installed) => void;
  vi.mocked(api.install).mockReturnValue(
    new Promise((resolve) => (complete = resolve)),
  );
  render(App);
  await click(/^Sketch team/);
  await button('Download · 10 GB');
  await fireEvent.click(await box('Select all files'));
  expect((await button('Select a file')).hasAttribute('disabled')).toBe(true);
  await fireEvent.click(await box('README.md'));
  await button('Download 1 file · 1 KB');
  await fireEvent.click(await box('Q4.gguf'));
  expect((await box('Select all files')).indeterminate).toBe(true);
  await click('Download 2 files · 4 GB');
  expect(api.install).toHaveBeenCalledWith(
    'tornad:' + model.id,
    ['README.md', 'Q4.gguf'],
    false,
  );
  // The choice of a running download cannot change.
  expect((await box('Q6.gguf')).disabled).toBe(true);

  vi.mocked(api.installed).mockResolvedValue([part]);
  complete(part);
  expect(await screen.findByText('2 of 3 files')).toBeTruthy();
  expect(
    screen.queryByRole('button', { name: /^(Add \d|Download ·)/ }),
  ).toBeNull();
  const there = await box('Q4.gguf');
  expect([there.checked, there.disabled]).toEqual([true, true]);
  await fireEvent.click(await box('Q6.gguf'));
  await click('Add 1 file · 6 GB');
  expect(api.install).toHaveBeenLastCalledWith(
    'tornad:' + model.id,
    ['Q6.gguf'],
    false,
  );
});

test('deleting a stopped addition keeps the installed files', async () => {
  const { model, part } = builds();
  vi.mocked(api.installed).mockResolvedValue([part]);
  vi.mocked(api.install).mockRejectedValue('Publisher offline');
  vi.mocked(api.discard).mockResolvedValue({ models: [], freed: 10 });
  render(App);
  await click(/^Partial/);
  await fireEvent.click(await box('Q6.gguf'));
  await click(/^Add 1 file/);
  await click('Delete the downloaded part of team/Sketch');
  expect(api.discard).toHaveBeenCalledWith(model.id);
  expect(api.remove).not.toHaveBeenCalled();
  expect(await button('Open folder')).toBeTruthy();
});

test('removing a model stops its addition first', async () => {
  const { model, part } = builds();
  vi.mocked(api.installed).mockResolvedValue([part]);
  let end!: (reason: string) => void;
  vi.mocked(api.install).mockReturnValue(
    new Promise((_, reject) => (end = reject)),
  );
  vi.mocked(api.cancel).mockImplementation(async () => {
    end('stopped; get the model again to resume');
  });
  vi.mocked(api.remove).mockImplementation(async () => {
    vi.mocked(api.installed).mockResolvedValue([]);
    return { models: [], freed: 4e9 };
  });
  render(App);
  await click(/^Partial/);
  await fireEvent.click(await box('Q6.gguf'));
  await click(/^Add 1 file/);
  await click('Remove from library');
  await click('Confirm removal');
  await button('Download · 10 GB');
  expect(api.cancel).toHaveBeenCalledWith('tornad:' + model.id);
  expect(vi.mocked(api.cancel).mock.invocationCallOrder[0]).toBeLessThan(
    vi.mocked(api.remove).mock.invocationCallOrder[0]!,
  );
  expect(screen.queryByRole('button', { name: /^(Stop|Resume)/ })).toBeNull();
});

test('a download cannot start while its model is being removed', async () => {
  const { model, part } = builds();
  vi.mocked(api.installed).mockResolvedValue([part]);
  let removed!: (result: { models: Installed[]; freed: number }) => void;
  vi.mocked(api.remove).mockReturnValue(
    new Promise((resolve) => (removed = resolve)),
  );
  vi.mocked(api.install).mockResolvedValue(part);
  render(App);
  await click(/^Partial/);
  await fireEvent.click(await box('Q6.gguf'));
  await click('Remove from library');
  await click('Confirm removal');
  await click(/^Add 1 file/);
  expect(await screen.findByText(/is being removed/)).toBeTruthy();
  expect(api.install).not.toHaveBeenCalled();

  // The library is still being read, and the page knows already.
  vi.mocked(api.installed).mockReturnValue(new Promise(() => {}));
  removed({ models: [], freed: 4e9 });
  await click(/^Download ·|^Download \d/);
  expect(api.install).toHaveBeenCalledOnce();
  expect(vi.mocked(api.install).mock.calls[0]![0]).toBe('tornad:' + model.id);
});

test('Library counts what is installed, not the whole model', () => {
  const { part } = builds();
  render(Library, {
    installed: [part],
    problems: [],
    onopen: vi.fn(),
    onshare: vi.fn(),
    onremove: vi.fn(),
    onfolder: vi.fn(),
    ondiscover: vi.fn(),
  });
  expect(screen.getByText('2 of 3 files · Version 1')).toBeTruthy();
  expect(screen.getByText('1 · 4 GB')).toBeTruthy();
});

test('density preference and local discovery mode are visible in settings', async () => {
  render(App);
  await click('Settings');
  expect(await screen.findByText('Local only')).toBeTruthy();
  await fireEvent.click(screen.getByRole('switch', { name: 'Compact rows' }));
  expect(localStorage.getItem('tornad-density')).toBe('comfortable');
});
test('quick find can open settings from the keyboard', async () => {
  render(App);
  await button('Get team/Sketch');
  await fireEvent.keyDown(window, { ctrlKey: true, key: 'k' });
  const field = await screen.findByRole('combobox', {
    name: 'Search models and commands',
  });
  await fireEvent.input(field, { target: { value: 'settings' } });
  await fireEvent.keyDown(field, { key: 'Enter' });
  expect(await screen.findByRole('heading', { name: 'Settings' })).toBeTruthy();
  expect(
    screen.queryByRole('combobox', { name: 'Search models and commands' }),
  ).toBeNull();
});
test('a pasted immutable ID finds the exact release and publishing is reachable from sources', async () => {
  render(App);
  await button('Get team/Sketch');
  await fireEvent.input(
    screen.getByRole('textbox', { name: 'Search models' }),
    { target: { value: 'tornad:' + first.id } },
  );
  expect(await button('Get team/Sketch')).toBeTruthy();
  await click('Sources');
  await click('Publish a source');
  expect(await screen.findByPlaceholderText('From each README')).toBeTruthy();
});

test('downloads stay visible in the sidebar while browsing another page', async () => {
  let complete!: (result: Installed) => void;
  vi.mocked(api.install).mockReturnValue(
    new Promise((resolve) => (complete = resolve)),
  );
  render(App);
  await click('Get team/Sketch');
  await click('Settings');
  expect(
    screen.getByRole('progressbar', { name: 'Downloading team/Sketch' }),
  ).toBeTruthy();
  await click('View active download');
  expect(await button('Stop team/Sketch')).toBeTruthy();
  complete(installation);
  await waitFor(() => expect(screen.queryByRole('progressbar')).toBeNull());
});

test('legacy downloads stay off until the exact version is selected for sharing', async () => {
  vi.mocked(api.installed).mockResolvedValue([installation]);
  vi.mocked(api.setModelSharing).mockImplementation(async () => {
    vi.mocked(api.installed).mockResolvedValue([
      { ...installation, shared: true },
    ]);
  });
  render(App);
  await click('Library 1');
  const control = await screen.findByRole('switch', {
    name: 'Share team/Sketch',
  });
  expect(control.getAttribute('aria-checked')).toBe('false');
  await fireEvent.click(control);
  expect(api.setModelSharing).toHaveBeenCalledWith(second.id, true);
  await waitFor(() =>
    expect(control.getAttribute('aria-checked')).toBe('true'),
  );
});

test('closing quick find with a double click does not activate Get behind it', async () => {
  render(App);
  const get = await button('Get team/Sketch');
  await fireEvent.keyDown(window, { metaKey: true, key: 'k' });
  await fireEvent.click(await button('Close search'), { detail: 1 });
  expect(
    screen.queryByRole('combobox', { name: 'Search models and commands' }),
  ).toBeNull();

  // The second click in the same gesture now lands on the exposed row.
  await fireEvent.click(get, { detail: 2 });
  expect(api.install).not.toHaveBeenCalled();
  await fireEvent.click(get, { detail: 1 });
  expect(api.install).toHaveBeenCalledOnce();
});

test('repeated clicks on one button and keyboard actions still work', async () => {
  render(App);
  await button('Get team/Sketch');
  const theme = await button(/^Use (light|dark) theme$/);
  const label = theme.getAttribute('aria-label');
  await fireEvent.click(theme, { detail: 1 });
  expect(theme.getAttribute('aria-label')).not.toBe(label);
  await fireEvent.click(theme, { detail: 2 });
  expect(theme.getAttribute('aria-label')).toBe(label);

  await fireEvent.click(await button('Settings'), { detail: 0 });
  expect(await screen.findByRole('heading', { name: 'Settings' })).toBeTruthy();
});

test('a click on model metadata opens its own row and leaves Get independent', async () => {
  const other = hit('first', second.id, 'team/Other');
  vi.mocked(api.search).mockResolvedValue([first, other]);
  render(App);
  const target = await button(/^Other team/);
  const row = target.closest('tr')!;
  await fireEvent.click(row.querySelector('td:nth-child(2) span')!);
  expect(await screen.findByRole('heading', { name: /Other/ })).toBeTruthy();
  expect(api.install).not.toHaveBeenCalled();

  await click('Back to Discover');
  await click('Get team/Sketch');
  expect(api.install).toHaveBeenCalledWith(
    'tornad:' + first.id,
    ['sample.json'],
    false,
  );
  expect(screen.queryByRole('button', { name: 'Back to Discover' })).toBeNull();
});

test('the main window allows dragging from the title and brand', async () => {
  const { container } = render(App);
  await button('Get team/Sketch');
  const main = config.app.windows.find((window) => window.label === 'main')!;
  expect(capability.windows).toContain(main.label);
  expect(capability.permissions).toContain('core:window:allow-start-dragging');
  for (const selector of ['main > header', 'header h1', 'aside .brand']) {
    expect(
      container.querySelector(selector)?.hasAttribute('data-tauri-drag-region'),
    ).toBe(true);
  }
  expect(
    container.querySelector(
      'button[data-tauri-drag-region],input[data-tauri-drag-region]',
    ),
  ).toBeNull();
});

test('discovery opens the newest source entry without installing it', async () => {
  const newest = hit('second', second.id, 'team/Coast');
  newest.entry.published = 2;
  vi.mocked(api.search).mockResolvedValue([first, newest]);
  render(App);
  await click('View model');
  expect(await button('Back to Discover')).toBeTruthy();
  expect(
    screen.getByText('team · second', { selector: '.byline' }),
  ).toBeTruthy();
  expect(api.install).not.toHaveBeenCalled();
  await click('Back to Discover');
  await fireEvent.input(screen.getByLabelText('Search models'), {
    target: { value: 'missing' },
  });
  expect(screen.queryByRole('button', { name: 'View model' })).toBeNull();
  expect(screen.getByText('No matching models')).toBeTruthy();
  await click('Clear filters');
  await button('View model');
});

test('the sidebar leads to the reason why sharing stopped', async () => {
  const reason = 'Sharing stopped: No space left on device';
  vi.mocked(api.status).mockResolvedValueOnce({
    sharing: false,
    serving: null,
    error: null,
    local_only: false,
    problems: [reason],
  });
  render(App);
  await click(/^Stopped/);
  expect(await screen.findByText(reason)).toBeTruthy();
});

test('Library keeps saying which model is not shared and how to repair it', async () => {
  const problem =
    'Not shared: team/Sketch is damaged (missing file: /test/Sketch/sample.json). Remove it, then download it again';
  const props = {
    installed: [installation],
    problems: [problem],
    onopen: vi.fn(),
    onshare: vi.fn(),
    onremove: vi.fn(),
    onfolder: vi.fn(),
    ondiscover: vi.fn(),
  };
  const { rerender } = render(Library, props);
  expect(screen.getByText(problem)).toBeTruthy();
  // The same reason can come twice, and a long list folds away.
  await rerender({ ...props, problems: Array(50).fill(problem) });
  expect(screen.getByText('47 more')).toBeTruthy();
  expect(screen.getAllByText(problem)).toHaveLength(50);
  await rerender({ ...props, problems: [] });
  expect(screen.queryByText('Sharing needs attention')).toBeNull();
});

test('Library lists a version in two folders and two versions in one', () => {
  render(Library, {
    installed: [
      installation,
      { ...installation, path: '/test/copy' },
      { ...installation, id: first.id },
    ],
    problems: [],
    onopen: vi.fn(),
    onshare: vi.fn(),
    onremove: vi.fn(),
    onfolder: vi.fn(),
    ondiscover: vi.fn(),
  });
  expect(screen.getAllByRole('button', { name: /^Remove/ })).toHaveLength(3);
});

test('Sidebar announces and opens what sharing left out', async () => {
  const onview = vi.fn();
  const status = {
    sharing: true,
    serving: 'key',
    error: null,
    local_only: false,
    problems: [] as string[],
  };
  const props = {
    view: { kind: 'transfers' as const },
    status,
    sources: [],
    installed: 0,
    downloading: 0,
    active: undefined,
    syncing: false,
    onview,
    onsharing: vi.fn(),
  };
  const { rerender } = render(Sidebar, props);
  const region = screen.getByRole('status');
  expect(region.textContent).toBe('');
  const problems = ['Not shared: team/A is damaged'];
  await rerender({ ...props, status: { ...status, problems } });
  expect(region.textContent).toBe('Sharing needs attention. See Library.');
  await fireEvent.click(screen.getByTitle('See what needs attention'));
  expect(onview).toHaveBeenCalledWith({ kind: 'library' });
});
