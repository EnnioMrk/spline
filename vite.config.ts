import { defineConfig } from 'vitest/config';
import react from '@vitejs/plugin-react';

export default defineConfig(({ command }) => {
  const building = command === 'build';
  if (building) process.env.NODE_ENV = 'production';
  return {
    plugins: [react()],
    base: './',
    define: building
      ? { 'process.env.NODE_ENV': '"production"', 'process.env': '{"NODE_ENV":"production"}' }
      : undefined,
    esbuild: building ? { jsxDev: false } : undefined,
    server: { port: 4173, host: '0.0.0.0' },
    build: { outDir: 'dist/harness', target: 'es2022' },
    test: { environment: 'node', include: ['test/**/*.test.ts'] }
  };
});
