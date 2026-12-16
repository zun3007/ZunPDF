import { cancelStaleRenders, extractTableTsv, extractTextSpans } from './ipc';
import {
  buildTableGridSelection,
  hitTestConstrainedDragPoint,
  resolveViewportPdfPoint,
  type DocTextPoint,
  type DocTextSelection,
  type MarqueeSelection,
  type TableGridSelection,
} from './text_selection';
import type { DocumentTabState, PageOrientationHint, PdfLinkRegion, PdfRect, TextSpan } from './types';
import { upsertBoundedCache } from './viewport_math';
import {
  computePostZoomScroll,
  loadPageLinksCached,
  type ViewportLayout,
  type ZoomAnchor,
} from './viewport_nav';

export interface PanDragState {
  pointerId: number;
  startX: number;
  startY: number;
  startScrollLeft: number;
  startScrollTop: number;
}

export function beginPanDrag(
  viewportEl: HTMLElement,
  event: PointerEvent,
): PanDragState {
  return {
    pointerId: event.pointerId,
    startX: event.clientX,
    startY: event.clientY,
    startScrollLeft: viewportEl.scrollLeft,
    startScrollTop: viewportEl.scrollTop,
  };
}

export function applyPanDragMove(
  viewportEl: HTMLElement,
  pan: PanDragState,
  event: PointerEvent,
): void {
  viewportEl.scrollLeft = pan.startScrollLeft - (event.clientX - pan.startX);
  viewportEl.scrollTop = pan.startScrollTop - (event.clientY - pan.startY);
}

export interface DragUpdateResult {
  docSelection: DocTextSelection | null;
  tableGrid: TableGridSelection | null;
}

export function computeViewportDragSelection(
  viewportEl: HTMLElement,
  event: PointerEvent,
  doc: Pick<DocumentTabState, 'docId' | 'versionBump' | 'metrics' | 'viewRotation'>,
  spansCache: Record<string, TextSpan[]>,
  anchor: DocTextPoint,
): DragUpdateResult | null {
  const hit = resolveViewportPdfPoint(viewportEl, event.clientX, event.clientY, doc, spansCache);
  if (!hit) return null;

  if (hit.pageIndex === anchor.pageIndex) {
    const res = hitTestConstrainedDragPoint(
      hit.spans,
      hit.pdfPt,
      anchor.spanIdx,
      event.ctrlKey || event.metaKey,
    );
    if (!res) return null;
    if (res.mode === 'table-grid') {
      const grid = buildTableGridSelection(hit.spans, hit.pageIndex, anchor.spanIdx, res.targetSpanIdx);
      if (grid) return { docSelection: null, tableGrid: grid };
    }
    if (res.mode === 'flow') {
      return {
        docSelection: { start: anchor, end: { pageIndex: hit.pageIndex, ...res.point } },
        tableGrid: null,
      };
    }
  }

  const fallback = hitTestConstrainedDragPoint(hit.spans, hit.pdfPt, 0, true);
  if (!fallback || fallback.mode !== 'flow') return null;
  return {
    docSelection: { start: anchor, end: { pageIndex: hit.pageIndex, ...fallback.point } },
    tableGrid: null,
  };
}

export function getPageSelectionHighlightRects(
  pageIndex: number,
  tableGrid: TableGridSelection | null,
  marqueeSel: MarqueeSelection | null,
): PdfRect[] {
  if (tableGrid && tableGrid.pageIndex === pageIndex) return tableGrid.cellRects;
  if (marqueeSel && marqueeSel.pageIndex === pageIndex) return marqueeSel.lineRects;
  return [];
}

export function resolveActiveSkewHint(
  hints: Record<number, PageOrientationHint>,
  pageIndex: number,
): PageOrientationHint | null {
  const h = hints[pageIndex];
  if (!h) return null;
  if (Math.abs(h.skew_deg) < 0.6 && h.suggested_rotate_deg === 0) return null;
  return h;
}

export function loadVisibleSlotsAssets(
  docId: number,
  versionBump: number,
  pageIndices: number[],
  getSpansCache: () => Record<string, TextSpan[]>,
  getLinksCache: () => Record<string, PdfLinkRegion[]>,
  pendingSpanKeys: Set<string>,
  pendingLinkKeys: Set<string>,
  isCurrentDoc: () => boolean,
  onSpans: (next: Record<string, TextSpan[]>) => void,
  onLinks: (next: Record<string, PdfLinkRegion[]>) => void,
): void {
  for (const pageIndex of pageIndices) {
    const cacheKey = `${docId}:${versionBump}:${pageIndex}`;
    if (!(cacheKey in getSpansCache()) && !pendingSpanKeys.has(cacheKey)) {
      pendingSpanKeys.add(cacheKey);
      void extractTextSpans(docId, pageIndex)
        .then((spans) => {
          if (isCurrentDoc()) onSpans(upsertBoundedCache(getSpansCache(), cacheKey, spans, 64));
        })
        .finally(() => pendingSpanKeys.delete(cacheKey));
    }
    void loadPageLinksCached(getLinksCache, pendingLinkKeys, docId, versionBump, pageIndex, onLinks, isCurrentDoc);
  }
}

export function applyWheelZoomAnchor(
  viewportEl: HTMLElement | null,
  doc: DocumentTabState | null,
  anchor: ZoomAnchor | null,
  getLayout: () => ViewportLayout,
): void {
  if (!anchor) return;
  queueMicrotask(() => {
    if (!viewportEl || !doc) return;
    const post = computePostZoomScroll(anchor, getLayout());
    if (post) {
      viewportEl.scrollTop = post.top;
      viewportEl.scrollLeft = post.left;
      doc.savedScrollTop = post.top;
      doc.savedScrollLeft = post.left;
    }
  });
}

export function scheduleStaleRenderCancel(docId: number, pageIndices: number[]): void {
  if (pageIndices.length === 0) return;
  void cancelStaleRenders(docId, Math.max(0, pageIndices[0] - 1), pageIndices[pageIndices.length - 1] + 1);
}

export async function copyViewportText(
  txt: string,
  toastOk: string,
  onToast: (m: string) => void,
): Promise<boolean> {
  if (!txt) return false;
  try {
    await navigator.clipboard?.writeText(txt);
    onToast(toastOk);
    return true;
  } catch (err) {
    onToast(String(err));
    return false;
  }
}

export async function copyViewportTableTsv(
  docId: number,
  pageIndex: number,
  rect: PdfRect | undefined,
  gridTsv: string | null,
  toastOk: string,
  onToast: (m: string) => void,
): Promise<boolean> {
  try {
    const tsv = gridTsv ?? (await extractTableTsv(docId, pageIndex, rect));
    await navigator.clipboard?.writeText(tsv);
    onToast(toastOk);
    return true;
  } catch (err) {
    onToast(String(err));
    return false;
  }
}

export function restoreViewportScroll(
  viewportEl: HTMLElement | null,
  doc: DocumentTabState | null,
  setRestoring: (v: boolean) => void,
): number {
  if (!doc || !viewportEl) return 0;
  const targetTop = doc.savedScrollTop || 0;
  const targetLeft = doc.savedScrollLeft || 0;
  setRestoring(true);
  queueMicrotask(() => {
    if (viewportEl) {
      viewportEl.scrollTop = targetTop;
      viewportEl.scrollLeft = targetLeft;
    }
    setRestoring(false);
  });
  return targetTop;
}

export function isViewportModalOpen(s: {
  commandPaletteOpen: boolean; printDialogOpen: boolean; compressModalOpen: boolean;
  toolsModalOpen: boolean; ocrModalOpen: boolean; settingsModalOpen: boolean;
  compareModeOpen: boolean; passwordPrompt: unknown; unsavedPrompt: unknown;
}): boolean {
  return Boolean(
    s.commandPaletteOpen || s.printDialogOpen || s.compressModalOpen || s.toolsModalOpen ||
    s.ocrModalOpen || s.settingsModalOpen || s.compareModeOpen || s.passwordPrompt || s.unsavedPrompt,
  );
}
