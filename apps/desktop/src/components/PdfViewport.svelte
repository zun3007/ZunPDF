<script lang="ts">
  import { Copy, Highlighter, StickyNote, Table2 } from 'lucide-svelte';
  import { onDestroy } from 'svelte';
  import { i18n } from '../i18n/index.svelte';
  import { buildQuickAnnotationSpec } from '../lib/doc_mutations';
  import { pageCanvasAction } from '../lib/canvas_action';
  import { cancelStaleRenders, extractTableTsv, extractTextSpans } from '../lib/ipc';
  import { studio } from '../lib/store.svelte';
  import {
    hitTestViewportPagePoint,
    selectAllRange,
    sliceRangeForPage,
    summarizeDocSelection,
    type DocTextPoint,
    type DocTextSelection,
  } from '../lib/text_selection';
  import type { PdfLinkRegion, PdfRect, TextSpan } from '../lib/types';
  import { computeDisplayRenderDpi, computePageDisplaySize, upsertBoundedCache } from '../lib/viewport_math';
  import {
    buildViewportLayout,
    captureWheelZoomAnchor,
    computeJumpScrollPosition,
    computePostZoomScroll,
    getPageSearchRects,
    handleViewportNavKey,
    isEditableElement,
    loadPageLinksCached,
    recordViewportDimensions,
    type ZoomAnchor,
  } from '../lib/viewport_nav';
  import OcrScanBanner from './OcrScanBanner.svelte';
  import PdfContextMenu from './PdfContextMenu.svelte';
  import PdfEditLayer from './PdfEditLayer.svelte';
  import PdfFormOverlay from './PdfFormOverlay.svelte';
  import PdfTextLayer from './PdfTextLayer.svelte';
  import SplitReferencePane from './SplitReferencePane.svelte';
  import ViewportToolOverlay from './ViewportToolOverlay.svelte';

  let viewportEl = $state<HTMLDivElement | null>(null);
  let viewportWidth = $state(960);
  let viewportHeight = $state(700);
  let scrollTop = $state(0);
  let transientScale = $state(1);
  let zoomOriginCss = $state('top center');
  let debounceTimer: number | null = null;
  let cancelTimer: number | null = null;
  let pendingAnchor: ZoomAnchor | null = null;
  let lastDocId = $state<number | null>(null);
  let lastVersionBump = $state<number | null>(null);
  let lastScrollSeq = $state(0);
  let restoringScroll = false;
  let selectedPage = $state<number | null>(null);
  let selectedText = $state<string>('');
  let selectedPdfRect = $state<PdfRect | undefined>(undefined);
  let docSelection = $state<DocTextSelection | null>(null);
  let selectionAnchor = $state<DocTextPoint | null>(null);
  let selectingDrag = $state(false);
  let spansCache = $state<Record<string, TextSpan[]>>({});
  let linksCache = $state<Record<string, PdfLinkRegion[]>>({});
  let ctxMenu = $state<{ pageIndex: number; x: number; y: number; selectedText: string; pdfRect?: PdfRect } | null>(null);
  const pendingSpanKeys = new Set<string>();
  const pendingLinkKeys = new Set<string>();

  const doc = $derived(studio.activeDoc);
  const layout = $derived.by(() =>
    doc ? buildViewportLayout(doc, viewportWidth, viewportHeight, 20) : { slots: [], totalHeight: 0, stageWidth: viewportWidth },
  );
  const visibleSlots = $derived.by(() => {
    const startY = Math.max(0, scrollTop - 320);
    const endY = scrollTop + viewportHeight + 320;
    return layout.slots.filter((s) => s.topPx + s.heightPx >= startY && s.topPx <= endY).slice(0, 14);
  });

  onDestroy(() => {
    if (doc && viewportEl) {
      doc.savedScrollTop = viewportEl.scrollTop;
      doc.savedScrollLeft = viewportEl.scrollLeft;
    }
    if (debounceTimer !== null) window.clearTimeout(debounceTimer);
    if (cancelTimer !== null) window.clearTimeout(cancelTimer);
  });

  $effect(() => { recordViewportDimensions(viewportWidth, viewportHeight); });

  $effect(() => {
    const nextVer = doc?.versionBump ?? null;
    if (nextVer !== lastVersionBump) {
      lastVersionBump = nextVer;
      clearSelection();
    }
  });

  $effect(() => {
    const nextId = doc?.docId ?? null;
    if (nextId === lastDocId) return;
    lastDocId = nextId;
    spansCache = {};
    linksCache = {};
    pendingSpanKeys.clear();
    pendingLinkKeys.clear();
    ctxMenu = null;
    lastScrollSeq = doc?.scrollTarget?.seq ?? 0;
    clearSelection();
    if (doc && viewportEl) {
      const targetTop = doc.savedScrollTop || 0;
      const targetLeft = doc.savedScrollLeft || 0;
      scrollTop = targetTop;
      restoringScroll = true;
      queueMicrotask(() => {
        if (viewportEl) { viewportEl.scrollTop = targetTop; viewportEl.scrollLeft = targetLeft; }
        restoringScroll = false;
      });
    } else {
      scrollTop = 0;
    }
  });

  $effect(() => {
    const target = doc?.scrollTarget;
    if (!target || target.seq === lastScrollSeq || !viewportEl || !doc) return;
    lastScrollSeq = target.seq;
    const slot = layout.slots.find((s) => s.pageIndex === target.pageIndex);
    if (slot) {
      const pos = computeJumpScrollPosition(slot, doc.metrics[slot.pageIndex], doc.viewRotation, target.rect, layout.stageWidth, viewportWidth, viewportHeight);
      viewportEl.scrollTo({ top: pos.top, left: pos.left, behavior: 'smooth' });
    }
  });

  $effect(() => {
    if (!doc) return;
    const activeDocId = doc.docId;
    const versionBump = doc.versionBump;
    for (const slot of visibleSlots) {
      const cacheKey = `${activeDocId}:${versionBump}:${slot.pageIndex}`;
      if (!(cacheKey in spansCache) && !pendingSpanKeys.has(cacheKey)) {
        pendingSpanKeys.add(cacheKey);
        void extractTextSpans(activeDocId, slot.pageIndex)
          .then((spans) => { if (lastDocId === activeDocId) spansCache = upsertBoundedCache(spansCache, cacheKey, spans, 16); })
          .finally(() => pendingSpanKeys.delete(cacheKey));
      }
      void loadPageLinksCached(linksCache, pendingLinkKeys, activeDocId, versionBump, slot.pageIndex, (next) => (linksCache = next), () => lastDocId === activeDocId);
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

  function handleScroll(): void {
    if (!viewportEl || !doc) return;
    scrollTop = viewportEl.scrollTop;
    viewportHeight = viewportEl.clientHeight;
    if (restoringScroll) return;
    doc.savedScrollTop = scrollTop;
    doc.savedScrollLeft = viewportEl.scrollLeft;
    const midY = scrollTop + viewportHeight * 0.35;
    const active = layout.slots.find((s) => s.topPx + s.heightPx >= midY);
    if (active && active.pageIndex !== doc.currentPage) doc.currentPage = active.pageIndex;
  }

  function handleWheel(event: WheelEvent): void {
    if (!event.ctrlKey || !doc || !viewportEl) return;
    event.preventDefault();
    if (!pendingAnchor) {
      pendingAnchor = captureWheelZoomAnchor(viewportEl, event.clientX, event.clientY, layout);
      if (pendingAnchor) zoomOriginCss = `${pendingAnchor.originX}px ${pendingAnchor.originY}px`;
    }
    const factor = event.deltaY < 0 ? 1.09 : 0.91;
    transientScale = Math.max(0.5, Math.min(2.4, transientScale * factor));
    if (debounceTimer !== null) window.clearTimeout(debounceTimer);
    debounceTimer = window.setTimeout(() => {
      const anchor = pendingAnchor;
      pendingAnchor = null;
      studio.setZoom(doc.zoom * transientScale);
      transientScale = 1;
      zoomOriginCss = 'top center';
      if (anchor) {
        queueMicrotask(() => {
          if (!viewportEl || !doc) return;
          const post = computePostZoomScroll(anchor, layout);
          if (post) {
            viewportEl.scrollTop = post.top;
            viewportEl.scrollLeft = post.left;
            doc.savedScrollTop = post.top;
            doc.savedScrollLeft = post.left;
          }
        });
      }
    }, 60);
  }

  function handleViewportKeydown(event: KeyboardEvent): void {
    if (!doc || studio.activeLens === 'organize' || isEditableElement(event.target)) return;
    if (studio.commandPaletteOpen || studio.printDialogOpen || studio.compressModalOpen || studio.toolsModalOpen || studio.ocrModalOpen || studio.settingsModalOpen || studio.compareModeOpen || studio.passwordPrompt || studio.unsavedPrompt) return;
    const ctrl = event.ctrlKey || event.metaKey;
    if (ctrl && event.key.toLowerCase() === 'c' && selectedText) { event.preventDefault(); void copySelection(false); return; }
    if (ctrl && event.key.toLowerCase() === 'a') {
      const all = selectAllRange(getPageSpans(doc.currentPage));
      if (all) {
        event.preventDefault();
        docSelection = { start: { pageIndex: doc.currentPage, ...all.start }, end: { pageIndex: doc.currentPage, ...all.end } };
        selectionAnchor = docSelection.start;
        syncSelectionSummary(false);
        return;
      }
    }
    if (event.key === 'Escape' && (docSelection || selectedText)) { event.preventDefault(); clearSelection(); return; }
    handleViewportNavKey(event, viewportEl, doc.currentPage, doc.pageCount, (p) => studio.jumpToPage(p));
  }

  function getPageSpans(pageIdx: number): TextSpan[] {
    return doc ? (spansCache[`${doc.docId}:${doc.versionBump}:${pageIdx}`] ?? []) : [];
  }

  function clearSelection(): void {
    docSelection = null; selectionAnchor = null; selectingDrag = false;
    selectedPage = null; selectedText = ''; selectedPdfRect = undefined;
  }

  function syncSelectionSummary(clearIfQuick = false): void {
    const summary = doc ? summarizeDocSelection(docSelection, getPageSpans) : { text: '', pageIndex: null, rect: undefined, pageRects: [] };
    const quickActive = studio.activeLens === 'annotate' && (studio.annotateMode === 'Highlight' || studio.annotateMode === 'Underline');
    if (clearIfQuick && quickActive && summary.pageRects.length > 0) {
      const kind = studio.annotateMode === 'Underline' ? 'Underline' : 'Highlight';
      for (const item of summary.pageRects) queueQuickAnnotation(kind, item.pageIndex, item.rect, item.text);
      clearSelection();
      return;
    }
    selectedText = summary.text; selectedPage = summary.pageIndex; selectedPdfRect = summary.rect;
  }

  function handleSelectionPointerMove(event: PointerEvent): void {
    if (!selectingDrag || !selectionAnchor || !doc || !viewportEl) return;
    const pt = hitTestViewportPagePoint(viewportEl, event.clientX, event.clientY, doc, spansCache);
    if (pt) docSelection = { start: selectionAnchor, end: pt };
  }

  function handleSelectionPointerUp(event: PointerEvent): void {
    if (!selectingDrag) return;
    selectingDrag = false;
    if (event.button === 0 && !event.altKey) syncSelectionSummary(true);
  }

  async function copySelection(clearAfter = true, textOverride?: string): Promise<void> {
    const txt = textOverride ?? selectedText;
    if (!txt) return;
    try { await navigator.clipboard?.writeText(txt); studio.showToast(i18n.msg.copiedToast); if (clearAfter) clearSelection(); }
    catch (err) { studio.showToast(String(err)); }
  }

  function queueQuickAnnotation(kind: 'Highlight' | 'Underline' | 'StickyNote', pageIdx: number, rectOverride?: PdfRect, textOverride?: string): void {
    const metric = doc?.metrics[pageIdx];
    if (!metric) return;
    studio.annotateMode = kind;
    studio.queueAnnotation(buildQuickAnnotationSpec(kind, pageIdx, metric.media_box, studio.annotateColorRgb, studio.annotAuthor, textOverride ?? selectedText, rectOverride ?? selectedPdfRect));
    studio.setLens('annotate');
    clearSelection();
  }

  async function copyTableToExcel(pageOverride?: number, rectOverride?: PdfRect): Promise<void> {
    if (!doc) return;
    try {
      const tsv = await extractTableTsv(doc.docId, pageOverride ?? selectedPage ?? doc.currentPage, rectOverride ?? selectedPdfRect);
      await navigator.clipboard?.writeText(tsv);
      studio.showToast(i18n.msg.copiedExcelToast);
      clearSelection();
    } catch (err) { studio.showToast(String(err)); }
  }
</script>

<svelte:window onkeydown={handleViewportKeydown} onpointermove={handleSelectionPointerMove} onpointerup={handleSelectionPointerUp} />
<svelte:document
  oncopy={(e) => {
    if (selectedText && !isEditableElement(e.target)) {
      e.preventDefault();
      e.clipboardData?.setData('text/plain', selectedText);
      void navigator.clipboard?.writeText(selectedText);
      studio.showToast(i18n.msg.copiedToast);
    }
  }}
/>

{#if doc}
  {@const quickAnnotateText = studio.activeLens === 'annotate' && (studio.annotateMode === 'Highlight' || studio.annotateMode === 'Underline')}
  {@const showOverlay = studio.activeLens === 'annotate' || (studio.activeLens === 'sign' && (Boolean(studio.activeStampToPlace) || studio.pickSignatureSpotActive || Boolean(studio.pickedSignatureSpot)))}
  {@const overlayInteractive = (studio.activeLens === 'annotate' && !quickAnnotateText) || (studio.activeLens === 'sign' && (Boolean(studio.activeStampToPlace) || studio.pickSignatureSpotActive))}
  <div id="lens-panel-read" class="viewport-col">
    <OcrScanBanner />
    {#if studio.activeLens === 'edit'}
      <div class="edit-lens-hint" role="note">{i18n.msg.editHintBanner}</div>
    {/if}
    <div class="viewport-shell">
      {#if selectedText}
        <div class="selection-bar" role="toolbar" aria-label={i18n.msg.selectCopy}>
          <button type="button" class="sel-btn" onclick={() => void copySelection()}>
            <Copy size={14} /> <span>{i18n.msg.selectCopy}</span>
          </button>
          <button type="button" class="sel-btn" onclick={() => selectedPage !== null && queueQuickAnnotation('Highlight', selectedPage)}>
            <Highlighter size={14} /> <span>{i18n.msg.annotateHighlight}</span>
          </button>
          <button type="button" class="sel-btn" onclick={() => selectedPage !== null && queueQuickAnnotation('StickyNote', selectedPage)}>
            <StickyNote size={14} /> <span>{i18n.msg.annotateNote}</span>
          </button>
          <button type="button" class="sel-btn primary" onclick={() => void copyTableToExcel()}>
            <Table2 size={14} /> <span>{i18n.msg.selectExcel}</span>
          </button>
        </div>
      {/if}

      <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
      <div
        class="main-pane"
        role="region"
        tabindex="0"
        aria-label={doc.title}
        bind:this={viewportEl}
        bind:clientWidth={viewportWidth}
        bind:clientHeight={viewportHeight}
        onscroll={handleScroll}
        onwheel={handleWheel}
        onpointerdown={(e) => {
          const t = e.target as HTMLElement | null;
          if (e.button === 0 && (t === viewportEl || t?.classList.contains('pages-stage'))) clearSelection();
        }}
      >
        <div
          class="pages-stage"
          style:width={`${layout.stageWidth}px`}
          style:height={`${layout.totalHeight}px`}
          style:transform-origin={zoomOriginCss}
          style:transform={`translate3d(0, 0, 0) scale(${transientScale})`}
        >
          {#each visibleSlots as slot (slot.pageIndex)}
            {@const metric = doc.metrics[slot.pageIndex]}
            {@const pageSpans = spansCache[`${doc.docId}:${doc.versionBump}:${slot.pageIndex}`] ?? []}
            {@const pageLinks = linksCache[`${doc.docId}:${doc.versionBump}:${slot.pageIndex}`] ?? []}
            {@const overlayPassive = !overlayInteractive || (quickAnnotateText && pageSpans.length > 0)}
            <div
              class="paper-sheet"
              class:editing-active={studio.activeLens === 'edit'}
              data-page-index={slot.pageIndex}
              style:top={`${slot.topPx}px`}
              style:left={`calc(50% + ${slot.offsetXPx}px)`}
              style:width={`${slot.widthPx}px`}
              style:height={`${slot.heightPx}px`}
            >
              <canvas
                class="page-canvas"
                use:pageCanvasAction={{
                  docId: doc.docId, pageIndex: slot.pageIndex,
                  dpi: computeDisplayRenderDpi(slot.widthPx, metric, doc.viewRotation),
                  version: doc.versionBump, rotation: doc.viewRotation,
                }}
              ></canvas>

              <PdfTextLayer
                pageIndex={slot.pageIndex} {metric} viewRotation={doc.viewRotation}
                widthPx={slot.widthPx} heightPx={slot.heightPx} spans={pageSpans}
                searchRects={getPageSearchRects(doc, slot.pageIndex)} links={pageLinks}
                selectionRange={sliceRangeForPage(docSelection, slot.pageIndex, pageSpans)}
                {selectionAnchor}
                onSelectionUpdate={(sel, anc, drag) => {
                  docSelection = sel; selectionAnchor = anc; selectingDrag = drag;
                  if (!drag) syncSelectionSummary(true);
                }}
                onAltSplit={(pIdx) => studio.toggleSplitView(pIdx)}
                onJumpToPage={(pIdx) => studio.jumpToPage(pIdx)}
                onContextMenuRequest={(p) => { selectedPage = p.pageIndex; selectedPdfRect = p.pdfRect ?? selectedPdfRect; ctxMenu = { pageIndex: p.pageIndex, x: p.clientX, y: p.clientY, selectedText: selectedText || p.selectedText, pdfRect: p.pdfRect ?? selectedPdfRect }; }}
              />

              {#if studio.activeLens === 'edit'}
                <PdfEditLayer
                  docId={doc.docId} pageIndex={slot.pageIndex} {metric} viewRotation={doc.viewRotation}
                  heightPx={slot.heightPx} versionBump={doc.versionBump}
                  initialTargetRect={studio.editTargetHint?.pageIndex === slot.pageIndex ? studio.editTargetHint.rect : null}
                />
              {/if}

              {#if studio.activeLens === 'read' || (studio.activeLens === 'sign' && !studio.activeStampToPlace && !studio.pickSignatureSpotActive)}
                <PdfFormOverlay tabId={doc.tabId} docId={doc.docId} pageIndex={slot.pageIndex} {metric} viewRotation={doc.viewRotation} />
              {/if}

              {#if showOverlay}
                <ViewportToolOverlay pageIndex={slot.pageIndex} {metric} viewRotation={doc.viewRotation} passive={overlayPassive} />
              {/if}
            </div>
          {/each}
        </div>
      </div>

      {#if ctxMenu}
        <PdfContextMenu
          x={ctxMenu.x} y={ctxMenu.y} selectedText={ctxMenu.selectedText}
          onCopy={() => void copySelection(true, ctxMenu?.selectedText)}
          onCopyExcel={() => void copyTableToExcel(ctxMenu?.pageIndex, ctxMenu?.pdfRect)}
          onHighlight={() => ctxMenu && queueQuickAnnotation('Highlight', ctxMenu.pageIndex, ctxMenu.pdfRect, ctxMenu.selectedText)}
          onAddNote={() => ctxMenu && queueQuickAnnotation('StickyNote', ctxMenu.pageIndex, ctxMenu.pdfRect, ctxMenu.selectedText)}
          onEditLine={() => {
            if (!ctxMenu) return;
            studio.editTargetHint = ctxMenu.pdfRect ? { pageIndex: ctxMenu.pageIndex, rect: ctxMenu.pdfRect } : null;
            studio.setLens('edit');
          }}
          onClose={() => (ctxMenu = null)}
        />
      {/if}

      {#if studio.splitViewEnabled}
        {@const refPage = doc.splitPageIndex ?? doc.currentPage}
        {@const refMetric = doc.metrics[refPage] ?? doc.metrics[0]}
        {@const refSize = computePageDisplaySize(refMetric, doc.viewRotation, 1, 440, viewportHeight, 'fit-width')}
        <SplitReferencePane docId={doc.docId} pageIndex={refPage} widthPx={refSize.w} heightPx={refSize.h} rotation={doc.viewRotation} version={doc.versionBump} />
      {/if}
    </div>
  </div>
{/if}

<style>
  .viewport-col { flex: 1; min-width: 0; height: 100%; display: flex; flex-direction: column; overflow: hidden; }
  .viewport-shell { flex: 1; min-width: 0; min-height: 0; display: flex; background-color: var(--bg-desk); position: relative; }
  .main-pane { flex: 1; min-width: 0; height: 100%; overflow: auto; position: relative; outline: none; }
  .main-pane:focus-visible { box-shadow: inset 0 0 0 2px color-mix(in srgb, var(--accent) 40%, transparent); }
  .selection-bar {
    position: absolute; top: 12px; left: 50%; transform: translateX(-50%); z-index: 30; display: flex; align-items: center; gap: 8px;
    padding: 4px; border-radius: 10px; border: 1px solid var(--border); background-color: var(--bg-chrome); box-shadow: var(--shadow-float);
  }
  .sel-btn {
    min-height: 30px; padding: 0 11px; border: none; border-radius: 6px; background: transparent; color: var(--ink);
    font-size: 12px; font-weight: 500; display: inline-flex; align-items: center; gap: 6px; cursor: pointer; white-space: nowrap;
  }
  .sel-btn:hover { background-color: var(--bg-desk); }
  .sel-btn.primary { background-color: var(--accent); color: var(--accent-ink); font-weight: 600; }
  .edit-lens-hint {
    padding: 6px 14px; font-size: 12px; color: var(--ink-muted); background-color: var(--bg-chrome);
    border-bottom: 1px solid var(--border); text-align: center;
  }
  .pages-stage { position: relative; min-width: 100%; margin: 0 auto; will-change: transform; }
  .paper-sheet { position: absolute; transform: translate3d(-50%, 0, 0); background-color: var(--bg-paper); box-shadow: var(--shadow-paper); border-radius: 2px; overflow: hidden; }
  .paper-sheet.editing-active { overflow: visible; z-index: 4; }
  .page-canvas { width: 100%; height: 100%; display: block; filter: var(--paper-filter); }
</style>
