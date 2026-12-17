#!/usr/bin/env node
// Copy the staged theme and extension into a local Spicetify profile.
// Usage: node scripts/install-local.mjs [--dry-run] [--yes] [--no-apply] [--uninstall]
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import os from 'node:os';

const args = new Set(process.argv.slice(2));
const dryRun = args.has('--dry-run');
const uninstall = args.has('--uninstall');
const noApply = args.has('--no-apply');
const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const release = path.join(root, 'dist', 'release');

function run(cmd, cmdArgs, opts = {}) {
  if (dryRun) {
    console.log('[dry-run]', cmd, cmdArgs.join(' '));
    return { status: 0, stdout: '', stderr: '' };
  }
  const res = spawnSync(cmd, cmdArgs, { stdio: 'pipe', encoding: 'utf8', shell: process.platform === 'win32', ...opts });
  return { status: res.status ?? 1, stdout: res.stdout || '', stderr: res.stderr || '' };
}

function findConfigDir() {
  if (process.env.SPICETIFY_CONFIG_DIR) return process.env.SPICETIFY_CONFIG_DIR;
  // Use -c (config file path). Do not use "config-dir": that opens the file manager.
  const res = run('spicetify', ['-c']);
  if (res.status === 0 && res.stdout.trim()) {
    const lines = res.stdout.trim().split(/\r?\n/);
    const configFile = lines[lines.length - 1].trim();
    if (configFile) return path.dirname(configFile);
  }
  if (process.platform === 'win32') {
    const appdata = process.env.APPDATA || path.join(os.homedir(), 'AppData', 'Roaming');
    return path.join(appdata, 'spicetify');
  }
  if (process.platform === 'darwin') return path.join(os.homedir(), '.config', 'spicetify');
  return path.join(os.homedir(), '.config', 'spicetify');
}

const configDir = findConfigDir();
const themesDir = path.join(configDir, 'Themes');
const extensionsDir = path.join(configDir, 'Extensions');
const targetTheme = path.join(themesDir, 'spline');
const targetExt = path.join(extensionsDir, 'spline.js');

console.log('Spicetify config dir:', configDir);
if (dryRun) console.log('Dry run: no files or settings will change.');
if (!dryRun) {
  fs.mkdirSync(themesDir, { recursive: true });
  fs.mkdirSync(extensionsDir, { recursive: true });
}

if (uninstall) {
  if (!dryRun) {
    fs.rmSync(targetTheme, { recursive: true, force: true });
    fs.rmSync(targetExt, { force: true });
  }
  run('spicetify', ['config', 'extensions', '-spline.js']);
  console.log('Removed spline theme files and extension entry.');
  console.log('If a backup is needed, run: spicetify restore backup apply');
  process.exit(0);
}

for (const rel of ['theme/color.ini', 'theme/user.css', 'extensions/spline.js']) {
  if (!fs.existsSync(path.join(release, rel))) {
    console.error('Missing release file:', rel, '- run npm run build:ext or node scripts/build-extension.mjs first.');
    process.exit(1);
  }
}
if (!dryRun) {
  fs.cpSync(path.join(release, 'theme'), targetTheme, { recursive: true });
  fs.copyFileSync(path.join(release, 'extensions', 'spline.js'), targetExt);
}
console.log('Installed theme ->', targetTheme);
console.log('Installed extension ->', targetExt);

const cfg1 = run('spicetify', ['config', 'current_theme', 'spline', 'color_scheme', 'Base']);
if (cfg1.status !== 0) console.warn('spicetify config failed:', (cfg1.stderr || cfg1.stdout).trim());
const cfg2 = run('spicetify', ['config', 'extensions', 'spline.js']);
if (cfg2.status !== 0) console.warn('spicetify config extensions failed:', (cfg2.stderr || cfg2.stdout).trim());
if (!noApply) {
  const apply = run('spicetify', ['apply']);
  if (apply.status !== 0) {
    console.warn('spicetify apply failed. Check that Spotify is closed or restart it. Output:', (apply.stderr || apply.stdout).trim());
    process.exit(apply.status || 1);
  }
}
console.log('Done. To roll back: spicetify restore backup apply');
