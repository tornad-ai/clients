import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';

// Vitest replaces imported stylesheets with an empty string.
const css = readFileSync('packages/ui/src/brand/tokens.css', 'utf8');

/** Each `--tn-*` color of a theme, following `var(--tn-…)`. Dark overrides light. */
function palette(...blocks: string[]) {
  const values = new Map<string, string>();
  for (const block of blocks)
    for (const [, name, value] of block.matchAll(/--tn-([\w-]+):\s*([^;]+);/g))
      values.set(name!, value!);
  return (name: string): string => {
    const value = values.get(name)!;
    const reference = /^var\(--tn-([\w-]+)\)$/.exec(value);
    return reference ? values.get(reference[1]!)! : value;
  };
}
/** WCAG 2 relative luminance of `#rgb` or `#rrggbb`. */
function luminance(color: string) {
  const hex = color.length === 4 ? color.replace(/[^#]/g, '$&$&') : color;
  const [r, g, b] = [1, 3, 5].map((at) => {
    const channel = parseInt(hex.slice(at, at + 2), 16) / 255;
    return channel <= 0.04045
      ? channel / 12.92
      : ((channel + 0.055) / 1.055) ** 2.4;
  }) as [number, number, number];
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}
function contrast(a: string, b: string) {
  const [dark, light] = [luminance(a), luminance(b)].sort((x, y) => x - y) as [
    number,
    number,
  ];
  return (light + 0.05) / (dark + 0.05);
}

const [light, dark] = css.split(":root[data-theme='dark']") as [string, string];
const themes = [
  ['light', palette(light)],
  ['dark', palette(light, dark)],
] as const;

const texts = [
  'text',
  'secondary',
  'muted',
  'link',
  'success',
  'warning',
  'danger',
  'upload',
];

describe.each(themes)('%s tokens', (_theme, color) => {
  // A hovered or focused row puts the same text on `selected`.
  it.each(['page', 'sidebar', 'selected'])('stay readable on %s', (surface) => {
    for (const text of texts)
      expect(
        contrast(color(text), color(surface)),
        `${text} on ${surface}`,
      ).toBeGreaterThanOrEqual(4.5);
  });
});
