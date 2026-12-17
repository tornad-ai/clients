import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
export default defineConfig({
  root: fileURLToPath(new URL('./demo', import.meta.url)),
  plugins: [
    svelte({
      configFile: fileURLToPath(new URL('./svelte.config.js', import.meta.url)),
    }),
  ],
  build: { outDir: '../dist', emptyOutDir: true },
});
