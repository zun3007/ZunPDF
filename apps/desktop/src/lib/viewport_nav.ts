import { extractPageLinks } from './ipc_edit';
import type { DocumentTabState, OfficeLens, PageMetrics, PdfLinkRegion, PdfRect } from './types';
import {
  computeEffectiveScalePct,
  computePageDisplaySize,
  effectiveBox,
  nativeRotationDeg,
  projectPdfRectToNormalized,
  upsertBoundedCache,
} from './viewport_math';

export interface ViewportSlot {
  pageIndex: number;
  topPx: number;
  offsetXPx: number;
  widthPx: number;
  heightPx: number;
}

export interface ViewportLayout {
  slots: ViewportSlot[];
  totalHeight: number;
  stageWidth: number;
}

export interface ZoomAnchor {
  pageIndex: number;
  fracX: number;
  fracY: number;
  cursorX: number;
  cursorY: number;
  originX: number;
  originY: number;
}

let lastMeasuredViewport: { w: number; h: number } | null = null;

export function recordViewportDimensions(w: number, h: number): void {
  if (w > 100 && h > 100) lastMeasuredViewport = { w, h };
}

export function computeDocScalePct(
  doc: DocumentTabState,
  sideRailOpen = false,
  activeLens: OfficeLens = 'read',
): number {
  const metric = doc.metrics[doc.currentPage] ?? doc.metrics[0];
  if (!metric) return Math.round(doc.zoom * 100);
  const winW = typeof window !== 'undefined' ? window.innerWidth : 1280;
  const winH = typeof window !== 'undefined' ? window.innerHeight : 800;
  const railW = (sideRailOpen ? 264 : 0) + (activeLens === 'annotate' || activeLens === 'sign' ? 312 : 0);
  const w = lastMeasuredViewport?.w ?? Math.max(320, winW - railW);
  const h = lastMeasuredViewport?.h ?? Math.max(300, winH - 118);
  const size = computePageDisplaySize(metric, doc.viewRotation, doc.zoom, w, h, doc.viewMode);
  return computeEffectiveScalePct(size.w, metric, doc.viewRotation);
}

export function buildViewportLayout(
  doc: DocumentTabState,
  viewportWidth: number,
  viewportHeight: number,
  pageGap = 20,
): ViewportLayout {
  const slots: ViewportSlot[] = [];
  let cursorY = 20;
  let maxRowWidth = 0;

  if (doc.viewMode === 'two-page' && doc.metrics.length > 1) {
    for (let i = 0; i < doc.metrics.length; i += 2) {
      const l = computePageDisplaySize(doc.metrics[i], doc.viewRotation, doc.zoom, viewportWidth, viewportHeight, 'two-page');
      const rMetric = doc.metrics[i + 1];
      const r = rMetric ? computePageDisplaySize(rMetric, doc.viewRotation, doc.zoom, viewportWidth, viewportHeight, 'two-page') : null;
      const rowH = Math.max(l.h, r?.h ?? 0);
      if (r) {
        maxRowWidth = Math.max(maxRowWidth, l.w + r.w + 16);
        slots.push({ pageIndex: i, topPx: cursorY, offsetXPx: -(r.w / 2 + 8), widthPx: l.w, heightPx: l.h });
        slots.push({ pageIndex: i + 1, topPx: cursorY, offsetXPx: l.w / 2 + 8, widthPx: r.w, heightPx: r.h });
      } else {
        maxRowWidth = Math.max(maxRowWidth, l.w);
        slots.push({ pageIndex: i, topPx: cursorY, offsetXPx: 0, widthPx: l.w, heightPx: l.h });
      }
      cursorY += rowH + pageGap;
    }
  } else {
    for (let i = 0; i < doc.metrics.length; i += 1) {
      const { w, h } = computePageDisplaySize(doc.metrics[i], doc.viewRotation, doc.zoom, viewportWidth, viewportHeight, doc.viewMode);
      maxRowWidth = Math.max(maxRowWidth, w);
      slots.push({ pageIndex: i, topPx: cursorY, offsetXPx: 0, widthPx: w, heightPx: h });
      cursorY += h + pageGap;
    }
  }

  return { slots, totalHeight: cursorY + 20, stageWidth: Math.max(viewportWidth, maxRowWidth + 32) };
}

export function computeJumpScrollPosition(
  slot: ViewportSlot,
  metric: PageMetrics | undefined,
  viewRotation: number,
  rect: PdfRect | undefined,
  stageWidth: number,
  viewportWidth: number,
  viewportHeight: number,
): { top: number; left: number } {
  if (!rect || !metric) return { top: Math.max(0, slot.topPx - 14), left: 0 };
  const box = effectiveBox(metric);
  const totalRot = (nativeRotationDeg(metric.rotation) + viewRotation) % 360;
  const norm = projectPdfRectToNormalized(rect, box, totalRot);
  const clampedTop = Math.max(0, Math.min(1, norm.top));
  const centerX = Math.max(0, Math.min(1, (norm.left + norm.right) * 0.5));
  const slotLeft = stageWidth / 2 + slot.offsetXPx - slot.widthPx / 2;
  const top = Math.max(0, slot.topPx + clampedTop * slot.heightPx - Math.max(60, viewportHeight * 0.28));
  const left = stageWidth > viewportWidth ? Math.max(0, slotLeft + centerX * slot.widthPx - viewportWidth * 0.5) : 0;
  return { top, left };
}

export function captureWheelZoomAnchor(
  viewportEl: HTMLElement,
  clientX: number,
  clientY: number,
  layout: ViewportLayout,
): ZoomAnchor | null {
  const rect = viewportEl.getBoundingClientRect();
  const cursorX = Math.max(0, Math.min(viewportEl.clientWidth, clientX - rect.left));
  const cursorY = Math.max(0, Math.min(viewportEl.clientHeight, clientY - rect.top));
  const originX = viewportEl.scrollLeft + cursorX;
  const originY = viewportEl.scrollTop + cursorY;
  const slot =
    layout.slots.find((s) => originY >= s.topPx && originY <= s.topPx + s.heightPx) ??
    layout.slots.find((s) => s.topPx + s.heightPx >= originY) ??
    layout.slots[layout.slots.length - 1];
  if (!slot) return null;
  const slotLeft = layout.stageWidth / 2 + slot.offsetXPx - slot.widthPx / 2;
  const fracX = (originX - slotLeft) / Math.max(1, slot.widthPx);
  const fracY = (originY - slot.topPx) / Math.max(1, slot.heightPx);
  return { pageIndex: slot.pageIndex, fracX, fracY, cursorX, cursorY, originX, originY };
}

export function computePostZoomScroll(anchor: ZoomAnchor, newLayout: ViewportLayout): { top: number; left: number } | null {
  const slot = newLayout.slots.find((s) => s.pageIndex === anchor.pageIndex);
  if (!slot) return null;
  const slotLeft = newLayout.stageWidth / 2 + slot.offsetXPx - slot.widthPx / 2;
  return {
    top: Math.max(0, slot.topPx + anchor.fracY * slot.heightPx - anchor.cursorY),
    left: Math.max(0, slotLeft + anchor.fracX * slot.widthPx - anchor.cursorX),
  };
}

export async function loadPageLinksCached(
  getCache: () => Record<string, PdfLinkRegion[]>,
  pending: Set<string>,
  docId: number,
  versionBump: number,
  pageIndex: number,
  onReady: (nextCache: Record<string, PdfLinkRegion[]>) => void,
  stillCurrent: () => boolean,
): Promise<void> {
  const key = `${docId}:${versionBump}:${pageIndex}`;
  if (key in getCache() || pending.has(key)) return;
  pending.add(key);
  try {
    const links = await extractPageLinks(docId, pageIndex);
    if (stillCurrent()) onReady(upsertBoundedCache(getCache(), key, links, 32));
  } catch {
    if (stillCurrent()) onReady(upsertBoundedCache(getCache(), key, [], 32));
  } finally {
    pending.delete(key);
  }
}

export function isEditableElement(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  const tag = target.tagName;
  return tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || target.isContentEditable;
}

export function handleViewportNavKey(
  event: KeyboardEvent,
  viewportEl: HTMLElement | null,
  currentPage: number,
  pageCount: number,
  onJumpPage: (pageIndex: number) => void,
): boolean {
  if (event.key === 'PageDown') { event.preventDefault(); onJumpPage(currentPage + 1); return true; }
  if (event.key === 'PageUp') { event.preventDefault(); onJumpPage(currentPage - 1); return true; }
  if (event.key === 'Home') { event.preventDefault(); onJumpPage(0); return true; }
  if (event.key === 'End') { event.preventDefault(); onJumpPage(pageCount - 1); return true; }
  if (!viewportEl) return false;
  if (event.key === ' ') {
    event.preventDefault();
    const delta = (event.shiftKey ? -1 : 1) * Math.max(180, viewportEl.clientHeight * 0.85);
    viewportEl.scrollBy({ top: delta, behavior: 'smooth' });
    return true;
  }
  if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
    event.preventDefault();
    viewportEl.scrollBy({ top: event.key === 'ArrowDown' ? 56 : -56, behavior: 'auto' });
    return true;
  }
  if ((event.key === 'ArrowLeft' || event.key === 'ArrowRight') && viewportEl.scrollWidth > viewportEl.clientWidth + 2) {
    event.preventDefault();
    viewportEl.scrollBy({ left: event.key === 'ArrowRight' ? 56 : -56, behavior: 'auto' });
    return true;
  }
  return false;
}

export function formatSearchSnippet(snippet: string, query: string): string {
  const clean = snippet.replace(/\s+/g, ' ').trim();
  if (clean.length <= 98) return clean;
  const q = query.trim().toLowerCase();
  const idx = q ? clean.toLowerCase().indexOf(q) : -1;
  if (idx < 0) return `${clean.slice(0, 90)}…`;
  const start = Math.max(0, idx - 45);
  const end = Math.min(clean.length, idx + q.length + 45);
  return `${start > 0 ? '…' : ''}${clean.slice(start, end)}${end < clean.length ? '…' : ''}`;
}

export function getPageSearchRects(
  doc: Pick<DocumentTabState, 'searchResults' | 'activeSearchMatchIndex'> | null,
  pageIndex: number,
): Array<{ rect: PdfRect; active: boolean }> {
  if (!doc || doc.searchResults.length === 0) return [];
  const activeMatch = doc.searchResults[doc.activeSearchMatchIndex];
  const out: Array<{ rect: PdfRect; active: boolean }> = [];
  for (const match of doc.searchResults) {
    if (match.page_index !== pageIndex) continue;
    for (const rect of match.rects) out.push({ rect, active: match === activeMatch });
  }
  return out;
}
