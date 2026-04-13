import { defineConfig } from 'vite';
import vue from '@vitejs/plugin-vue';

export default defineConfig({
  plugins: [vue()],
  server: {
    port: 5173,
    proxy: {
      '/ws': { target: 'ws://127.0.0.1:4321', ws: true },
      '/api': 'http://127.0.0.1:4321',
      '/game-assets': 'http://127.0.0.1:4321',
    },
  },
  build: {
    outDir: 'dist',
    emptyOutDir: true,
  },
});
