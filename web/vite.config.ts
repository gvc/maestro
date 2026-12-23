import react from '@vitejs/plugin-react';
import { loadEnv } from 'vite';
import { defineConfig } from 'vitest/config';

// `pnpm dev` shows the app with the tasks of a running `maestro web`, which takes requests only from
// its own page. MAESTRO_WEB_PORT picks another server than the user's own, such as one for QA.
const server = `http://127.0.0.1:${loadEnv('', '.', 'MAESTRO_WEB_').MAESTRO_WEB_PORT ?? '4127'}`;

export default defineConfig({
  plugins: [react()],
  server: {
    proxy: { '/api': { target: server, changeOrigin: true, headers: { origin: server } } },
  },
  test: { environment: 'jsdom', include: ['src/**/*.test.{ts,tsx}'] },
});
