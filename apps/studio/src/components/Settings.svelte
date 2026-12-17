<script lang="ts">
  import type { Status } from '../lib/api';
  import type { Theme } from '../lib/theme';
  let {
    status,
    theme,
    compact,
    onsharing,
    ontheme,
    ondensity,
  }: {
    status: Status;
    theme: Theme;
    compact: boolean;
    onsharing: (value: boolean) => void;
    ontheme: () => void;
    ondensity: () => void;
  } = $props();
  const mod = navigator.platform.toLowerCase().includes('mac') ? '⌘' : 'Ctrl';
</script>

<div class="page">
  <section class="panel">
    <h2 class="panel-title">Appearance</h2>
    <div>
      <span>Dark theme</span><button
        aria-label="Dark theme"
        class="switch"
        role="switch"
        aria-checked={theme === 'dark'}
        onclick={ontheme}
      ></button>
    </div>
    <div>
      <span>Compact rows</span><button
        aria-label="Compact rows"
        class="switch"
        role="switch"
        aria-checked={compact}
        onclick={ondensity}
      ></button>
    </div>
  </section>
  <section class="panel">
    <h2 class="panel-title">Sharing</h2>
    <div>
      <span
        >Share in the background
        <p>
          New downloads are shared by default. Choose which versions to share in
          Library. Files used by more than one model stay available while any of
          them is shared.
        </p>
        <p>
          Close the window to keep sharing. Use the {mod === '⌘'
            ? 'menu bar'
            : 'system tray'} to pause or quit. Studio remembers your choice when you
          pause.
        </p>
      </span>
      <button
        aria-label="Share in the background"
        role="switch"
        class="switch"
        aria-checked={status.sharing}
        disabled={!!status.error}
        onclick={() => onsharing(!status.sharing)}
      ></button>
    </div>
    <div>
      <span>Network</span><span
        >{status.local_only ? 'Local only' : 'Public network'}</span
      >
    </div>
  </section>
  <section class="panel">
    <h2 class="panel-title">Keyboard shortcuts</h2>
    <div>Find models <kbd>{mod} F</kbd></div>
    <div>Quick find and commands <kbd>{mod} K</kbd></div>
    <div>Back from model <kbd>Esc</kbd></div>
  </section>
</div>

<style>
  .page {
    display: grid;
    gap: 16px;
  }
  .panel div {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 16px;
    padding: 12px 15px;
  }
  .panel div + div {
    border-top: 1px solid var(--divider);
  }
  p,
  .panel span + span,
  kbd {
    font-size: 12px;
    color: var(--muted);
  }
  p {
    max-width: 62ch;
    margin: 4px 0 0;
  }
</style>
