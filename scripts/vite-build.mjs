#!/usr/bin/env node
// Run Vite with a forced production environment, regardless of the caller shell.
import { spawnSync } from 'node:child_process';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const npx = process.platform === 'win32' ? 'npx.cmd' : 'npx';
const args = process.argv.slice(2);
if (!args.includes('--mode')) args.push('--mode', 'production');
process.env.NODE_ENV = 'production';
const res = spawnSync(npx, ['vite', ...args], {
  cwd: root,
  stdio: 'inherit',
  shell: process.platform === 'win32',
  env: { ...process.env, NODE_ENV: 'production' }
});
process.exit(res.status ?? 1);
