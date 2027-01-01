import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import tailwindcss from '@tailwindcss/vite';
import { viteSingleFile } from 'vite-plugin-singlefile';
import { fileURLToPath } from 'node:url';

const vendor = fileURLToPath(new URL('./src/vendor/audio-ui', import.meta.url));

export default defineConfig({
  plugins: [react(), tailwindcss(), viteSingleFile()],
  resolve: {
    // The audio-ui registry files import each other as "@/components/audio-ui/..." and "@/lib/...".
    alias: [
      { find: /^@\/components\/audio-ui\/(.*)$/, replacement: `${vendor}/$1` },
      { find: /^@\/lib\/(.*)$/, replacement: `${vendor}/lib/$1` },
    ],
  },
  // Entwicklung gegen ein laufendes Backend: AREC_BACKEND=http://host:port npm run dev (gleicher Origin für die Oberfläche, Live-Modus)
  server: process.env.AREC_BACKEND ? { proxy: { '/api': { target: process.env.AREC_BACKEND, changeOrigin: true, ws: true } } } : undefined,
  build: { outDir: 'dist', assetsInlineLimit: 100000000, cssCodeSplit: false },
});
