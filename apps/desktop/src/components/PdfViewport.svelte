<script lang="ts">
  import { Copy, ShieldAlert, Table2 } from 'lucide-svelte';
  import { i18n } from '../i18n/index.svelte';
  import { pageCanvasAction } from '../lib/canvas_action';
  import { extractTableTsv, extractTextSpans } from '../lib/ipc';
  import { studio } from '../lib/store.svelte';
  import type { PageMetrics, TextSpan } from '../lib/types';
  import OcrScanBanner from './OcrScanBanner.svelte';
  import SplitReferencePane from './SplitReferencePane.svelte';
  import ViewportToolOverlay from './ViewportToolOverlay.svelte';

  interface SlotInfo {
    pageIndex: number;
    topPx: number;
    widthPx: number;
    heightPx: number;
  }

  let viewportEl = $state<HTMLDivElement | null>(null);
  let viewportWidth = $state(960);
  let scrollTop = $state(0);
  let viewportHeight = $state(700);
  let transientScale = $state(1);
  let commitDpi = $state(120);
  let debounceTimer: number | null = null;

  let lastDocId = $state<number | null>(null);
  let selectedPage = $state<number | null>(null);
  let selectedText = $state<string>('');
  let spansCache = $state<Record<string, TextSpan[]>>({});

  const doc = $derived(studio.activeDoc);
  const pageGap = 20;

  function nativeRotationDeg(rot: PageMetrics['rotation']): number {
    if (rot === 'Deg90') return 90;
    if (rot === 'Deg180') return 180;
    if (rot === 'Deg270') return 270;
    return 0;
  }

  function effectiveBox(metric: PageMetrics) {
    const left = Math.max(metric.media_box.left, metric.crop_box.left);
    const bottom = Math.max(metric.media_box.bottom, metric.crop_box.bottom);
    const right = Math.min(metric.media_box.right, metric.crop_box.right);
    const top = Math.min(metric.media_box.top, metric.crop_box.top);
    if (right > left && top > bottom) {
      return { left, bottom, right, top };
    }
    return metric.media_box;
  }

  function pageDisplaySize(
    metric: PageMetrics,
    viewRot: number,
    zoom: number,
    maxPaneW?: number,
  ): { w: number; h: number } {
    const box = effectiveBox(metric);
    const rawW = (box.right - box.left) * metric.user_unit;
    const rawH = (box.top - box.bottom) * metric.user_unit;
    const totalRot = (nativeRotationDeg(metric.rotation) + viewRot) % 360;
    const swap = totalRot === 90 || totalRot === 270;
    const baseW = swap ? rawH : rawW;
    const baseH = swap ? rawW : rawH;
    const availW = Math.max(240, (maxPaneW ?? viewportWidth) - 48);
    const fitScale = Math.min(1.24, availW / Math.max(1, baseW));
    return {
      w: Math.round(baseW * fitScale * zoom),
      h: Math.round(baseH * fitScale * zoom),
    };
  }

  $effect(() => {
    const nextId = doc?.docId ?? null;
    if (nextId !== lastDocId) {
      lastDocId = nextId;
      selectedPage = null;
      selectedText = '';
      scrollTop = 0;
      if (viewportEl) {
        viewportEl.scrollTop = 0;
      }
    }
  });

  $effect(() => {
    if (doc) {
      commitDpi = Math.min(240, Math.max(96, Math.round(120 * doc.zoom)));
    }
  });

  const layout = $derived.by(() => {
    if (!doc) return { slots: [] as SlotInfo[], totalHeight: 0 };
    let cursorY = 20;
    const slots: SlotInfo[] = [];
    for (let i = 0; i < doc.metrics.length; i += 1) {
      const { w, h } = pageDisplaySize(doc.metrics[i], doc.viewRotation, doc.zoom);
      slots.push({ pageIndex: i, topPx: cursorY, widthPx: w, heightPx: h });
      cursorY += h + pageGap;
    }
    return { slots, totalHeight: cursorY + 20 };
  });

  const visibleSlots = $derived.by(() => {
    const startY = Math.max(0, scrollTop - 300);
    const endY = scrollTop + viewportHeight + 300;
    const hits = layout.slots.filter(
      (s) => s.topPx + s.heightPx >= startY && s.topPx <= endY,
    );
    return hits.slice(0, 14);
  });

  $effect(() => {
    if (!doc) return;
    for (const slot of visibleSlots) {
      const cacheKey = `${doc.docId}:${slot.pageIndex}`;
      if (!(cacheKey in spansCache)) {
        void extractTextSpans(doc.docId, slot.pageIndex).then((spans) => {
          spansCache = { ...spansCache, [cacheKey]: spans };
        });
      }
    }
  });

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
    if (!event.ctrlKey || !doc) return;
    event.preventDefault();
    const factor = event.deltaY < 0 ? 1.09 : 0.91;
    transientScale = Math.max(0.5, Math.min(2.4, transientScale * factor));
    if (debounceTimer !== null) {
      window.clearTimeout(debounceTimer);
    }
    debounceTimer = window.setTimeout(() => {
      studio.setZoom(doc.zoom * transientScale);
      commitDpi = Math.min(240, Math.max(96, Math.round(120 * doc.zoom)));
      transientScale = 1;
    }, 60);
  }

  async function copySelection(): Promise<void> {
    if (!selectedText) return;
    await navigator.clipboard?.writeText(selectedText);
    studio.showToast(i18n.msg.copiedToast);
    window.getSelection()?.removeAllRanges();
    selectedText = '';
  }

  async function copyTableToExcel(): Promise<void> {
    if (!doc) return;
    const pageIdx = selectedPage ?? doc.currentPage;
    const tsv = await extractTableTsv(doc.docId, pageIdx);
    await navigator.clipboard?.writeText(tsv);
    studio.showToast(i18n.msg.copiedExcelToast);
    window.getSelection()?.removeAllRanges();
    selectedText = '';
  }

  function projectSpanBox(
    rect: TextSpan['rect'],
    box: ReturnType<typeof effectiveBox>,
    rotDeg: number,
  ) {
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

  function captureDomSelection(pageIndex?: number): void {
    const sel = window.getSelection();
    const domSel = sel?.toString().trim() ?? '';
    if (domSel.length === 0) {
      if (selectedText) selectedText = '';
      return;
    }
    const anchor = sel?.anchorNode ?? null;
    const anchorEl = anchor instanceof Element ? anchor : anchor?.parentElement ?? null;
    if (!anchorEl || !viewportEl?.contains(anchorEl) || !anchorEl.closest('.text-layer')) {
      return;
    }
    selectedText = domSel;
    selectedPage = pageIndex ?? doc?.currentPage ?? 0;
  }
</script>

<svelte:document onselectionchange={() => captureDomSelection()} />

{#if doc}
  <div class="viewport-col">
    <OcrScanBanner />
    <div class="viewport-shell">
    {#if selectedText}
      <div class="selection-bar" role="toolbar">
        <button type="button" class="sel-btn" onclick={() => copySelection()}>
          <Copy size={14} /> <span>{i18n.msg.selectCopy}</span>
        </button>
        <button
          type="button"
          class="sel-btn"
          onclick={() => studio.setLens('annotate')}
        >
          <ShieldAlert size={14} /> <span>{i18n.msg.lensAnnotate}</span>
        </button>
        <button type="button" class="sel-btn primary" onclick={() => copyTableToExcel()}>
          <Table2 size={14} /> <span>{i18n.msg.selectExcel}</span>
        </button>
      </div>
    {/if}
    <div
      class="main-pane"
      bind:this={viewportEl}
      bind:clientWidth={viewportWidth}
      bind:clientHeight={viewportHeight}
      onscroll={handleScroll}
      onwheel={handleWheel}
    >

      <div
        class="pages-stage"
        style:height={`${layout.totalHeight}px`}
        style:transform={`translate3d(0, 0, 0) scale(${transientScale})`}
      >
        {#each visibleSlots as slot (slot.pageIndex)}
          <div
            class="paper-sheet"
            style:top={`${slot.topPx}px`}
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

            {#if studio.activeLens === 'annotate' || (studio.activeLens === 'sign' && studio.activeStampToPlace)}
              <ViewportToolOverlay
                docPath={doc.path}
                docTitle={doc.title}
                pageIndex={slot.pageIndex}
                metric={doc.metrics[slot.pageIndex]}
                viewRotation={doc.viewRotation}
              />
            {:else if (spansCache[`${doc.docId}:${slot.pageIndex}`]?.length ?? 0) > 0}
              {@const box = effectiveBox(doc.metrics[slot.pageIndex])}
              {@const totalRot = (nativeRotationDeg(doc.metrics[slot.pageIndex].rotation) + doc.viewRotation) % 360}
              <div
                class="text-layer"
                role="presentation"
                onmouseup={(e) => {
                  if (e.altKey) {
                    studio.toggleSplitView(slot.pageIndex);
                  } else {
                    captureDomSelection(slot.pageIndex);
                  }
                }}
              >
                {#each spansCache[`${doc.docId}:${slot.pageIndex}`] as span}
                  {@const p = projectSpanBox(span.rect, box, totalRot)}
                  {@const hPct = Math.max(0.4, (p.bottom - p.top) * 100)}
                  {@const isQuarter = totalRot === 90 || totalRot === 270}
                  {@const linePx = isQuarter ? (p.right - p.left) * slot.widthPx : hPct * 0.01 * slot.heightPx}
                  {@const fontPx = Math.max(6, Math.round(linePx * 0.88))}
                  <span
                    class="text-span"
                    class:vertical={isQuarter}
                    style:left={`${Math.max(0, p.left * 100)}%`}
                    style:top={`${Math.max(0, p.top * 100)}%`}
                    style:width={`${Math.max(0.5, (p.right - p.left) * 100)}%`}
                    style:height={`${hPct}%`}
                    style:font-size={`${fontPx}px`}
                  >{span.text}{' '}</span>
                {/each}
              </div>
            {/if}
          </div>
        {/each}
      </div>
    </div>

    {#if studio.splitViewEnabled}
      {@const refPage = doc.splitPageIndex ?? doc.currentPage}
      {@const refMetric = doc.metrics[refPage] ?? doc.metrics[0]}
      {@const refSize = pageDisplaySize(refMetric, doc.viewRotation, 1, 440)}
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
  .viewport-col {
    flex: 1;
    min-width: 0;
    height: 100%;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .viewport-shell {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    background-color: var(--bg-desk);
    position: relative;
  }

  .main-pane {
    flex: 1;
    min-width: 0;
    height: 100%;
    overflow: auto;
    position: relative;
  }

  .selection-bar {
    position: absolute;
    top: 12px;
    left: 50%;
    transform: translateX(-50%);
    z-index: 30;
    margin: 0;
    width: fit-content;
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 4px;
    border-radius: 10px;
    border: 1px solid var(--border);
    background-color: var(--bg-chrome);
    box-shadow: var(--shadow-float);
  }

  .sel-btn {
    height: 30px;
    padding: 0 12px;
    border: none;
    border-radius: 6px;
    background: transparent;
    color: var(--ink);
    font-size: 12px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    gap: 8px;
    cursor: pointer;
    white-space: nowrap;
  }

  .sel-btn:hover {
    background-color: var(--bg-desk);
  }

  .sel-btn.primary {
    background-color: var(--accent);
    color: var(--accent-ink);
    font-weight: 600;
  }

  .pages-stage {
    position: relative;
    width: 100%;
    transform-origin: top center;
    will-change: transform;
  }

  .paper-sheet {
    position: absolute;
    left: 50%;
    transform: translate3d(-50%, 0, 0);
    background-color: var(--bg-paper);
    box-shadow: var(--shadow-paper);
    border-radius: 2px;
    overflow: hidden;
  }

  .page-canvas {
    width: 100%;
    height: 100%;
    display: block;
    filter: var(--paper-filter);
  }

  .text-layer {
    position: absolute;
    inset: 0;
    user-select: text;
    -webkit-user-select: text;
  }

  .text-span {
    position: absolute;
    color: transparent;
    line-height: 1;
    white-space: pre;
    overflow: hidden;
    cursor: text;
    user-select: text;
    -webkit-user-select: text;
    border-radius: 2px;
  }

  .text-span.vertical {
    writing-mode: vertical-rl;
  }

  .text-span::selection {
    background: rgba(15, 110, 110, 0.28);
    color: transparent;
  }
</style>
