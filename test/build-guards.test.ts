import { describe, expect, it } from 'vitest';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { assertProductionBundle, devJsxRuntimeIssue } from '../scripts/build-guards.mjs';

function sourceFile(relative: string): string {
  return readFileSync(fileURLToPath(new URL(relative, import.meta.url)), 'utf8');
}

describe('production JSX build guard', () => {
  it('rejects development JSX runtime markers', () => {
    expect(devJsxRuntimeIssue('const x = jsxDEV("div", {});')).toBeTruthy();
    expect(devJsxRuntimeIssue('import { jsxDEV } from "react/jsx-dev-runtime";')).toBeTruthy();
    expect(devJsxRuntimeIssue('var jsxDEV = void 0;')).toBeTruthy();
    expect(() => assertProductionBundle('const x = jsxDEV("div", {});')).toThrow(/production build/);
    expect(() => assertProductionBundle('const x = jsxDEV("div", {});')).toThrow(/jsxDEV/);
  });

  it('accepts a production JSX runtime bundle', () => {
    const production = 'const t = Symbol.for("react.transitional.element"); function jsx(type, props) { return { type, props }; }';
    expect(devJsxRuntimeIssue(production)).toBeNull();
    expect(() => assertProductionBundle(production)).not.toThrow();
  });

  it('build script forces production for every Vite build and asserts the bundle', () => {
    const script = sourceFile('../scripts/build-extension.mjs');
    expect(script).toContain("NODE_ENV = 'production'");
    expect(script).toContain("NODE_ENV: 'production'");
    expect(script).toContain("'--mode', 'production'");
    expect(script).toContain('assertProductionBundle');
    expect(script).toContain('JSX runtime: production');
    expect(sourceFile('../scripts/vite-build.mjs')).toContain("NODE_ENV = 'production'");
    expect(sourceFile('../vite.config.ts')).toContain('jsxDev: false');
    expect(sourceFile('../vite.extension.config.ts')).toContain('jsxDev: false');
    expect(sourceFile('../package.json')).toContain('node scripts/vite-build.mjs');
  });
});
