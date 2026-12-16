import { makeManualEditBlock } from './doc_mutations';
import type { EditBackdropKind, EditableTextBlock, PageMetrics, PdfRect } from './types';
import { normalizedBoxToPdfRect, projectPdfRectToNormalized } from './viewport_math';

export type TextAlignMode = 'left' | 'center' | 'right';

export const DEFAULT_FONT_PRESETS = [
  'Arial',
  'Times New Roman',
  'Courier New',
  'Calibri',
  'Segoe UI',
  'Be Vietnam Pro',
];

export function mergeFontChoices(systemFonts: string[]): string[] {
  const seen = new Set<string>();
  const out: string[] = [];
  for (const name of [...DEFAULT_FONT_PRESETS, ...systemFonts]) {
    const trimmed = name.trim();
    if (!trimmed || seen.has(trimmed)) continue;
    seen.add(trimmed);
    out.push(trimmed);
  }
  return out;
}

export function clampEditNormPct(rect: PdfRect, box: PdfRect, totalRot: number) {
  const n = projectPdfRectToNormalized(rect, box, totalRot);
  const left = Math.max(0, Math.min(1, n.left));
  const top = Math.max(0, Math.min(1, n.top));
  const right = Math.max(left, Math.min(1, n.right));
  const bottom = Math.max(top, Math.min(1, n.bottom));
  return {
    leftPct: left * 100,
    topPct: top * 100,
    widthPct: Math.max(2, (right - left) * 100),
    heightPct: Math.max(1.6, (bottom - top) * 100),
  };
}

export function computeMaxBoundWidthPct(
  blk: EditableTextBlock,
  box: PdfRect,
  totalRot: number,
  posLeftPct: number,
  fallbackWidthPct: number,
  widenRightPct: number | null = null,
): number {
  if (widenRightPct !== null) {
    return Math.min(100 - posLeftPct, Math.max(fallbackWidthPct, widenRightPct - posLeftPct));
  }
  let boundRect: PdfRect;
  if (totalRot === 90) {
    boundRect = { ...blk.rect, top: Math.max(blk.rect.top, box.top - 12) };
  } else if (totalRot === 180) {
    boundRect = { ...blk.rect, left: Math.min(blk.rect.left, box.left + 12) };
  } else if (totalRot === 270) {
    boundRect = { ...blk.rect, bottom: Math.min(blk.rect.bottom, blk.max_bottom_pt) };
  } else {
    boundRect = { ...blk.rect, right: Math.max(blk.rect.right, blk.max_right_pt) };
  }
  const n = projectPdfRectToNormalized(boundRect, box, totalRot);
  const rightPct = Math.min(100, Math.max(0, n.right * 100));
  return Math.min(100 - posLeftPct, Math.max(fallbackWidthPct, rightPct - posLeftPct));
}

export function makeSingleClickEditBlock(
  pageIndex: number,
  fx: number,
  fy: number,
  box: PdfRect,
  totalRot: number,
  backdrop: EditBackdropKind,
): EditableTextBlock {
  const pageW = Math.max(1, box.right - box.left);
  const pageH = Math.max(1, box.top - box.bottom);
  const boxWFrac = Math.min(0.32, 160 / pageW);
  const boxHFrac = Math.min(0.06, 16 / pageH);
  const left = Math.max(0, Math.min(1 - 0.08, fx));
  const top = Math.max(0, Math.min(1 - boxHFrac, fy - boxHFrac * 0.5));
  const right = Math.min(1, left + boxWFrac);
  const bottom = Math.min(1, top + boxHFrac);
  const rect = normalizedBoxToPdfRect({ left, top, right, bottom }, box, totalRot);
  const blk = makeManualEditBlock(pageIndex, rect, box, backdrop);
  blk.font_size_pt = 11;
  blk.line_height_pt = 13.2;
  return blk;
}

export function widenBlockMaxRightPt(
  blk: EditableTextBlock,
  box: PdfRect,
  totalRot: number,
  targetClientFracX: number,
): EditableTextBlock {
  const clampedFrac = Math.max(0.05, Math.min(0.99, targetClientFracX));
  const targetPdf = normalizedBoxToPdfRect(
    { left: clampedFrac, top: 0.5, right: clampedFrac, bottom: 0.5 },
    box,
    totalRot,
  );
  if (totalRot === 90) {
    return { ...blk, max_bottom_pt: Math.min(blk.rect.bottom - 20, Math.max(box.bottom + 8, targetPdf.bottom)) };
  }
  if (totalRot === 180) {
    return { ...blk, max_right_pt: Math.max(blk.rect.right + 20, Math.min(box.right - 8, targetPdf.right)) };
  }
  if (totalRot === 270) {
    return { ...blk, max_bottom_pt: Math.min(blk.rect.bottom - 20, Math.max(box.bottom + 8, targetPdf.bottom)) };
  }
  return {
    ...blk,
    max_right_pt: Math.max(blk.rect.right + 20, Math.min(box.right - 8, targetPdf.right)),
  };
}

export function totalPageRotationDeg(metric: PageMetrics, viewRotation: number): number {
  const nativeDeg =
    metric.rotation === 'Deg90' ? 90 : metric.rotation === 'Deg180' ? 180 : metric.rotation === 'Deg270' ? 270 : 0;
  return (nativeDeg + viewRotation) % 360;
}
