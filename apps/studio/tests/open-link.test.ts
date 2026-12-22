import { render, screen, fireEvent } from '@testing-library/svelte';
import { expect, vi, test } from 'vitest';
import App from '../src/App.svelte';
import { api } from '../src/lib/api';
vi.mock('../src/lib/api', () => ({
  api: {
    initialLink: async () => ({
      kind: 'source',
      value: {
        name: 'studio',
        key: 'ab'.repeat(32),
        url: '',
        uri: '',
        preview: null,
      },
    }),
    onLink: async () => () => {},
    onEvent: async () => () => {},
    onStatus: async () => () => {},
    onVerification: async () => () => {},
    status: async () => ({
      sharing: false,
      serving: null,
      error: null,
      problems: [],
    }),
    search: async () => [],
    installed: async () => [],
    sources: async () => [],
    seeders: async () => null,
    addSource: vi.fn(),
    sync: vi.fn(),
  },
}));
test('declining a startup link clears the prompt without adding or syncing', async () => {
  render(App);
  await fireEvent.click(await screen.findByRole('button', { name: 'Cancel' }));
  expect(screen.queryByRole('button', { name: 'Trust and sync' })).toBeNull();
  expect(screen.getByPlaceholderText('Paste a Tornad link')).toBeTruthy();
  expect(api.addSource).not.toHaveBeenCalled();
  expect(api.sync).not.toHaveBeenCalled();
});
