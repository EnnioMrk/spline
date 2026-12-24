import { memo, useEffect, useRef, useState } from 'react';
import { LOGO_PATH } from '../assets';
import { DEFAULT_COVER_PALETTE, extractCoverPalette, loadImage, type CoverPalette } from './colorExtract';

const labelType: React.CSSProperties = {
  fontFamily: '"Roboto Flex", sans-serif',
  fontWeight: 760,
  fontVariationSettings: "'wght' 760, 'wdth' 122, 'opsz' 144",
  lineHeight: 0.84,
  letterSpacing: '-0.028em'
};

const numberType: React.CSSProperties = {
  fontFamily: '"Roboto Flex", sans-serif',
  fontWeight: 610,
  fontVariationSettings: "'wght' 610, 'wdth' 108, 'opsz' 144",
  lineHeight: 0.84,
  letterSpacing: '-0.02em'
};

const TILE_DIVISIONS = 13;
const MIN_TILE = 9;

function drawTileMosaic(target: HTMLCanvasElement, artwork: HTMLImageElement): boolean {
  const surface = target.getContext('2d');
  if (!surface) return false;

  const boxW = Math.max(1, Math.round(target.clientWidth || 175));
  const boxH = Math.max(1, Math.round(target.clientHeight || 175));
  const sourceW = artwork.naturalWidth || artwork.width;
  const sourceH = artwork.naturalHeight || artwork.height;
  if (sourceW === 0 || sourceH === 0) return false;

  const grab = document.createElement('canvas');
  grab.width = boxW;
  grab.height = boxH;
  const grabCtx = grab.getContext('2d', { willReadFrequently: true });
  if (!grabCtx) return false;

  // Cover-crop the artwork into the square sampling buffer.
  const ratio = sourceW / sourceH;
  const targetRatio = boxW / boxH;
  const cropW = targetRatio > ratio ? boxW : boxH * ratio;
  const cropH = targetRatio > ratio ? boxW / ratio : boxH;
  grabCtx.drawImage(artwork, (boxW - cropW) * 0.5, (boxH - cropH) * 0.5, cropW, cropH);

  let imageData: ImageData;
  try {
    imageData = grabCtx.getImageData(0, 0, boxW, boxH);
  } catch {
    return false;
  }

  const pixelRatio = Math.min(window.devicePixelRatio || 1, 2);
  target.width = Math.round(boxW * pixelRatio);
  target.height = Math.round(boxH * pixelRatio);
  surface.setTransform(pixelRatio, 0, 0, pixelRatio, 0, 0);
  surface.fillStyle = '#0e131f';
  surface.fillRect(0, 0, boxW, boxH);

  const step = Math.max(MIN_TILE, Math.round(boxW / TILE_DIVISIONS));
  const tileHalf = step * 0.48;
  const gap = Math.max(1, step * 0.08);
  const tileSide = tileHalf - gap;
  const columns = Math.floor(boxW / step);
  const rows = Math.floor(boxH / step);
  const startX = (boxW - columns * step) * 0.5 + step * 0.5;
  const startY = (boxH - rows * step) * 0.5 + step * 0.5;
  const pixels = imageData.data;

  for (let row = 0; row < rows; row++) {
    const centerY = startY + row * step;
    const rowOffset = row % 2 === 0 ? 0 : step * 0.5;
    const sampleY = Math.max(0, Math.min(boxH - 1, Math.floor(centerY)));
    for (let column = 0; column < columns; column++) {
      const centerX = startX + column * step + rowOffset;
      if (centerX > boxW + step * 0.5) continue;
      const sampleX = Math.max(0, Math.min(boxW - 1, Math.floor(centerX)));
      const offset = (sampleY * boxW + sampleX) * 4;
      const red = pixels[offset] ?? 0;
      const green = pixels[offset + 1] ?? 0;
      const blue = pixels[offset + 2] ?? 0;
      const brightness = (red * 0.299 + green * 0.587 + blue * 0.114) / 255;

      surface.save();
      surface.translate(centerX, centerY);
      surface.rotate(Math.PI / 4);
      surface.globalAlpha = 0.72 + brightness * 0.28;
      surface.fillStyle = `rgb(${Math.min(255, Math.round(red * 1.04))},${Math.min(255, Math.round(green * 1.04))},${Math.min(255, Math.round(blue * 1.04))})`;
      surface.fillRect(-tileSide, -tileSide, tileSide * 2, tileSide * 2);
      surface.globalAlpha = 0.22;
      surface.fillStyle = brightness > 0.5 ? '#ffffff' : '#050812';
      surface.fillRect(-tileSide, -tileSide, tileSide * 2, Math.max(1.2, tileSide * 0.42));
      surface.restore();
    }
  }

  const glaze = surface.createLinearGradient(0, 0, boxW, boxH);
  glaze.addColorStop(0, 'rgba(5, 8, 18, 0.06)');
  glaze.addColorStop(0.6, 'rgba(49, 87, 255, 0.08)');
  glaze.addColorStop(1, 'rgba(5, 8, 18, 0.34)');
  surface.fillStyle = glaze;
  surface.fillRect(0, 0, boxW, boxH);
  return true;
}

export interface DailyMixCoverProps {
  coverUrl?: string;
  mixNumber: string | number;
  imageLoaded: boolean;
  onLoad?: () => void;
}

export const DailyMixCover = memo(function DailyMixCover({ coverUrl, mixNumber, imageLoaded, onLoad }: DailyMixCoverProps) {
  const mosaicCanvas = useRef<HTMLCanvasElement | null>(null);
  const [mosaicVisible, setMosaicVisible] = useState(false);
  const [fluid, setFluid] = useState<CoverPalette>(DEFAULT_COVER_PALETTE);

  useEffect(() => {
    let cancelled = false;
    setMosaicVisible(false);
    if (!coverUrl) return;
    void loadImage(coverUrl).then((artwork) => {
      if (cancelled || !artwork) return;
      setFluid(extractCoverPalette(artwork));
      const canvas = mosaicCanvas.current;
      if (!canvas) return;
      const drawn = drawTileMosaic(canvas, artwork);
      if (!cancelled) setMosaicVisible(drawn);
    });
    return () => { cancelled = true; };
  }, [coverUrl]);

  const ready = Boolean(coverUrl && (imageLoaded || mosaicVisible));
  return (
    <div className={`sp-mix-cover ${ready ? '' : 'is-empty'}`}>
      {coverUrl ? (
        <img
          src={coverUrl}
          alt="Mix cover"
          className={`sp-mix-cover-img ${imageLoaded && !mosaicVisible ? 'is-visible' : ''}`}
          draggable={false}
          onLoad={onLoad}
        />
      ) : null}
      <canvas ref={mosaicCanvas} aria-hidden="true" className={`sp-mix-cover-canvas ${mosaicVisible ? 'is-visible' : ''}`} />
      <div className="sp-mix-cover-tint" style={{ background: `linear-gradient(135deg, ${fluid.color1} 0%, rgba(5, 8, 18, 0.08) 58%, rgba(5, 8, 18, 0.3) 100%)` }} />
      <svg viewBox="0 0 24 24" className="sp-mix-cover-logo" style={{ fill: fluid.logoColor }}>
        <path d={LOGO_PATH} />
      </svg>
      <div className="sp-mix-cover-label" style={labelType}><span>MIX</span></div>
      <span className="sp-mix-cover-number" style={numberType}>{mixNumber}</span>
    </div>
  );
});

export default DailyMixCover;
