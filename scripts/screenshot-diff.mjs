#!/usr/bin/env node
// Capture deterministic harness screenshots with headless Chromium and compare PNGs per channel.
// Usage:
//   node scripts/screenshot-diff.mjs capture --out test/artifacts/screenshots [--url http://127.0.0.1:4174] [--sizes 1200x780,1100x705,1920x1080] [--themes dark,light] [--states demo,worst]
//   node scripts/screenshot-diff.mjs diff --reference test/reference --actual test/artifacts/screenshots --out test/artifacts/visual-report.json [--tolerance 8] [--threshold 0.5]
// Capture starts `vite preview` from dist/harness when --url is omitted.
import { spawn, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import zlib from 'node:zlib';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const args = process.argv.slice(2);
const mode = args[0];

function opt(name, fallback) {
  const i = args.indexOf('--' + name);
  return i >= 0 && args[i + 1] ? args[i + 1] : fallback;
}
const hasFlag = (name) => args.includes('--' + name);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function chromiumBinary() {
  const candidates = [process.env.CHROMIUM_PATH, 'chromium', 'chromium-browser', 'google-chrome', 'google-chrome-stable'].filter(Boolean);
  for (const c of candidates) {
    const res = spawnSync(c, ['--version'], { stdio: 'ignore', shell: process.platform === 'win32' });
    if (res.status === 0) return c;
  }
  return null;
}

async function capture() {
  const outDir = path.resolve(root, opt('out', 'test/artifacts/screenshots'));
  const sizes = opt('sizes', '1200x780,1100x705,1920x1080').split(',').map((s) => s.split('x').map(Number));
  const themes = opt('themes', 'dark,light').split(',');
  const states = opt('states', 'demo,worst').split(',');
  let url = opt('url', '');
  const chromium = chromiumBinary();
  if (!chromium) { console.error('Chromium was not found. Set CHROMIUM_PATH.'); process.exit(1); }
  let server = null;
  try {
    if (!url) {
      const port = Number(opt('port', '4188'));
      url = `http://127.0.0.1:${port}/`;
      server = spawn(process.platform === 'win32' ? 'npx.cmd' : 'npx', ['vite', 'preview', '--port', String(port), '--host', '127.0.0.1', '--strictPort'], { cwd: root, stdio: 'ignore', shell: process.platform === 'win32' });
      let up = false;
      for (let i = 0; i < 40; i++) {
        try { const r = await fetch(url); if (r.ok) { up = true; break; } } catch {}
        await sleep(200);
      }
      if (!up) throw new Error('vite preview did not start');
    }
    fs.mkdirSync(outDir, { recursive: true });
    for (const state of states) {
      for (const theme of themes) {
        for (const [w, h] of sizes) {
          const file = path.join(outDir, `${state}-${theme}-${w}x${h}.png`);
          const query = `?clean=1&theme=${theme}${state === 'worst' ? '&case=worst' : ''}`;
          const res = spawnSync(chromium, [
            '--headless=new', '--no-sandbox', '--disable-gpu', '--disable-dev-shm-usage',
            '--hide-scrollbars', `--window-size=${w},${h}`, '--virtual-time-budget=5000',
            `--screenshot=${file}`, url + query
          ], { stdio: 'ignore', timeout: 60000 });
          if (!fs.existsSync(file)) console.warn('Capture failed:', file);
          else console.log('Captured', path.relative(root, file));
        }
      }
    }
  } finally {
    if (server) server.kill();
  }
}

function readPng(file) {
  const buf = fs.readFileSync(file);
  const sig = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);
  if (!buf.subarray(0, 8).equals(sig)) throw new Error('Not a PNG: ' + file);
  let offset = 8;
  let width = 0, height = 0, bitDepth = 0, colorType = 0, interlace = 0;
  const idat = [];
  while (offset < buf.length) {
    const len = buf.readUInt32BE(offset);
    const type = buf.toString('ascii', offset + 4, offset + 8);
    const data = buf.subarray(offset + 8, offset + 8 + len);
    offset += 12 + len;
    if (type === 'IHDR') {
      width = data.readUInt32BE(0); height = data.readUInt32BE(4);
      bitDepth = data[8]; colorType = data[9]; interlace = data[12];
    } else if (type === 'IDAT') {
      idat.push(data);
    } else if (type === 'IEND') break;
  }
  if (bitDepth !== 8 || interlace !== 0 || (colorType !== 2 && colorType !== 6)) {
    throw new Error(`Unsupported PNG format (bitDepth=${bitDepth}, colorType=${colorType}, interlace=${interlace}) in ${file}`);
  }
  const bpp = colorType === 6 ? 4 : 3;
  const raw = zlib.inflateSync(Buffer.concat(idat));
  const stride = width * bpp;
  const out = Buffer.alloc(width * height * 4);
  const prev = Buffer.alloc(stride);
  const cur = Buffer.alloc(stride);
  let pos = 0;
  for (let y = 0; y < height; y++) {
    const filter = raw[pos++];
    raw.copy(cur, 0, pos, pos + stride);
    pos += stride;
    for (let x = 0; x < stride; x++) {
      const a = x >= bpp ? cur[x - bpp] : 0;
      const b = prev[x];
      const c = x >= bpp ? prev[x - bpp] : 0;
      let v = cur[x];
      if (filter === 1) v = (v + a) & 255;
      else if (filter === 2) v = (v + b) & 255;
      else if (filter === 3) v = (v + Math.floor((a + b) / 2)) & 255;
      else if (filter === 4) {
        const p = a + b - c;
        const pa = Math.abs(p - a), pb = Math.abs(p - b), pc = Math.abs(p - c);
        const pr = pa <= pb && pa <= pc ? a : pb <= pc ? b : c;
        v = (v + pr) & 255;
      }
      cur[x] = v;
    }
    for (let x = 0; x < width; x++) {
      const si = x * bpp;
      const di = (y * width + x) * 4;
      out[di] = cur[si];
      out[di + 1] = cur[si + 1];
      out[di + 2] = cur[si + 2];
      out[di + 3] = bpp === 4 ? cur[si + 3] : 255;
    }
    cur.copy(prev);
  }
  return { width, height, data: out };
}

function diff() {
  const refDir = path.resolve(root, opt('reference', 'test/reference'));
  const actDir = path.resolve(root, opt('actual', 'test/artifacts/screenshots'));
  const outFile = path.resolve(root, opt('out', 'test/artifacts/visual-report.json'));
  const tolerance = Number(opt('tolerance', '8'));
  const threshold = Number(opt('threshold', '0.5'));
  if (!fs.existsSync(refDir)) {
    console.error('Reference directory does not exist:', refDir);
    console.error('Reference captures are not included in this local personal-use build. No diff was run.');
    process.exit(2);
  }
  fs.mkdirSync(path.dirname(outFile), { recursive: true });
  const rows = [];
  const files = fs.readdirSync(actDir).filter((f) => f.endsWith('.png'));
  let failed = 0;
  for (const file of files) {
    const refFile = path.join(refDir, file);
    const actFile = path.join(actDir, file);
    if (!fs.existsSync(refFile)) {
      rows.push({ file, status: 'missing-reference', percent: 100 });
      failed++;
      continue;
    }
    try {
      const a = readPng(refFile);
      const b = readPng(actFile);
      if (a.width !== b.width || a.height !== b.height) {
        rows.push({ file, status: 'size-mismatch', reference: [a.width, a.height], actual: [b.width, b.height], percent: 100 });
        failed++;
        continue;
      }
      let differing = 0;
      const total = a.width * a.height;
      for (let i = 0; i < total * 4; i += 4) {
        if (Math.abs(a.data[i] - b.data[i]) > tolerance || Math.abs(a.data[i + 1] - b.data[i + 1]) > tolerance || Math.abs(a.data[i + 2] - b.data[i + 2]) > tolerance || Math.abs(a.data[i + 3] - b.data[i + 3]) > tolerance) differing++;
      }
      const percent = Number(((differing / total) * 100).toFixed(4));
      const pass = percent <= threshold;
      rows.push({ file, status: pass ? 'pass' : 'fail', width: a.width, height: a.height, differingPixels: differing, totalPixels: total, percent, tolerance, threshold });
      if (!pass) failed++;
    } catch (e) {
      rows.push({ file, status: 'error', error: e.message, percent: 100 });
      failed++;
    }
  }
  const report = { generatedAt: new Date().toISOString(), referenceDir: path.relative(root, refDir), actualDir: path.relative(root, actDir), tolerance, threshold, rows, failed };
  fs.writeFileSync(outFile, JSON.stringify(report, null, 2) + '\n');
  console.log(`Compared ${rows.length} images. Failed: ${failed}. Report: ${path.relative(root, outFile)}`);
  process.exit(failed ? 1 : 0);
}

if (mode === 'capture') await capture();
else if (mode === 'diff') diff();
else {
  console.error('Usage: screenshot-diff.mjs capture|diff [options]');
  process.exit(1);
}
