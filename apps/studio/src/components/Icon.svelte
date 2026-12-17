<script lang="ts" module>
  // Stroke icons drawn on a 24px grid, sized by the parent font size.
  const paths = {
    all: 'M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM13 13h7v7h-7z',
    'text-generation': 'M4 5h16v11H9l-5 4zM8 9h8M8 12h5',
    image: 'M4 5h16v14H4zM4 16l5-5 4 4 2-2 5 5M15.5 9.5h.01',
    video: 'M4 6h12v12H4zM16 10l4-2v8l-4-2',
    speech: 'M4 12h1M8 8v8M12 5v14M16 9v6M20 11v2',
    'vision-language':
      'M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12zM12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6z',
    other: 'M12 3l8 4.5v9L12 21l-8-4.5v-9zM4 7.5l8 4.5 8-4.5M12 12v9',
    library: 'M4 4v16M8 4v16M12 5l2 15M16 5l5 14',
    discover: 'M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0M16 8l-2 6-6 2 2-6z',
    folder: 'M3 19V5h7l2 3h9v11zM3 11h18',
    settings:
      'M3 7h3m5 0h10M3 17h10m5 0h3M11 7a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0M18 17a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0',
    plus: 'M4 12h16M12 4v16',
    publish: 'M12 15V4M7 9l5-5 5 5M4 15v5h16v-5',
    transfers: 'M7 4v16m-4-4 4 4 4-4M17 20V4m-4 4 4-4 4 4',
    sources: 'M5 12a7 7 0 0 1 14 0M8.5 12a3.5 3.5 0 0 1 7 0M12 12v8',
    search: 'M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM16 16l4 4',
    refresh: 'M20 12a8 8 0 1 1-2.3-5.7M20 4v5h-5',
    sun: 'M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8zM12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4',
    moon: 'M20 14.5A8 8 0 0 1 9.5 4a8 8 0 1 0 10.5 10.5z',
    back: 'M15 5l-7 7 7 7',
    trash: 'M4 7h16M10 11v6M14 11v6M6 7l1 13h10l1-13M9 7V4h6v3',
    check: 'M5 12.5l4.5 4.5L19 7.5',
    download: 'M12 4v11M7 10l5 5 5-5M5 20h14',
    close: 'M6 6l12 12M18 6L6 18',
    stop: 'M7 7h10v10H7z',
    share:
      'M18 8a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM6 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM18 22a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM8.6 13.5l6.8 4M15.4 6.5l-6.8 4',
    copy: 'M9 9h11v11H9zM5 15H4V4h11v1',
  } as const;
  export type IconName = keyof typeof paths;
</script>

<script lang="ts">
  let { name, size = '1em' }: { name: IconName; size?: string } = $props();
</script>

<svg
  width={size}
  height={size}
  viewBox="0 0 24 24"
  fill="none"
  stroke="currentColor"
  stroke-width="1.8"
  stroke-linecap="round"
  stroke-linejoin="round"
  aria-hidden="true"><path d={paths[name]} /></svg
>
