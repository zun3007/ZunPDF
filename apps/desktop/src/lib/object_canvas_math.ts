import { dataUrlToPngBytes } from './ipc_office';
import type { AnnotationKind, PageMetrics, PdfRect } from './types';
import {
  nativeRotationDeg,
  normalizedBoxToPdfRect,
  projectPdfRectToNormalized,
  type NormalizedBox,
} from './viewport_math';

export type ResizeCorner = 'nw' | 'ne' | 'sw' | 'se';

export function tupleToPdfRect(r: [number, number, number, number]): PdfRect {
  return { left: r[0], bottom: r[1], right: r[2], top: r[3] };
}

export function pdfRectToTuple(r: PdfRect): [number, number, number, number] {
  return [r.left, r.bottom, r.right, r.top];
}

export function clampNormalizedBox(b: NormalizedBox, minSpan = 0.02): NormalizedBox {
  const left = Math.max(0, Math.min(1 - minSpan, b.left));
  const top = Math.max(0, Math.min(1 - minSpan, b.top));
  const right = Math.max(left + minSpan, Math.min(1, b.right));
  const bottom = Math.max(top + minSpan, Math.min(1, b.bottom));
  return { left, top, right, bottom };
}

export function applyNormalizedDrag(
  orig: NormalizedBox,
  dx: number,
  dy: number,
): NormalizedBox {
  const w = orig.right - orig.left;
  const h = orig.bottom - orig.top;
  const left = Math.max(0, Math.min(1 - w, orig.left + dx));
  const top = Math.max(0, Math.min(1 - h, orig.top + dy));
  return { left, top, right: left + w, bottom: top + h };
}

export function applyNormalizedResize(
  orig: NormalizedBox,
  corner: ResizeCorner,
  dx: number,
  dy: number,
  proportional: boolean,
  minSpan = 0.025,
): NormalizedBox {
  let { left, top, right, bottom } = orig;
  if (corner === 'nw' || corner === 'sw') left = Math.min(right - minSpan, Math.max(0, left + dx));
  if (corner === 'ne' || corner === 'se') right = Math.max(left + minSpan, Math.min(1, right + dx));
  if (corner === 'nw' || corner === 'ne') top = Math.min(bottom - minSpan, Math.max(0, top + dy));
  if (corner === 'sw' || corner === 'se') bottom = Math.max(top + minSpan, Math.min(1, bottom + dy));

  if (proportional) {
    const origW = Math.max(0.01, orig.right - orig.left);
    const origH = Math.max(0.01, orig.bottom - orig.top);
    const ratio = origH / origW;
    const wFromX = right - left;
    const hFromY = bottom - top;
    const maxW = corner === 'nw' || corner === 'sw' ? right : 1 - left;
    const maxH = corner === 'nw' || corner === 'ne' ? bottom : 1 - top;
    let nextW = Math.abs(dy) > Math.abs(dx) ? hFromY / ratio : wFromX;
    nextW = Math.max(minSpan, Math.min(maxW, maxH / ratio, nextW));
    const nextH = nextW * ratio;
    if (corner === 'nw' || corner === 'sw') left = right - nextW;
    else right = left + nextW;
    if (corner === 'nw' || corner === 'ne') top = bottom - nextH;
    else bottom = top + nextH;
  }
  return clampNormalizedBox({ left, top, right, bottom }, minSpan);
}

export function computeUpdatedPdfRectTuple(
  origRect: [number, number, number, number],
  box: PdfRect,
  totalRot: number,
  mode: 'move' | ResizeCorner,
  dxNorm: number,
  dyNorm: number,
  proportional: boolean,
  minSpan = 0.025,
): [number, number, number, number] {
  const norm = projectPdfRectToNormalized(tupleToPdfRect(origRect), box, totalRot);
  const nextNorm =
    mode === 'move'
      ? applyNormalizedDrag(norm, dxNorm, dyNorm)
      : applyNormalizedResize(norm, mode, dxNorm, dyNorm, proportional, minSpan);
  return pdfRectToTuple(normalizedBoxToPdfRect(nextNorm, box, totalRot));
}

export function annotationBackgroundCss(kind: AnnotationKind, rgb: [number, number, number]): string {
  const c = `${rgb[0]}, ${rgb[1]}, ${rgb[2]}`;
  if (kind === 'Highlight') return `rgba(${c}, 0.34)`;
  if (kind === 'Underline' || kind === 'Strikethrough' || kind === 'Rectangle') return 'transparent';
  if (kind === 'FreeText') return 'rgba(255, 252, 232, 0.92)';
  return `rgba(${c}, 0.18)`;
}

export function pageTotalRotationDeg(
  metrics: PageMetrics[],
  pageIndex: number,
  viewRotation: number,
): number {
  const m = metrics[pageIndex];
  return ((m ? nativeRotationDeg(m.rotation) : 0) + viewRotation) % 360;
}

export function rotateRectAroundCenter90(
  rect: [number, number, number, number],
  deltaDeg: number,
): [number, number, number, number] {
  const normDeg = ((Math.round(deltaDeg) % 360) + 360) % 360;
  if (normDeg !== 90 && normDeg !== 270) return rect;
  const cx = (rect[0] + rect[2]) * 0.5;
  const cy = (rect[1] + rect[3]) * 0.5;
  const hw = Math.abs(rect[2] - rect[0]) * 0.5;
  const hh = Math.abs(rect[3] - rect[1]) * 0.5;
  return [cx - hh, cy - hw, cx + hh, cy + hw];
}

export async function rotateDataUrlPngBytes(
  dataUrl: string,
  rotationDeg: number,
): Promise<Uint8Array> {
  const deg = ((rotationDeg % 360) + 360) % 360;
  if (deg === 0 || typeof document === 'undefined') {
    return dataUrlToPngBytes(dataUrl);
  }
  const img = await new Promise<HTMLImageElement>((resolve, reject) => {
    const el = new Image();
    el.onload = () => resolve(el);
    el.onerror = () => reject(new Error('Failed to load stamp image for rotation'));
    el.src = dataUrl;
  });
  const w = Math.max(1, img.naturalWidth || img.width);
  const h = Math.max(1, img.naturalHeight || img.height);
  const rad = (deg * Math.PI) / 180;
  const cos = Math.abs(Math.cos(rad));
  const sin = Math.abs(Math.sin(rad));
  const outW = Math.max(1, Math.round(w * cos + h * sin));
  const outH = Math.max(1, Math.round(h * cos + w * sin));
  const canvas = document.createElement('canvas');
  canvas.width = outW;
  canvas.height = outH;
  const ctx = canvas.getContext('2d');
  if (!ctx) return dataUrlToPngBytes(dataUrl);
  ctx.clearRect(0, 0, outW, outH);
  ctx.translate(outW * 0.5, outH * 0.5);
  ctx.rotate(rad);
  ctx.drawImage(img, -w * 0.5, -h * 0.5, w, h);
  return dataUrlToPngBytes(canvas.toDataURL('image/png'));
}
