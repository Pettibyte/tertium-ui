import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vite';

export default defineConfig({
  root: fileURLToPath(new URL('../../samples/validation-form/', import.meta.url)),
  server: {
    host: '0.0.0.0',
    port: 3000,
    strictPort: true,
    fs: {
      allow: [
        fileURLToPath(new URL('.', import.meta.url)),
        fileURLToPath(new URL('../../samples/validation-form/', import.meta.url)),
      ],
    },
  },
});
