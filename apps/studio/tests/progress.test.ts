import { render, screen } from '@testing-library/svelte';
import { expect, test } from 'vitest';
import Progress from '../src/components/Progress.svelte';

test('waiting and connecting are distinct from a measured transfer', async () => {
  const options = { value: 0, label: 'model' };
  const { rerender } = render(Progress, { ...options, queued: true });
  const track = screen.getByRole('progressbar', { name: 'model' });
  expect(track.hasAttribute('aria-valuenow')).toBe(false);
  expect(track.getAttribute('aria-valuetext')).toBe('Waiting');
  await rerender({ ...options, queued: false });
  expect(track.getAttribute('aria-valuetext')).toBe('Connecting…');
  await rerender({ ...options, value: 0.999 });
  expect(track.getAttribute('aria-valuenow')).toBe('99');
  await rerender({ ...options, value: 1.1 });
  expect(track.getAttribute('aria-valuenow')).toBe('100');
  expect(track.getAttribute('aria-valuetext')).toBe('Finishing…');
});
test('stopped downloads never indicate active traffic', () => {
  render(Progress, {
    value: 0.6,
    label: 'model',
    stopped: true,
    speed: 500,
    eta: 90,
  });
  expect(screen.getByText('Stopped at 60%')).toBeTruthy();
  expect(screen.queryByText(/\/s|left/)).toBeNull();
});
