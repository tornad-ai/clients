<script lang="ts">
  // The same deterministic publisher mark as the website, also available offline.
  let { name, size = 20 }: { name: string; size?: number } = $props();
  const namespace = $derived(name.split('/')[0] ?? name);
  const shapes = [
    'M16 16C6 13 9 2 17 1c-3 5 6 9-1 15Z',
    'M17 16 11 8 15 1 21 9Z',
    'M16 14C9 10 10 2 16 2s7 8 0 12Z',
    'M16 12C14 3 19 1 27 4L20 13Z',
    'M16 16 7 11 16 1l4 4Z',
    'M13 14V3h6v11Z',
    'M12 12 13 3 26 5 22 11Z',
    'M14 13Q7 7 14 2Q21 0 21 6Q21 10 14 13Z',
  ];
  const palette = [
    '#5066de',
    '#8a59c9',
    '#087f79',
    '#336fb5',
    '#c95836',
    '#b84980',
    '#268172',
    '#cb7724',
    '#466987',
  ];
  function hash(name: string) {
    let h = 2166136261;
    for (const letter of name.toLowerCase())
      h = Math.imul(h ^ letter.charCodeAt(0), 16777619);
    return h >>> 0;
  }
  const id = $derived(hash(namespace));
  const n = $derived(4 + ((id >>> 5) % 4));
</script>

<svg
  aria-hidden="true"
  width={size}
  height={size}
  viewBox="-6 -6 44 44"
  style:color={palette[id % palette.length]}
  fill={palette[id % palette.length]}
>
  {#each Array(n).keys() as i (i)}
    <path
      d={shapes[(id >>> 10) % shapes.length]}
      transform={'rotate(' + ((i * 360) / n + ((id >>> 18) % 45)) + ' 16 16)'}
      opacity={1 - (0.41 * i) / n}
    />
  {/each}
</svg>

<style>
  svg {
    display: block;
    flex: none;
    border-radius: 27%;
    background: color-mix(in srgb, currentColor 11%, white);
  }
  :global([data-theme='dark']) svg {
    filter: brightness(0.9);
  }
</style>
