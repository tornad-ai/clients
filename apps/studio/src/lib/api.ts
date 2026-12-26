// The studio's data adapter: every call is a Tauri command answered by the Rust daemon.
import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import type {
  Event,
  Installed,
  ModelDetail,
  Removed,
  SearchHit,
  SourceView,
} from '@tornad/ui';

/** Background state shown in the header and the tray. */
export type Status = {
  sharing: boolean;
  local_only: boolean;
  serving: string | null;
  error: string | null;
  /** What the last sharing run left out, or why it stopped by itself. */
  problems: string[];
};

export type Invitation = {
  preview: string | null;
  name: string;
  key: string;
  url: string;
  uri: string;
};
export type Repository = {
  invitation: Invitation;
  managed: boolean;
  account: string | null;
  releases: { id: string; name: string; version: string }[];
};
export type StudioSource = SourceView & { official: boolean };
export type Link =
  { kind: 'model'; value: string } | { kind: 'source'; value: Invitation };
export const api = {
  invitation: (link: string) => invoke<Invitation>('open_invitation', { link }),
  initialLink: () => invoke<Link | null>('initial_link'),
  onLink: (handle: (link: Link) => void) =>
    listen<Link>('tornad://link', (e) => handle(e.payload)),
  release: (id: string) => invoke<ModelDetail>('release', { id }),
  discussion: (id: string) => invoke<void>('open_discussion', { id }),
  onVerification: (handle: (code: string) => void) =>
    listen<string>('tornad://verification', (e) => handle(e.payload)),
  repository: (name: string) => invoke<Repository>('repository', { name }),
  publish: (name: string, license: string) =>
    invoke<Repository | null>('publish_source', { name, license }),
  connect: () => invoke<string>('connect'),
  submit: (name: string, id: string) =>
    invoke<{ id: string; created: boolean }>('submit', { name, id }),
  search: (query: string, source?: string) =>
    invoke<SearchHit[]>('search', { query, source }),
  openFolder: (id: string) => invoke<void>('open_folder', { id }),
  info: (model: string) => invoke<ModelDetail>('info', { model }),
  installed: () => invoke<Installed[]>('list_installed'),
  sources: () => invoke<StudioSource[]>('sources'),
  status: () => invoke<Status>('status'),
  /** Get these files, by path. They add to what is installed already. */
  install: (model: string, files: string[], official = false) =>
    invoke<Installed>('install', { model, files, official }),
  remove: (model: string) => invoke<Removed>('remove', { model }),
  /** Free what a stopped download left. Installed files stay. */
  discard: (id: string) => invoke<Removed>('discard', { id }),
  cancel: (model: string) => invoke<void>('cancel', { model }),
  /** Live seeders per version id, or null when no source counts them. */
  seeders: () => invoke<Record<string, number> | null>('seeders'),
  sync: () => invoke<void>('sync'),
  addSource: (name: string, key: string) =>
    invoke<void>('add_source', { name, key }),
  enableSource: (name: string, enabled: boolean) =>
    invoke<void>('enable_source', { name, enabled }),
  prioritizeSource: (name: string, priority: number) =>
    invoke<void>('prioritize_source', { name, priority }),
  setModelSharing: (id: string, on: boolean) =>
    invoke<void>('set_model_sharing', { id, on }),
  setSharing: (on: boolean) => invoke<void>('set_sharing', { on }),
  onEvent: (handler: (event: Event) => void): Promise<UnlistenFn> =>
    listen<Event>('tornad://event', (e) => handler(e.payload)),
  onStatus: (handler: (status: Status) => void): Promise<UnlistenFn> =>
    listen<Status>('tornad://status', (e) => handler(e.payload)),
};
