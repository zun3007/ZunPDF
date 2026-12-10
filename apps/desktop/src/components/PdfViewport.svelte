<script lang="ts">
  import { Copy, Highlighter, StickyNote, Table2 } from 'lucide-svelte';
  import { i18n } from '../i18n/index.svelte';
  import { pageCanvasAction } from '../lib/canvas_action';
  import { cancelStaleRenders, extractTableTsv, extractTextSpans } from '../lib/ipc';
  import { studio } from '../lib/store.svelte';
  import type { PdfRect, TextSpan } from '../lib/types';
  import { computePageDisplaySize, computeRenderDpi, upsertBoundedCache } from '../lib/viewport_math';
  import OcrScanBanner from './OcrScanBanner.svelte';
  import PdfTextLayer from './PdfTextLayer.svelte';
  import SplitReferencePane from './SplitReferencePane.svelte';
  import ViewportToolOverlay from './ViewportToolOverlay.svelte';

  interface SlotInfo {
    pageIndex: number;
    topPx: number;
    offsetXPx: number;
    widthPx: number;
    heightPx: number;
  }

  let viewportEl = $state<HTMLDivElement | null>(null);
  let viewportWidth = $state(960);
  let viewportHeight = $state(700);
  let scrollTop = $state(0);
  let transientScale = $state(1);
  let commitDpi = $state(144);
  let debounceTimer: number | null = null;
  let cancelTimer: number | null = null;

  let lastDocId = $state<number | null>(null);
  let lastScrollSeq = $state(0);
  let selectedPage = $state<number | null>(null);
  let selectedText = $state<string>('');
  let selectedPdfRect = $state<PdfRect | undefined>(undefined);
  let spansCache = $state<Record<string, TextSpan[]>>({});
  const pendingSpanKeys = new Set<string>();

  const doc = $derived(studio.activeDoc);
  const pageGap = 20;

  $effect(() => {
    const nextId = doc?.docId ?? null;
    if (nextId !== lastDocId) {
      lastDocId = nextId;
      spansCache = {};
      pendingSpanKeys.clear();
      lastScrollSeq = doc?.scrollTarget?.seq ?? 0;
      selectedPage = null;
      selectedText = '';
      selectedPdfRect = undefined;
      scrollTop = 0;
      if (viewportEl) {
        viewportEl.scrollTop = 0;
      }
    }
  });

  $effect(() => {
    if (doc) {
      commitDpi = computeRenderDpi(doc.zoom);
    }
  });

  const layout = $derived.by(() => {
    if (!doc) return { slots: [] as SlotInfo[], totalHeight: 0 };
    const slots: SlotInfo[] = [];
    let cursorY = 20;
    if (doc.viewMode === 'two-page' && doc.metrics.length > 1) {
      for (let i = 0; i < doc.metrics.length; i += 2) {
        const leftSize = computePageDisplaySize(
          doc.metrics[i],
          doc.viewRotation,
          doc.zoom,
          viewportWidth,
          viewportHeight,
          'two-page',
        );
        const rightMetric = doc.metrics[i + 1];
        const rightSize = rightMetric
          ? computePageDisplaySize(
              rightMetric,
              doc.viewRotation,
              doc.zoom,
              viewportWidth,
              viewportHeight,
              'two-page',
            )
          : null;
        const rowH = Math.max(leftSize.h, rightSize?.h ?? 0);
        if (rightSize) {
          slots.push({
            pageIndex: i,
            topPx: cursorY,
            offsetXPx: -(rightSize.w / 2 + 8),
            widthPx: leftSize.w,
            heightPx: leftSize.h,
          });
          slots.push({
            pageIndex: i + 1,
            topPx: cursorY,
            offsetXPx: leftSize.w / 2 + 8,
            widthPx: rightSize.w,
            heightPx: rightSize.h,
          });
        } else {
          slots.push({
            pageIndex: i,
            topPx: cursorY,
            offsetXPx: 0,
            widthPx: leftSize.w,
            heightPx: leftSize.h,
          });
        }
        cursorY += rowH + pageGap;
      }
      return { slots, totalHeight: cursorY + 20 };
    }
    for (let i = 0; i < doc.metrics.length; i += 1) {
      const { w, h } = computePageDisplaySize(
        doc.metrics[i],
        doc.viewRotation,
        doc.zoom,
        viewportWidth,
        viewportHeight,
        doc.viewMode,
      );
      slots.push({ pageIndex: i, topPx: cursorY, offsetXPx: 0, widthPx: w, heightPx: h });
      cursorY += h + pageGap;
    }
    return { slots, totalHeight: cursorY + 20 };
  });

  $effect(() => {
    const target = doc?.scrollTarget;
    if (!target || target.seq === lastScrollSeq || !viewportEl) return;
    lastScrollSeq = target.seq;
    const slot = layout.slots.find((s) => s.pageIndex === target.pageIndex);
    if (slot) {
      const nextTop = Math.max(0, slot.topPx - 14);
      viewportEl.scrollTo({ top: nextTop, behavior: 'smooth' });
    }
  });

  const visibleSlots = $derived.by(() => {
    const startY = Math.max(0, scrollTop - 320);
    const endY = scrollTop + viewportHeight + 320;
    const hits = layout.slots.filter((s) => s.topPx + s.heightPx >= startY && s.topPx <= endY);
    return hits.slice(0, 14);
  });

  $effect(() => {
    if (!doc) return;
    const activeDocId = doc.docId;
    for (const slot of visibleSlots) {
      const cacheKey = `${activeDocId}:${doc.versionBump}:${slot.pageIndex}`;
      if (!(cacheKey in spansCache) && !pendingSpanKeys.has(cacheKey)) {
        pendingSpanKeys.add(cacheKey);
        void extractTextSpans(activeDocId, slot.pageIndex)
          .then((spans) => {
            if (lastDocId === activeDocId) spansCache = upsertBoundedCache(spansCache, cacheKey, spans, 16);
          })
          .finally(() => pendingSpanKeys.delete(cacheKey));
      }
    }
    if (visibleSlots.length > 0) {
      const minPage = visibleSlots[0].pageIndex;
      const maxPage = visibleSlots[visibleSlots.length - 1].pageIndex;
      if (cancelTimer !== null) window.clearTimeout(cancelTimer);
      cancelTimer = window.setTimeout(() => {
        if (doc) void cancelStaleRenders(doc.docId, Math.max(0, minPage - 1), maxPage + 1);
      }, 90);
    }
  });

  function pageSearchRects(pageIndex: number) {
    if (!doc || doc.searchResults.length === 0) return [];
    const activeMatch = doc.searchResults[doc.activeSearchMatchIndex];
    const out: Array<{ rect: PdfRect; active: boolean }> = [];
    for (const match of doc.searchResults) {
      if (match.page_index !== pageIndex) continue;
      for (const rect of match.rects) {
        out.push({ rect, active: match === activeMatch });
      }
    }
    return out;
  }

  function handleScroll(): void {
    if (!viewportEl || !doc) return;
    scrollTop = viewportEl.scrollTop;
    viewportHeight = viewportEl.clientHeight;
    const midY = scrollTop + viewportHeight * 0.35;
    const active = layout.slots.find((s) => s.topPx + s.heightPx >= midY);
    if (active && active.pageIndex !== doc.currentPage) {
      doc.currentPage = active.pageIndex;
    }
  }

  function handleWheel(event: WheelEvent): void {
    if (!event.ctrlKey || !doc || !viewportEl) return;
    event.preventDefault();
    const factor = event.deltaY < 0 ? 1.09 : 0.91;
    const rect = viewportEl.getBoundingClientRect();
    const cursorOffsetY = Math.max(0, Math.min(viewportEl.clientHeight, event.clientY - rect.top));
    const anchorRelY = (viewportEl.scrollTop + cursorOffsetY) / Math.max(1, layout.totalHeight);
    transientScale = Math.max(0.5, Math.min(2.4, transientScale * factor));
    if (debounceTimer !== null) window.clearTimeout(debounceTimer);
    debounceTimer = window.setTimeout(() => {
      studio.setZoom(doc.zoom * transientScale);
      commitDpi = computeRenderDpi(doc.zoom);
      transientScale = 1;
      queueMicrotask(() => {
        if (viewportEl) {
          viewportEl.scrollTop = Math.max(0, anchorRelY * layout.totalHeight - cursorOffsetY);
        }
      });
    }, 60);
  }

  function handleViewportKeydown(event: KeyboardEvent): void {
    if (!doc || studio.activeLens !== 'read') return;
    const tag = (event.target as HTMLElement | null)?.tagName;
    if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return;
    if (
      studio.commandPaletteOpen ||
      studio.printDialogOpen ||
      studio.compressModalOpen ||
      studio.toolsModalOpen ||
      studio.ocrModalOpen ||
      studio.settingsModalOpen ||
      studio.compareModeOpen ||
      studio.passwordPrompt !== null
    ) {
      return;
    }
    if (event.key === 'PageDown') {
      event.preventDefault();
      studio.jumpToPage(doc.currentPage + 1);
    } else if (event.key === 'PageUp') {
      event.preventDefault();
      studio.jumpToPage(doc.currentPage - 1);
    } else if (event.key === 'Home') {
      event.preventDefault();
      studio.jumpToPage(0);
    } else if (event.key === 'End') {
      event.preventDefault();
      studio.jumpToPage(doc.pageCount - 1);
    }
  }

  async function copySelection(): Promise<void> {
    if (!selectedText) return;
    try {
      await navigator.clipboard?.writeText(selectedText);
      studio.showToast(i18n.msg.copiedToast);
      window.getSelection()?.removeAllRanges();
      selectedText = '';
    } catch (err) {
      studio.showToast(String(err));
    }
  }

  function quickHighlightOrNote(kind: 'Highlight' | 'StickyNote'): void {
    if (!doc || selectedPage === null) return;
    const metric = doc.metrics[selectedPage];
    const fallbackRect: [number, number, number, number] = [
      metric.media_box.left + 72,
      metric.media_box.top - 140,
      metric.media_box.left + 260,
      metric.media_box.top - 120,
    ];
    const r = selectedPdfRect;
    const rect: [number, number, number, number] = r
      ? [r.left, r.bottom, r.right, r.top]
      : fallbackRect;
    studio.annotateMode = kind;
    studio.queueAnnotation({
      page_index: selectedPage,
      kind,
      rect,
      color_rgb: kind === 'Highlight' ? [250, 204, 21] : [245, 158, 11],
      opacity: kind === 'Highlight' ? 0.42 : 1.0,
      contents: selectedText.slice(0, 220),
      author: studio.annotAuthor,
    });
    studio.setLens('annotate');
    window.getSelection()?.removeAllRanges();
    selectedText = '';
  }

  async function copyTableToExcel(): Promise<void> {
    if (!doc) return;
    try {
      const pageIdx = selectedPage ?? doc.currentPage;
      const tsv = await extractTableTsv(doc.docId, pageIdx);
      await navigator.clipboard?.writeText(tsv);
      studio.showToast(i18n.msg.copiedExcelToast);
      window.getSelection()?.removeAllRanges();
      selectedText = '';
    } catch (err) {
      studio.showToast(String(err));
    }
  }
</script>

<svelte:window onkeydown={handleViewportKeydown} />
<svelte:document
  onselectionchange={() => {
    const domSel = window.getSelection()?.toString().trim() ?? '';
    if (!domSel && selectedText) selectedText = '';
  }}
/>

{#if doc}
  <div id="lens-panel-read" class="viewport-col">
    <OcrScanBanner />
    <div class="viewport-shell">
      {#if selectedText}
        <div class="selection-bar" role="toolbar" aria-label={i18n.msg.selectCopy}>
          <button type="button" class="sel-btn" onclick={() => copySelection()}>
            <Copy size={14} /> <span>{i18n.msg.selectCopy}</span>
          </button>
          <button type="button" class="sel-btn" onclick={() => quickHighlightOrNote('Highlight')}>
            <Highlighter size={14} /> <span>{i18n.msg.annotateHighlight}</span>
          </button>
          <button type="button" class="sel-btn" onclick={() => quickHighlightOrNote('StickyNote')}>
            <StickyNote size={14} /> <span>{i18n.msg.annotateNote}</span>
          </button>
          <button type="button" class="sel-btn primary" onclick={() => copyTableToExcel()}>
            <Table2 size={14} /> <span>{i18n.msg.selectExcel}</span>
          </button>
        </div>
      {/if}

      <div
        class="main-pane"
        role="region"
        aria-label={doc.title}
        bind:this={viewportEl}
        bind:clientWidth={viewportWidth}
        bind:clientHeight={viewportHeight}
        onscroll={handleScroll}
        onwheel={handleWheel}
      >
        <button
          type="button"
          class="sr-only"
          onclick={() => studio.jumpToPage(doc.currentPage)}
        >
          {doc.title}
        </button>
        <div
          class="pages-stage"
          style:height={`${layout.totalHeight}px`}
          style:transform={`translate3d(0, 0, 0) scale(${transientScale})`}
        >
          {#each visibleSlots as slot (slot.pageIndex)}
            <div
              class="paper-sheet"
              style:top={`${slot.topPx}px`}
              style:left={`calc(50% + ${slot.offsetXPx}px)`}
              style:width={`${slot.widthPx}px`}
              style:height={`${slot.heightPx}px`}
            >
              <canvas
                class="page-canvas"
                use:pageCanvasAction={{
                  docId: doc.docId,
                  pageIndex: slot.pageIndex,
                  dpi: commitDpi,
                  version: doc.versionBump,
                  rotation: doc.viewRotation,
                }}
              ></canvas>

              {#if studio.activeLens === 'annotate' || (studio.activeLens === 'sign' && (studio.activeStampToPlace || studio.pickSignatureSpotActive))}
                <ViewportToolOverlay
                  docPath={doc.path}
                  docTitle={doc.title}
                  pageIndex={slot.pageIndex}
                  metric={doc.metrics[slot.pageIndex]}
                  viewRotation={doc.viewRotation}
                />
              {:else}
                <PdfTextLayer
                  pageIndex={slot.pageIndex}
                  metric={doc.metrics[slot.pageIndex]}
                  viewRotation={doc.viewRotation}
                  widthPx={slot.widthPx}
                  heightPx={slot.heightPx}
                  spans={spansCache[`${doc.docId}:${doc.versionBump}:${slot.pageIndex}`] ?? []}
                  searchRects={pageSearchRects(slot.pageIndex)}
                  onSelectionChange={(pIdx, text, rect) => {
                    selectedPage = pIdx;
                    selectedText = text;
                    selectedPdfRect = rect;
                  }}
                  onAltSplit={(pIdx) => studio.toggleSplitView(pIdx)}
                />
              {/if}
            </div>
          {/each}
        </div>
      </div>

      {#if studio.splitViewEnabled}
        {@const refPage = doc.splitPageIndex ?? doc.currentPage}
        {@const refMetric = doc.metrics[refPage] ?? doc.metrics[0]}
        {@const refSize = computePageDisplaySize(refMetric, doc.viewRotation, 1, 440, viewportHeight, 'fit-width')}
        <SplitReferencePane
          docId={doc.docId}
          pageIndex={refPage}
          widthPx={refSize.w}
          heightPx={refSize.h}
          rotation={doc.viewRotation}
          version={doc.versionBump}
        />
      {/if}
    </div>
  </div>
{/if}

<style>
  .sr-only { position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0, 0, 0, 0); border: 0; }

  .viewport-col { flex: 1; min-width: 0; height: 100%; display: flex; flex-direction: column; overflow: hidden; }
  .viewport-shell { flex: 1; min-width: 0; min-height: 0; display: flex; background-color: var(--bg-desk); position: relative; }
  .main-pane { flex: 1; min-width: 0; height: 100%; overflow: auto; position: relative; outline: none; }
  .selection-bar {
    position: absolute; top: 12px; left: 50%; transform: translateX(-50%); z-index: 30;
    display: flex; align-items: center; gap: 8px; padding: 4px; border-radius: 10px;
    border: 1px solid var(--border); background-color: var(--bg-chrome); box-shadow: var(--shadow-float);
  }
  .sel-btn {
    min-height: 30px; padding: 0 11px; border: none; border-radius: 6px; background: transparent;
    color: var(--ink); font-size: 12px; font-weight: 500; display: inline-flex; align-items: center;
    gap: 6px; cursor: pointer; white-space: nowrap;
  }
  .sel-btn:hover { background-color: var(--bg-desk); }
  .sel-btn.primary { background-color: var(--accent); color: var(--accent-ink); font-weight: 600; }
  .pages-stage { position: relative; width: 100%; transform-origin: top center; will-change: transform; }
  .paper-sheet {
    position: absolute; transform: translate3d(-50%, 0, 0); background-color: var(--bg-paper);
    box-shadow: var(--shadow-paper); border-radius: 2px; overflow: hidden;
  }
  .page-canvas { width: 100%; height: 100%; display: block; filter: var(--paper-filter); }
</style>
