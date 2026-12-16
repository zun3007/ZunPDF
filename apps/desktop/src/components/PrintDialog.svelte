<script lang="ts">
  import { Printer, X } from 'lucide-svelte';
  import { i18n } from '../i18n/index.svelte';
  import { modalDialog } from '../lib/a11y';
  import { pageCanvasAction } from '../lib/canvas_action';
  import { listPrinters, printDocument } from '../lib/ipc';
  import { renderPagePreviewDataUrl } from '../lib/ipc_stage';
  import { studio } from '../lib/store.svelte';
  import { validatePageRangeSpec } from '../lib/viewport_math';
  import type { PrintDuplexMode, PrintNUp, PrintOptions, PrintPageSubset, PrintScaleMode, PrinterInfo } from '../lib/types';

  type SubsetChoice = PrintPageSubset | 'Current';
  let dialogEl = $state<HTMLDialogElement | null>(null);
  let selectEl = $state<HTMLSelectElement | null>(null);
  let printers = $state<PrinterInfo[]>([]);
  let selectedPrinter = $state<string>('');
  let pageRanges = $state('');
  let subsetChoice = $state<SubsetChoice>('All');
  let copies = $state(1);
  let scale = $state<PrintScaleMode>('FitToPage');
  let nUp = $state<PrintNUp>('One');
  let duplex = $state<PrintDuplexMode>('Simplex');
  let grayscale = $state(false);
  let booklet = $state(false);
  let autoRotate = $state(true);
  let submitting = $state(false);
  let errorMsg = $state<string | null>(null);
  let previewUrls = $state<Record<number, string>>({});
  let pressedOutside = false;

  const doc = $derived(studio.activeDoc);
  const effectiveRanges = $derived(subsetChoice === 'Current' && doc ? String(doc.currentPage + 1) : pageRanges);
  const effectiveSubset = $derived<PrintPageSubset>(subsetChoice === 'Current' ? 'All' : subsetChoice);
  const rangeValid = $derived(subsetChoice === 'Current' || validatePageRangeSpec(pageRanges, doc?.pageCount ?? 1));

  $effect(() => {
    if (!dialogEl) return;
      if (studio.printDialogOpen && !dialogEl.open) {
        errorMsg = null;
        void studio.flushAllDrafts();
        dialogEl.showModal();
      selectEl?.focus();
      void listPrinters().then((items) => {
        printers = items;
        selectedPrinter = items.find((p) => p.is_default)?.name ?? items[0]?.name ?? '';
      });
      previewUrls = {};
    } else if (!studio.printDialogOpen && dialogEl.open) {
      dialogEl.close();
    }
  });

  const selectedPageNumbers = $derived.by(() => {
    const total = doc?.pageCount ?? 1;
    const trimmed = effectiveRanges.trim();
    const indices = new Set<number>();
    if (!trimmed || trimmed.toLowerCase() === 'all') {
      for (let i = 1; i <= total; i += 1) indices.add(i);
    } else {
      for (const raw of trimmed.split(',')) {
        const part = raw.trim();
        if (!part) continue;
        if (part.includes('-')) {
          const [aRaw, bRaw] = part.split('-', 2);
          const a = Number.parseInt(aRaw.trim(), 10);
          const b = Number.parseInt(bRaw.trim(), 10);
          if (Number.isFinite(a) && Number.isFinite(b) && a >= 1 && b >= 1) {
            const lo = Math.min(a, b);
            const hi = Math.min(total, Math.max(a, b));
            for (let k = lo; k <= hi; k += 1) indices.add(k);
          }
        } else {
          const single = Number.parseInt(part, 10);
          if (Number.isFinite(single) && single >= 1 && single <= total) indices.add(single);
        }
      }
    }
    return Array.from(indices)
      .sort((a, b) => a - b)
      .filter((p) => (effectiveSubset === 'Odd' ? p % 2 === 1 : effectiveSubset === 'Even' ? p % 2 === 0 : true));
  });

  const previewSlots = $derived.by(() => {
    const slotCount = nUp === 'Four' ? 4 : nUp === 'Two' || booklet ? 2 : 1;
    const picks = selectedPageNumbers.slice(0, slotCount).map((p) => p - 1);
    while (picks.length < slotCount) picks.push((doc?.pageCount ?? 1) + picks.length);
    return picks;
  });

  $effect(() => {
    if (!studio.printDialogOpen || !doc) return;
    let canceled = false;
    for (const pIdx of previewSlots) {
      if (pIdx >= doc.pageCount || pIdx in previewUrls) continue;
      void renderPagePreviewDataUrl(doc.docId, pIdx, 96)
        .then((url) => { if (!canceled && url) previewUrls = { ...previewUrls, [pIdx]: url }; })
        .catch(() => undefined);
    }
    return () => { canceled = true; };
  });

  const estimatedSheets = $derived.by(() => {
    const pages = selectedPageNumbers.length;
    if (pages === 0) return 0;
    const effectivePages = booklet ? Math.ceil(pages / 4) * 4 : pages;
    const multiplier = scale === 'PosterA3To2A4' && !booklet ? 2 : 1;
    const perSheet = nUp === 'Four' ? 4 : nUp === 'Two' || booklet ? 2 : 1;
    return Math.max(1, Math.ceil((effectivePages * multiplier) / perSheet));
  });

  function forceClose(): void {
    errorMsg = null;
    studio.printDialogOpen = false;
    if (dialogEl) dialogEl.returnValue = '';
  }

  function close(): void {
    if (!submitting) forceClose();
  }

  function isOutside(e: PointerEvent): boolean {
    if (!dialogEl) return false;
    const r = dialogEl.getBoundingClientRect();
    return e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
  }

  async function handleSubmit(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    if (!doc || !rangeValid) return;
    errorMsg = null;
    submitting = true;
    try {
      await studio.flushAllDrafts(doc);
      const options: PrintOptions = {
        printer_name: selectedPrinter || null,
        page_ranges: effectiveRanges,
        subset: effectiveSubset,
        copies: Math.max(1, Number(copies) || 1),
        auto_rotate: autoRotate,
        grayscale,
        scale,
        n_up: nUp,
        booklet,
        duplex,
      };
      const sheets = await printDocument(doc.docId, options);
      studio.showToast(`${i18n.msg.print}: ${sheets}`);
      forceClose();
    } catch (err) {
      errorMsg = String(err);
    } finally {
      submitting = false;
    }
  }
</script>

<dialog
  bind:this={dialogEl}
  use:modalDialog={{ open: studio.printDialogOpen, onClose: close }}
  closedby={submitting ? 'none' : 'any'}
  aria-labelledby="print-dialog-title"
  class="print-dialog"
  oncancel={(e) => {
    e.preventDefault();
    if (!submitting) close();
  }}
  onclose={() => { if (!submitting) close(); }}
  onpointerdown={(e) => (pressedOutside = isOutside(e))}
  onpointerup={(e) => {
    const outside = pressedOutside && isOutside(e);
    pressedOutside = false;
    if (outside && !submitting) close();
  }}
>
  <div class="dialog-header">
    <h1 id="print-dialog-title">{i18n.msg.printTitle}</h1>
    <button type="button" class="close-btn" disabled={submitting} onclick={close} aria-label={i18n.msg.cancel}>
      <X size={16} />
    </button>
  </div>

  <form class="dialog-body" onsubmit={handleSubmit}>
    <div class="preview-col">
      <div class="preview-title">{i18n.msg.printPreviewTitle}</div>
      <div class="sheet-mock" class:gray={grayscale}>
        <div class="sheet-cells" class:cols-2={nUp === 'Four' || nUp === 'Two' || booklet}>
          {#each previewSlots as slotPage (slotPage)}
            {#if doc && slotPage < doc.pageCount}
              {#if previewUrls[slotPage]}
                <img src={previewUrls[slotPage]} alt={`${i18n.msg.pageLabel} ${slotPage + 1}`} class="mini-page-canvas" />
              {:else}
                <canvas
                  class="mini-page-canvas"
                  use:pageCanvasAction={{
                    docId: doc.docId,
                    pageIndex: slotPage,
                    dpi: 96,
                    version: doc.versionBump,
                    rotation: doc.viewRotation,
                    priority: 0,
                  }}
                ></canvas>
              {/if}
            {:else}
              <div class="mini-page"></div>
            {/if}
          {/each}
        </div>
      </div>
      <p class="sheet-estimate tabular-nums">
        {i18n.format(i18n.msg.printSheetsEstimate, { count: estimatedSheets })}
      </p>
    </div>

    <div class="controls-col">
      <label class="field">
        <span>{i18n.msg.printPrinter}</span>
        <select bind:this={selectEl} bind:value={selectedPrinter}>
          {#each printers as p (p.name)}
            <option value={p.name}>
              {p.name}{p.is_default ? ` (${i18n.msg.printDefaultTag})` : ''}
            </option>
          {/each}
        </select>
      </label>

      <div class="two-col">
        <label class="field">
          <span>{i18n.msg.printPages}</span>
          <input type="text" bind:value={pageRanges} disabled={subsetChoice === 'Current'} placeholder={i18n.msg.printPagesHint} />
        </label>
        <label class="field">
          <span>{i18n.msg.printCopies}</span>
          <input type="number" min="1" max="999" bind:value={copies} />
        </label>
      </div>

      <div class="two-col">
        <label class="field">
          <span>{i18n.msg.printSubset}</span>
          <select bind:value={subsetChoice}>
            <option value="All">{i18n.msg.printSubsetAll}</option>
            <option value="Current">{i18n.msg.printSubsetCurrent}</option>
            <option value="Odd">{i18n.msg.printSubsetOdd}</option>
            <option value="Even">{i18n.msg.printSubsetEven}</option>
          </select>
        </label>
        <label class="field">
          <span>{i18n.msg.printNUp}</span>
          <select bind:value={nUp}>
            <option value="One">1</option>
            <option value="Two">2</option>
            <option value="Four">4</option>
          </select>
        </label>
      </div>

      <div class="two-col">
        <label class="field">
          <span>{i18n.msg.printScale}</span>
          <select bind:value={scale}>
            <option value="FitToPage">{i18n.msg.scaleFit}</option>
            <option value="Actual">{i18n.msg.scaleActual}</option>
            <option value="ShrinkToA4">{i18n.msg.scaleShrinkA4}</option>
            <option value="PosterA3To2A4">{i18n.msg.scalePosterA3}</option>
          </select>
        </label>
        <label class="field">
          <span>{i18n.msg.printDuplexLabel}</span>
          <select bind:value={duplex}>
            <option value="Simplex">{i18n.msg.printDuplexSimplex}</option>
            <option value="LongEdge">{i18n.msg.printDuplexLong}</option>
            <option value="ShortEdge">{i18n.msg.printDuplexShort}</option>
          </select>
        </label>
      </div>

      <div class="checks">
        <label class="check-row">
          <input type="checkbox" bind:checked={grayscale} />
          <span>{i18n.msg.printGrayscale}</span>
        </label>
        <label class="check-row">
          <input type="checkbox" bind:checked={booklet} />
          <span>{i18n.msg.printBooklet}</span>
        </label>
        <label class="check-row">
          <input type="checkbox" bind:checked={autoRotate} />
          <span>{i18n.msg.printAutoRotate}</span>
        </label>
      </div>

      {#if !rangeValid}
        <div class="inline-error" role="alert">{i18n.msg.printInvalidRange}</div>
      {:else if errorMsg}
        <div class="inline-error" role="alert">{errorMsg}</div>
      {/if}

      <div class="dialog-footer">
        <button type="button" class="btn-outline" disabled={submitting} onclick={close}>
          {i18n.msg.cancel}
        </button>
        <button type="submit" class="btn-accent" disabled={submitting || !rangeValid || estimatedSheets === 0}>
          <Printer size={15} />
          <span>{i18n.msg.printSubmit}</span>
        </button>
      </div>
    </div>
  </form>
</dialog>

<style>
  .print-dialog { width: min(720px, 94vw); overflow: hidden; }
  .dialog-header { display: flex; align-items: center; justify-content: space-between; padding: 12px 16px; border-bottom: 1px solid var(--border); }
  .dialog-header h1 { margin: 0; font-size: 15px; font-weight: 700; }
  .close-btn { width: 28px; height: 28px; border: none; border-radius: 6px; background: transparent; color: var(--ink-muted); display: inline-flex; align-items: center; justify-content: center; cursor: pointer; }
  .dialog-body { display: grid; grid-template-columns: 220px 1fr; gap: 16px; padding: 16px; max-height: 85vh; overflow-y: auto; }
  @media (max-width: 640px) { .dialog-body { grid-template-columns: 1fr; } }
  .preview-col { display: flex; flex-direction: column; align-items: center; gap: 12px; padding: 12px; border-radius: 10px; background-color: var(--bg-desk); border: 1px solid var(--border); }
  .preview-title, .sheet-estimate { margin: 0; font-size: 12px; color: var(--ink-muted); text-align: center; }
  .sheet-mock { width: 140px; height: 196px; padding: 12px; border-radius: 4px; background-color: #FFFFFF; box-shadow: var(--shadow-paper); display: flex; }
  .sheet-mock.gray { filter: grayscale(1); }
  .sheet-cells { flex: 1; display: grid; grid-template-columns: 1fr; gap: 8px; }
  .sheet-cells.cols-2 { grid-template-columns: 1fr 1fr; }
  .mini-page, .mini-page-canvas { width: 100%; height: 100%; object-fit: contain; border: 1px solid #C9C4B8; background: #FFFFFF; }
  .controls-col { display: flex; flex-direction: column; gap: 12px; }
  .two-col { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; }
  .field { display: flex; flex-direction: column; gap: 4px; font-size: 12px; font-weight: 500; }
  .field input, .field select { height: 32px; padding: 0 8px; border: 1px solid var(--border-control); border-radius: 6px; background-color: var(--bg-desk); color: var(--ink); font-size: 12.5px; }
  .checks { display: flex; flex-direction: column; gap: 8px; }
  .check-row { display: flex; align-items: center; gap: 8px; font-size: 12.5px; cursor: pointer; }
  .inline-error { padding: 8px 12px; border-radius: 8px; background-color: var(--warn-soft); color: var(--warn-ink); font-size: 12px; }
  .dialog-footer { display: flex; justify-content: flex-end; gap: 8px; padding-top: 8px; }
  .btn-accent, .btn-outline { height: 32px; padding: 0 12px; border-radius: 8px; font-size: 12.5px; font-weight: 600; display: inline-flex; align-items: center; gap: 8px; cursor: pointer; }
  .btn-accent { border: none; background-color: var(--accent); color: var(--accent-ink); }
  .btn-outline { border: 1px solid var(--border-control); background: transparent; color: var(--ink); }
  .field input:disabled, .field select:disabled, .close-btn:disabled, .btn-outline:disabled, .btn-accent:disabled { opacity: 0.45; cursor: not-allowed; }
</style>
