import type { PageMetrics, PdfRect, ViewMode } from './types';

export interface NormalizedBox {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

export function nativeRotationDeg(rot: PageMetrics['rotation']): number {
  if (rot === 'Deg90') return 90;
  if (rot === 'Deg180') return 180;
  if (rot === 'Deg270') return 270;
  return 0;
}

export function effectiveBox(metric: PageMetrics): PdfRect {
  const left = Math.max(metric.media_box.left, metric.crop_box.left);
  const bottom = Math.max(metric.media_box.bottom, metric.crop_box.bottom);
  const right = Math.min(metric.media_box.right, metric.crop_box.right);
  const top = Math.min(metric.media_box.top, metric.crop_box.top);
  if (right > left && top > bottom) {
    return { left, bottom, right, top };
  }
  return metric.media_box;
}

function effectiveBaseDimensions(
  metric: PageMetrics,
  viewRot: number,
): { baseW: number; baseH: number } {
  const box = effectiveBox(metric);
  const rawW = Math.max(1, (box.right - box.left) * metric.user_unit);
  const rawH = Math.max(1, (box.top - box.bottom) * metric.user_unit);
  const totalRot = (nativeRotationDeg(metric.rotation) + viewRot) % 360;
  const swap = totalRot === 90 || totalRot === 270;
  return { baseW: swap ? rawH : rawW, baseH: swap ? rawW : rawH };
}

function getClampedDpr(): number {
  if (typeof window !== 'undefined' && Number.isFinite(window.devicePixelRatio)) {
    return Math.min(2.5, Math.max(1, window.devicePixelRatio));
  }
  return 1;
}

export function computeRenderDpi(zoom: number): number {
  const dpr = getClampedDpr();
  return Math.min(360, Math.max(96, Math.round(120 * zoom * dpr)));
}

export function computeEffectiveScalePct(
  displayWidthPx: number,
  metric: PageMetrics,
  viewRot: number,
): number {
  const { baseW } = effectiveBaseDimensions(metric, viewRot);
  const actualWidthPx = baseW * (96 / 72);
  return Math.max(1, Math.round((displayWidthPx / actualWidthPx) * 100));
}

export function computeDisplayRenderDpi(
  displayWidthPx: number,
  metric: PageMetrics,
  viewRot: number,
): number {
  const { baseW } = effectiveBaseDimensions(metric, viewRot);
  const dpr = getClampedDpr();
  const cssDpi = (displayWidthPx / baseW) * 72;
  return Math.min(360, Math.max(96, Math.round(cssDpi * dpr)));
}

export function computePageDisplaySize(
  metric: PageMetrics,
  viewRot: number,
  zoom: number,
  containerW: number,
  containerH = 760,
  viewMode: ViewMode = 'fit-width',
): { w: number; h: number } {
  const { baseW, baseH } = effectiveBaseDimensions(metric, viewRot);

  if (viewMode === 'actual') {
    const scale = (96 / 72) * zoom;
    return { w: Math.round(baseW * scale), h: Math.round(baseH * scale) };
  }

  if (viewMode === 'two-page') {
    const availW = Math.max(180, (containerW - 72) / 2);
    const fitW = availW / baseW;
    return { w: Math.round(baseW * fitW * zoom), h: Math.round(baseH * fitW * zoom) };
  }

  const availW = Math.max(240, containerW - 48);
  const fitWidthScale = availW / baseW;
  if (viewMode === 'fit-page') {
    const availH = Math.max(240, containerH - 44);
    const fitPageScale = Math.min(fitWidthScale, availH / baseH);
    return { w: Math.round(baseW * fitPageScale * zoom), h: Math.round(baseH * fitPageScale * zoom) };
  }

  return {
    w: Math.round(baseW * fitWidthScale * zoom),
    h: Math.round(baseH * fitWidthScale * zoom),
  };
}

export function projectPdfRectToNormalized(
  rect: PdfRect,
  box: PdfRect,
  rotDeg: number,
): NormalizedBox {
  const pageW = Math.max(1, box.right - box.left);
  const pageH = Math.max(1, box.top - box.bottom);
  const nx0 = (rect.left - box.left) / pageW;
  const nx1 = (rect.right - box.left) / pageW;
  const ny0 = (box.top - rect.top) / pageH;
  const ny1 = (box.top - rect.bottom) / pageH;
  if (rotDeg === 90) {
    return { left: 1 - ny1, top: nx0, right: 1 - ny0, bottom: nx1 };
  }
  if (rotDeg === 180) {
    return { left: 1 - nx1, top: 1 - ny1, right: 1 - nx0, bottom: 1 - ny0 };
  }
  if (rotDeg === 270) {
    return { left: ny0, top: 1 - nx1, right: ny1, bottom: 1 - nx0 };
  }
  return { left: nx0, top: ny0, right: nx1, bottom: ny1 };
}

/** Convert a normalized CSS selection box `[0..1]` back into bottom-left PDF coordinates. */
export function normalizedBoxToPdfRect(
  norm: NormalizedBox,
  box: PdfRect,
  rotDeg: number,
): PdfRect {
  const w = Math.max(1, box.right - box.left);
  const h = Math.max(1, box.top - box.bottom);
  const l = Math.min(norm.left, norm.right);
  const r = Math.max(norm.left, norm.right);
  const t = Math.min(norm.top, norm.bottom);
  const b = Math.max(norm.top, norm.bottom);

  let nx0 = l;
  let nx1 = r;
  let ny0 = t;
  let ny1 = b;
  if (rotDeg === 90) {
    nx0 = t;
    nx1 = b;
    ny0 = 1 - r;
    ny1 = 1 - l;
  } else if (rotDeg === 180) {
    nx0 = 1 - r;
    nx1 = 1 - l;
    ny0 = 1 - b;
    ny1 = 1 - t;
  } else if (rotDeg === 270) {
    nx0 = 1 - b;
    nx1 = 1 - t;
    ny0 = l;
    ny1 = r;
  }
  return {
    left: box.left + nx0 * w,
    right: box.left + nx1 * w,
    top: box.top - ny0 * h,
    bottom: box.top - ny1 * h,
  };
}

/** Validate 1-based print page-range expression (empty or "all", or e.g. "1-3, 5"). */
export function validatePageRangeSpec(spec: string, pageCount: number): boolean {
  const trimmed = spec.trim().toLowerCase();
  if (!trimmed || trimmed === 'all') return true;
  if (pageCount <= 0) return false;
  const parts = trimmed.split(',');
  for (const raw of parts) {
    const token = raw.trim();
    if (!token) return false;
    const dash = token.indexOf('-');
    if (dash < 0) {
      if (!/^\d+$/.test(token)) return false;
      const n = Number(token);
      if (n < 1 || n > pageCount) return false;
    } else {
      const aStr = token.slice(0, dash).trim();
      const bStr = token.slice(dash + 1).trim();
      if (!/^\d+$/.test(aStr) || !/^\d+$/.test(bStr)) return false;
      const a = Number(aStr);
      const b = Number(bStr);
      if (a < 1 || b < a || b > pageCount) return false;
    }
  }
  return true;
}

/** Insert `key -> value` into a shallow copy of `cache`, evicting oldest keys beyond `limit`. */
export function upsertBoundedCache<T>(
  cache: Record<string, T>,
  key: string,
  value: T,
  limit = 16,
): Record<string, T> {
  const next: Record<string, T> = { ...cache };
  delete next[key];
  const keys = Object.keys(next);
  while (keys.length >= limit) {
    const oldest = keys.shift();
    if (oldest !== undefined) delete next[oldest];
  }
  next[key] = value;
  return next;
}
