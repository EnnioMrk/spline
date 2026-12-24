import { useEffect, useState } from 'react';

export interface CoverPalette { color1: string; color2: string; logoColor: string; }
export interface BannerColors { dark: string; light: string; }

export const DEFAULT_COVER_PALETTE: CoverPalette = {
  color1: 'rgb(20, 22, 28)',
  color2: 'rgb(120, 140, 175)',
  logoColor: 'rgb(235, 242, 250)'
};

interface Hsl { h: number; s: number; l: number; }
interface Sample { r: number; g: number; b: number; h: number; s: number; l: number; }

const SAMPLE_SIZE = 56;
const FLUID_BINS = 18;
const BANNER_BINS = 24;
const fluidCache = new WeakMap<HTMLImageElement, CoverPalette>();
const bannerCache = new WeakMap<HTMLImageElement, [number, number, number] | null>();

export function rgbToHsl(r: number, g: number, b: number): [number, number, number] {
  const red = r / 255;
  const green = g / 255;
  const blue = b / 255;
  const high = Math.max(red, green, blue);
  const low = Math.min(red, green, blue);
  const chroma = high - low;
  const lightness = (high + low) * 0.5;
  if (chroma === 0) return [0, 0, lightness];
  const saturation = chroma / (1 - Math.abs(lightness * 2 - 1));
  let sector = 0;
  if (high === red) sector = ((green - blue) / chroma + 6) % 6;
  else if (high === green) sector = (blue - red) / chroma + 2;
  else sector = (red - green) / chroma + 4;
  return [sector / 6, saturation, lightness];
}

export function hslToRgb(h: number, s: number, l: number): [number, number, number] {
  const hue = ((h % 1) + 1) % 1;
  const saturation = Math.min(Math.max(s, 0), 1);
  const lightness = Math.min(Math.max(l, 0), 1);
  if (saturation === 0) {
    const neutral = Math.round(lightness * 255);
    return [neutral, neutral, neutral];
  }
  const chroma = (1 - Math.abs(lightness * 2 - 1)) * saturation;
  const segment = hue * 6;
  const secondary = chroma * (1 - Math.abs((segment % 2) - 1));
  let red = 0;
  let green = 0;
  let blue = 0;
  if (segment < 1) { red = chroma; green = secondary; }
  else if (segment < 2) { red = secondary; green = chroma; }
  else if (segment < 3) { green = chroma; blue = secondary; }
  else if (segment < 4) { green = secondary; blue = chroma; }
  else if (segment < 5) { red = secondary; blue = chroma; }
  else { red = chroma; blue = secondary; }
  const offset = lightness - chroma * 0.5;
  return [
    Math.round((red + offset) * 255),
    Math.round((green + offset) * 255),
    Math.round((blue + offset) * 255)
  ];
}

function cssRgb(rgb: [number, number, number] | number[]): string {
  return `rgb(${Math.round(rgb[0] ?? 0)}, ${Math.round(rgb[1] ?? 0)}, ${Math.round(rgb[2] ?? 0)})`;
}

export function loadImage(url: string): Promise<HTMLImageElement | null> {
  return new Promise((resolve) => {
    if (!url) { resolve(null); return; }
    const img = new Image();
    try { img.crossOrigin = 'anonymous'; } catch {}
    img.onload = () => resolve(img);
    img.onerror = () => {
      if (img.crossOrigin) {
        const retry = new Image();
        retry.onload = () => resolve(retry);
        retry.onerror = () => resolve(null);
        retry.src = url;
        return;
      }
      resolve(null);
    };
    img.src = url;
  });
}

function samplePixels(img: HTMLImageElement, size: number): Sample[] | null {
  try {
    const canvas = document.createElement('canvas');
    canvas.width = size;
    canvas.height = size;
    const ctx = canvas.getContext('2d', { willReadFrequently: true });
    if (!ctx) return null;
    ctx.drawImage(img, 0, 0, size, size);
    const pixels = ctx.getImageData(0, 0, size, size).data;
    const out: Sample[] = [];
    const step = pixels.length > 4 * 2500 ? 8 : 4;
    for (let offset = 0; offset < pixels.length; offset += step) {
      if ((pixels[offset + 3] ?? 0) < 128) continue;
      const r = pixels[offset] ?? 0;
      const g = pixels[offset + 1] ?? 0;
      const b = pixels[offset + 2] ?? 0;
      const [h, s, l] = rgbToHsl(r, g, b);
      out.push({ r, g, b, h, s, l });
    }
    return out.length ? out : null;
  } catch {
    return null;
  }
}

interface Cluster {
  hueX: number;
  hueY: number;
  sat: number;
  weight: number;
  count: number;
}

function buildHueClusters(samples: Sample[], bins: number, chromaFloor: number, lightFloor: number, lightCeiling: number): Cluster[] {
  const clusters: Cluster[] = Array.from({ length: bins }, () => ({ hueX: 0, hueY: 0, sat: 0, weight: 0, count: 0 }));
  const angle = Math.PI * 2;
  for (const p of samples) {
    if (p.s < chromaFloor || p.l < lightFloor || p.l > lightCeiling) continue;
    // Mid-lightness and strong chroma pixels matter most for color extraction.
    const weight = p.s * (1 - Math.abs(p.l - 0.5) * 1.4);
    if (weight <= 0) continue;
    const idx = Math.min(bins - 1, Math.floor(p.h * bins));
    const c = clusters[idx]!;
    c.hueX += Math.cos(p.h * angle) * weight;
    c.hueY += Math.sin(p.h * angle) * weight;
    c.sat += p.s * weight;
    c.weight += weight;
    c.count += 1;
  }
  return clusters;
}

function clusterScore(clusters: Cluster[], index: number): number {
  const n = clusters.length;
  const self = clusters[index]!;
  const left = clusters[(index + n - 1) % n]!;
  const right = clusters[(index + 1) % n]!;
  return self.weight + 0.35 * (left.weight + right.weight);
}

function strongestCluster(clusters: Cluster[]): number {
  let best = -1;
  let bestScore = 0;
  for (let i = 0; i < clusters.length; i++) {
    const score = clusterScore(clusters, i);
    if (score > bestScore) {
      bestScore = score;
      best = i;
    }
  }
  return best;
}

function secondCluster(clusters: Cluster[], exclude: number, minWeightRatio: number): number {
  const n = clusters.length;
  const threshold = (clusters[exclude]?.weight ?? 0) * minWeightRatio;
  let best = -1;
  let bestScore = 0;
  for (let i = 0; i < n; i++) {
    if (i === exclude) continue;
    const dist = Math.min(Math.abs(i - exclude), n - Math.abs(i - exclude));
    if (dist < 2) continue;
    if ((clusters[i]?.weight ?? 0) < threshold) continue;
    const score = clusterScore(clusters, i);
    if (score > bestScore) {
      bestScore = score;
      best = i;
    }
  }
  return best;
}

function clusterHsl(clusters: Cluster[], index: number): { h: number; s: number } {
  const c = clusters[index]!;
  const h = (Math.atan2(c.hueY, c.hueX) / (Math.PI * 2) + 1) % 1;
  const s = c.weight > 0 ? c.sat / c.weight : 0;
  return { h, s };
}

function neutralFallback(samples: Sample[]): CoverPalette {
  let darkR = 0, darkG = 0, darkB = 0, darkN = 0;
  let brightR = 0, brightG = 0, brightB = 0, brightN = 0;
  for (const p of samples) {
    if (p.l < 0.25) {
      darkR += p.r; darkG += p.g; darkB += p.b; darkN++;
    } else if (p.l > 0.65) {
      brightR += p.r; brightG += p.g; brightB += p.b; brightN++;
    }
  }
  const dark = darkN
    ? [Math.min(Math.round(darkR / darkN), 30), Math.min(Math.round(darkG / darkN), 30), Math.min(Math.round(darkB / darkN), 34)]
    : [18, 20, 24];
  const bright = brightN
    ? [Math.max(Math.round(brightR / brightN), 180), Math.max(Math.round(brightG / brightN), 185), Math.max(Math.round(brightB / brightN), 195)]
    : [190, 200, 215];
  return {
    color1: cssRgb(dark),
    color2: cssRgb(bright),
    logoColor: 'rgb(235, 242, 250)'
  };
}

export function extractCoverPalette(img: HTMLImageElement): CoverPalette {
  const cached = fluidCache.get(img);
  if (cached) return cached;
  try {
    const samples = samplePixels(img, SAMPLE_SIZE);
    if (!samples) {
      fluidCache.set(img, DEFAULT_COVER_PALETTE);
      return DEFAULT_COVER_PALETTE;
    }
    const colored = samples.filter((p) => p.s >= 0.16 && p.l >= 0.12 && p.l <= 0.88).length;
    if (colored / samples.length < 0.06) {
      const neutral = neutralFallback(samples);
      fluidCache.set(img, neutral);
      return neutral;
    }
    const clusters = buildHueClusters(samples, FLUID_BINS, 0.16, 0.12, 0.88);
    const primary = strongestCluster(clusters);
    if (primary === -1) {
      fluidCache.set(img, DEFAULT_COVER_PALETTE);
      return DEFAULT_COVER_PALETTE;
    }
    const main = clusterHsl(clusters, primary);
    const lightRgb = hslToRgb(main.h, Math.min(main.s * 1.1, 0.92), 0.54);
    const logoRgb = hslToRgb(main.h, Math.min(main.s * 0.65, 0.42), 0.9);
    const secondary = secondCluster(clusters, primary, 0.2);
    const darkHsl = secondary !== -1
      ? clusterHsl(clusters, secondary)
      : { h: main.h, s: Math.max(main.s * 0.85, 0.35) };
    const darkRgb = hslToRgb(darkHsl.h, Math.min(Math.max(darkHsl.s * 0.85, 0.35), 0.9), 0.24);
    const result: CoverPalette = {
      color1: cssRgb(darkRgb),
      color2: cssRgb(lightRgb),
      logoColor: cssRgb(logoRgb)
    };
    fluidCache.set(img, result);
    return result;
  } catch {
    return DEFAULT_COVER_PALETTE;
  }
}

export function extractBannerRgb(img: HTMLImageElement): [number, number, number] | null {
  if (bannerCache.has(img)) return bannerCache.get(img) ?? null;
  try {
    const samples = samplePixels(img, 48);
    if (!samples) {
      bannerCache.set(img, null);
      return null;
    }
    const colored = samples.filter((p) => p.s >= 0.2 && p.l >= 0.1 && p.l <= 0.9).length;
    if (colored / samples.length < 0.06) {
      const neutral = hslToRgb(0, 0, 0.22);
      bannerCache.set(img, neutral);
      return neutral;
    }
    const clusters = buildHueClusters(samples, BANNER_BINS, 0.2, 0.1, 0.9);
    const primary = strongestCluster(clusters);
    if (primary === -1) {
      const neutral = hslToRgb(0, 0, 0.22);
      bannerCache.set(img, neutral);
      return neutral;
    }
    const main = clusterHsl(clusters, primary);
    const deep = hslToRgb(main.h, Math.min(Math.max(main.s * 1.15, 0.5), 0.8), 0.27);
    bannerCache.set(img, deep);
    return deep;
  } catch {
    return null;
  }
}

export function lightBannerRgb(deep: [number, number, number]): [number, number, number] {
  const [h, s] = rgbToHsl(deep[0], deep[1], deep[2]);
  return hslToRgb(h, Math.min(s, 0.6) * 0.85, 0.84);
}

export function useBannerColors(url: string | undefined) {
  const [colors, setColors] = useState<BannerColors | null>(null);
  useEffect(() => {
    let alive = true;
    setColors(null);
    if (!url) return;
    loadImage(url).then((img) => {
      if (!alive || !img) return;
      const rgb = extractBannerRgb(img);
      if (!rgb) return;
      setColors({
        dark: cssRgb(rgb),
        light: cssRgb(lightBannerRgb(rgb))
      });
    });
    return () => { alive = false; };
  }, [url]);
  return colors;
}
