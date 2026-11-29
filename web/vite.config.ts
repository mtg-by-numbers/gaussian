// SPDX-License-Identifier: Apache-2.0
// The browser client of gx-web: built into dist/, served by `gx-web --web web/dist`.
import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';

export default defineConfig({
  plugins: [svelte()],
  build: { outDir: 'dist', emptyOutDir: true, assetsInlineLimit: 0 },
  server: { proxy: { '/api': { target: process.env.GX_WEB ?? 'http://127.0.0.1:7342' } } },
});
