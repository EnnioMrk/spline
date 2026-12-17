import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

process.env.NODE_ENV = 'production';

export default defineConfig({
  plugins: [react()],
  define: {
    'process.env.NODE_ENV': '"production"',
    'process.env': '{"NODE_ENV":"production"}'
  },
  esbuild: { jsxDev: false },
  build: {
    outDir: 'dist/extension',
    emptyOutDir: true,
    target: 'es2022',
    lib: { entry: 'src/main.ts', name: 'Spline', formats: ['iife'], fileName: () => 'spline.js' },
    rollupOptions: { output: { inlineDynamicImports: true } },
    cssCodeSplit: false,
    minify: 'esbuild'
  }
});
