import { defineConfig } from 'vitest/config';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { svelteTesting } from '@testing-library/svelte/vite';
export default defineConfig({
  plugins: [
    svelte({ configFile: 'packages/ui/svelte.config.js' }),
    svelteTesting(),
  ],
  test: {
    environment: 'jsdom',
    include: [
      'packages/ui/tests/**/*.test.ts',
      'apps/studio/tests/**/*.test.ts',
    ],
    setupFiles: ['packages/ui/tests/setup.ts'],
  },
});
