import { render, screen, fireEvent } from '@testing-library/svelte';
import { expect, vi, test } from 'vitest';
import Publisher from '../src/components/Publisher.svelte';
import { api } from '../src/lib/api';
import Sources from '../src/components/Sources.svelte';
vi.mock('../src/lib/api', () => ({
  api: {
    repository: vi.fn(),
    submit: vi.fn(),
    onVerification: async () => () => {},
  },
}));
test('opening a link requires a separate trust decision', async () => {
  const onadd = vi.fn();
  const onreview = vi.fn();
  const invitation = {
    name: 'studio',
    key: 'ab'.repeat(32),
    url: '',
    uri: '',
    preview: null,
  };
  render(Sources, {
    invitation,
    onreview,
    onrefresh: async () => {},
    sharing: false,
    sources: [],
    busy: false,
    ontoggle: vi.fn(),
    onmove: vi.fn(),
    onadd,
  });
  expect(screen.getByText(invitation.key)).toBeTruthy();
  expect(onadd).not.toHaveBeenCalled();
  await fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
  expect(onreview).toHaveBeenCalledWith(null);
  expect(onadd).not.toHaveBeenCalled();
  await fireEvent.click(screen.getByRole('button', { name: 'Trust and sync' }));
  expect(onadd).toHaveBeenCalledWith('studio', invitation.key);
});

test('submitting to the site requires confirmation and pins the displayed id', async () => {
  const id = 'aa'.repeat(32);
  vi.mocked(api.repository).mockResolvedValueOnce({
    account: 'alice',
    managed: true,
    invitation: {
      name: 'studio',
      key: 'ab'.repeat(32),
      url: '',
      uri: '',
      preview: null,
    },
    releases: [{ name: 'studio/tiny', id, version: 'v1' }],
  });
  vi.mocked(api.submit).mockResolvedValueOnce({ id, created: true });
  render(Publisher, {
    name: 'studio',
    sharing: true,
    onrefresh: async () => {},
    onclose: vi.fn(),
  });
  await fireEvent.click(
    await screen.findByRole('button', { name: 'Submit to Tornad' }),
  );
  expect(api.submit).not.toHaveBeenCalled();
  await fireEvent.click(
    screen.getByRole('button', { name: 'Confirm submission' }),
  );
  expect(api.submit).toHaveBeenCalledWith('studio', id);
  expect(await screen.findByText(/Submitted/)).toBeTruthy();
});
