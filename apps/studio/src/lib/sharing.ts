import type { Status } from './api';

/** One word for the sidebar. `waiting` means a download or an update has the store. */
export function sharingLabel(status: Status, waiting: boolean): string {
  if (status.error) return 'Unavailable';
  // Someone who paused sharing knows why. When it stopped by itself, say so.
  if (!status.sharing) return status.problems.length ? 'Stopped' : 'Paused';
  if (status.serving) return 'Sharing';
  return waiting ? 'Waiting' : 'Connecting…';
}
