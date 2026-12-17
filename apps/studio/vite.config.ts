import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
// Tauri loads dist/ in release builds and this dev server (port fixed in tauri.conf.json).
export default defineConfig({
  plugins: [
    svelte({
      configFile: fileURLToPath(new URL('./svelte.config.js', import.meta.url)),
    }),
  ],
  clearScreen: false,
  server: { port: 1420, strictPort: true },
  build: { outDir: 'dist', emptyOutDir: true, target: 'es2022' },
});
