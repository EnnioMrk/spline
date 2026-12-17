#!/usr/bin/env node
// Extract the motion token table from src/ui/motion.ts into a machine-readable audit file.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { build } from 'esbuild';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const entry = path.join(root, 'src', 'ui', 'motion.ts');
const outFile = path.join(root, 'docs', 'motion-audit.json');

const result = await build({
  entryPoints: [entry],
  bundle: true,
  write: false,
  format: 'esm',
  platform: 'node',
  target: 'es2022'
});
const code = result.outputFiles[0].text;
const mod = await import('data:text/javascript;base64,' + Buffer.from(code).toString('base64'));
const audit = {
  source: 'src/ui/motion.ts',
  document: 'docs/MOTION.md',
  eased: 'Linear/cubic-beziers and named springs used by every component',
  easings: mod.EASING,
  cssEasings: mod.EASING_CSS,
  springs: mod.SPRINGS,
  durations: mod.DURATION,
  motions: mod.MOTIONS,
  reducedMotion: mod.REDUCED_MOTION
};
fs.mkdirSync(path.dirname(outFile), { recursive: true });
fs.writeFileSync(outFile, JSON.stringify(audit, null, 2) + '\n');
console.log(`Wrote ${path.relative(root, outFile)}: ${Object.keys(mod.MOTIONS).length} named motions, ${Object.keys(mod.SPRINGS).length} springs, ${Object.keys(mod.DURATION).length} durations.`);
