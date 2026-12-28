#!/usr/bin/env node
// Build the browser harness and the single-file Spicetify extension, then stage a release folder.
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import crypto from 'node:crypto';
import zlib from 'node:zlib';
import { assertProductionBundle } from './build-guards.mjs';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const npx = process.platform === 'win32' ? 'npx.cmd' : 'npx';

process.env.NODE_ENV = 'production';
const buildEnv = { ...process.env, NODE_ENV: 'production' };

function run(args) {
  const res = spawnSync(npx, args, { cwd: root, stdio: 'inherit', shell: process.platform === 'win32', env: buildEnv });
  if (res.status !== 0) process.exit(res.status || 1);
}

run(['vite', 'build', '--mode', 'production']);
run(['vite', 'build', '-c', 'vite.extension.config.ts', '--mode', 'production']);

const releaseDir = path.join(root, 'dist', 'release');
const themeDir = path.join(releaseDir, 'theme');
const extDir = path.join(releaseDir, 'extensions');
fs.rmSync(releaseDir, { recursive: true, force: true });
fs.mkdirSync(themeDir, { recursive: true });
fs.mkdirSync(extDir, { recursive: true });

for (const file of ['color.ini', 'user.css']) {
  fs.copyFileSync(path.join(root, 'theme', file), path.join(themeDir, file));
}
const extSource = path.join(root, 'dist', 'extension', 'spline.js');
const extTarget = path.join(extDir, 'spline.js');
const extCode = fs.readFileSync(extSource, 'utf8');
try {
  assertProductionBundle(extCode);
} catch (error) {
  console.error(error.message);
  process.exit(1);
}
console.log('JSX runtime: production');
fs.copyFileSync(extSource, extTarget);

for (const file of ['install.sh', 'install.ps1', 'INSTALL.md']) {
  const source = path.join(root, 'site', file);
  if (!fs.existsSync(source)) {
    console.error(`Missing site/${file}.`);
    process.exit(1);
  }
  fs.copyFileSync(source, path.join(releaseDir, file));
}
fs.chmodSync(path.join(releaseDir, 'install.sh'), 0o755);

const pkg = JSON.parse(fs.readFileSync(path.join(root, 'package.json'), 'utf8'));
const extBuf = fs.readFileSync(extSource);
const manifestRelPaths = [
  'theme/color.ini',
  'theme/user.css',
  'extensions/spline.js',
  'install.sh',
  'install.ps1',
  'INSTALL.md'
];
const files = manifestRelPaths.map((rel) => {
  const full = path.join(releaseDir, rel);
  const buf = fs.readFileSync(full);
  return {
    path: rel,
    bytes: buf.length,
    gzipBytes: zlib.gzipSync(buf).length,
    sha256: crypto.createHash('sha256').update(buf).digest('hex')
  };
});
const manifest = {
  name: 'spline',
  version: pkg.version,
  entry: 'extensions/spline.js',
  theme: 'spline',
  notes: [
    'Public download from spline.ennio.vip.',
    'Uses Spotify data and playback.'
  ],
  files,
  extensionBytes: extBuf.length,
  extensionGzipBytes: zlib.gzipSync(extBuf).length
};
fs.writeFileSync(path.join(releaseDir, 'manifest.json'), JSON.stringify(manifest, null, 2) + '\n');

// Deterministic zip writer: fixed timestamp 2026-12-16 00:00:00 and fixed entry order.
const DOS_TIME = 0;
const DOS_DATE = ((2026 - 1980) << 9) | (12 << 5) | 16;
const CRC_TABLE = (() => {
  const table = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    table[n] = c >>> 0;
  }
  return table;
})();
function crc32(buf) {
  let c = 0xffffffff;
  for (let i = 0; i < buf.length; i++) c = CRC_TABLE[(c ^ buf[i]) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}
function buildZip(entries) {
  const localParts = [];
  const centralParts = [];
  let offset = 0;
  for (const entry of entries) {
    const nameBuf = Buffer.from(entry.name, 'utf8');
    const deflated = zlib.deflateRawSync(entry.data, { level: 9 });
    const crc = crc32(entry.data);

    const local = Buffer.alloc(30);
    local.writeUInt32LE(0x04034b50, 0);
    local.writeUInt16LE(20, 4);
    local.writeUInt16LE(0, 6);
    local.writeUInt16LE(8, 8);
    local.writeUInt16LE(DOS_TIME, 10);
    local.writeUInt16LE(DOS_DATE, 12);
    local.writeUInt32LE(crc, 14);
    local.writeUInt32LE(deflated.length, 18);
    local.writeUInt32LE(entry.data.length, 22);
    local.writeUInt16LE(nameBuf.length, 26);
    local.writeUInt16LE(0, 28);
    localParts.push(local, nameBuf, deflated);

    const central = Buffer.alloc(46);
    central.writeUInt32LE(0x02014b50, 0);
    central.writeUInt16LE(0x031e, 4);
    central.writeUInt16LE(20, 6);
    central.writeUInt16LE(0, 8);
    central.writeUInt16LE(8, 10);
    central.writeUInt16LE(DOS_TIME, 12);
    central.writeUInt16LE(DOS_DATE, 14);
    central.writeUInt32LE(crc, 16);
    central.writeUInt32LE(deflated.length, 20);
    central.writeUInt32LE(entry.data.length, 24);
    central.writeUInt16LE(nameBuf.length, 28);
    central.writeUInt16LE(0, 30);
    central.writeUInt16LE(0, 32);
    central.writeUInt16LE(0, 34);
    central.writeUInt16LE(0, 36);
    central.writeUInt32LE((((0o100000 | entry.mode) << 16) >>> 0), 38);
    central.writeUInt32LE(offset, 42);
    centralParts.push(central, nameBuf);

    offset += local.length + nameBuf.length + deflated.length;
  }
  const centralBuf = Buffer.concat(centralParts);
  const eocd = Buffer.alloc(22);
  eocd.writeUInt32LE(0x06054b50, 0);
  eocd.writeUInt16LE(0, 4);
  eocd.writeUInt16LE(0, 6);
  eocd.writeUInt16LE(entries.length, 8);
  eocd.writeUInt16LE(entries.length, 10);
  eocd.writeUInt32LE(centralBuf.length, 12);
  eocd.writeUInt32LE(offset, 16);
  eocd.writeUInt16LE(0, 20);
  return Buffer.concat([...localParts, centralBuf, eocd]);
}

const zipEntries = [
  { name: 'theme/color.ini', mode: 0o644 },
  { name: 'theme/user.css', mode: 0o644 },
  { name: 'extensions/spline.js', mode: 0o644 },
  { name: 'install.sh', mode: 0o755 },
  { name: 'install.ps1', mode: 0o644 },
  { name: 'manifest.json', mode: 0o644 },
  { name: 'INSTALL.md', mode: 0o644 }
].map((entry) => ({
  ...entry,
  data: fs.readFileSync(path.join(releaseDir, entry.name))
}));
const zipBuf = buildZip(zipEntries);
const downloadDir = path.join(root, 'site', 'download');
fs.mkdirSync(downloadDir, { recursive: true });
const zipPath = path.join(downloadDir, 'spline.zip');
fs.writeFileSync(zipPath, zipBuf);
const zipHash = crypto.createHash('sha256').update(zipBuf).digest('hex');

console.log(`Release staged: ${releaseDir}`);
console.log(`Extension: ${manifest.extensionBytes} bytes (${manifest.extensionGzipBytes} bytes gzip, budget 600 KB compressed)`);
console.log(`Zip: ${zipPath}`);
console.log(`Zip bytes: ${zipBuf.length}`);
console.log(`Zip SHA-256: ${zipHash}`);
