<script lang="ts">
  import { Bold, Check, Download, Italic, Minus, Plus, X } from 'lucide-svelte';
  import { i18n } from '../i18n/index.svelte';
  import {
    buildTextEditCommit,
    findOverlappingEditBlock,
    makeManualEditBlock,
    rgbTupleToHex,
  } from '../lib/doc_mutations';
  import { inspectEditableBlocks, ocrPageEditableBlocks } from '../lib/ipc_edit';
  import { installAddon } from '../lib/ipc_phase3';
  import { studio } from '../lib/store.svelte';
  import type { EditableTextBlock, PageMetrics, PdfRect } from '../lib/types';
  import {
    effectiveBox,
    nativeRotationDeg,
    normalizedBoxToPdfRect,
    projectPdfRectToNormalized,
  } from '../lib/viewport_math';

  interface Props {
    docId: number;
    pageIndex: number;
    metric: PageMetrics;
    viewRotation: number;
    heightPx: number;
    versionBump?: number;
    initialTargetRect?: PdfRect | null;
    onAfterEdit?: () => void;
    onAddonInstalled?: () => void;
  }

  let {
    docId, pageIndex, metric, viewRotation, heightPx, versionBump = 0,
    initialTargetRect = null, onAfterEdit, onAddonInstalled,
  }: Props = $props();

  const FONT_PRESETS = ['Arial', 'Times New Roman', 'Courier New', 'Be Vietnam Pro'];
  let loadSeq = 0;
  let prevPageKey = '';
  let isComposing = $state(false);
  let inflightCommit: Promise<void> | null = null;

  let blocks = $state<EditableTextBlock[]>([]);
  let loading = $state(false);
  let ocrAddonMissing = $state(false);
  let installingAddon = $state(false);
  let committing = $state(false);
  let activeBlock = $state<EditableTextBlock | null>(null);
  let draftText = $state('');
  let draftFontFamily = $state('Arial');
  let draftFontSizePt = $state(12);
  let draftBold = $state(false);
  let draftItalic = $state(false);
  let draftColorHex = $state('#18181c');
  let dragBox = $state<{ x0: number; y0: number; x1: number; y1: number } | null>(null);
  let layerEl = $state<HTMLDivElement | null>(null);
  let editorEl = $state<HTMLDivElement | null>(null);
  let toolbarEl = $state<HTMLDivElement | null>(null);

  const box = $derived(effectiveBox(metric));
  const totalRot = $derived((nativeRotationDeg(metric.rotation) + viewRotation) % 360);
  const pageHeightPt = $derived(Math.max(1, box.top - box.bottom));

  function clampNormPct(rect: PdfRect) {
    const n = projectPdfRectToNormalized(rect, box, totalRot);
    const left = Math.max(0, Math.min(1, n.left));
    const top = Math.max(0, Math.min(1, n.top));
    const right = Math.max(left, Math.min(1, n.right));
    const bottom = Math.max(top, Math.min(1, n.bottom));
    return {
      leftPct: left * 100, topPct: top * 100,
      widthPct: Math.max(2, (right - left) * 100),
      heightPct: Math.max(1.6, (bottom - top) * 100),
    };
  }

  function openEditorForBlock(blk: EditableTextBlock): void {
    activeBlock = blk;
    draftText = blk.text;
    draftFontFamily = blk.font_family || 'Arial';
    draftFontSizePt = Math.max(6, Math.min(72, Math.round(blk.font_size_pt || 12)));
    draftBold = blk.is_bold;
    draftItalic = blk.is_italic;
    draftColorHex = rgbTupleToHex(blk.text_color_rgb);
    queueMicrotask(() => {
      if (editorEl) { editorEl.textContent = blk.text; editorEl.focus(); }
    });
  }

  function maxBoundWidthPct(blk: EditableTextBlock, posLeftPct: number, fallbackWidthPct: number): number {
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

  async function loadEditableBlocks(): Promise<void> {
    const seq = ++loadSeq;
    loading = true;
    ocrAddonMissing = false;
    try {
      const vecBlocks = await inspectEditableBlocks(docId, pageIndex);
      if (seq !== loadSeq) return;
      if (vecBlocks.length > 0) {
        blocks = vecBlocks;
        return;
      }
      const ocrBlocks = await ocrPageEditableBlocks(docId, pageIndex);
      if (seq !== loadSeq) return;
      blocks = ocrBlocks;
    } catch (err) {
      if (seq !== loadSeq) return;
      const msg = String(err);
      if (msg.includes('OCR_ADDON_MISSING')) {
        ocrAddonMissing = true;
        blocks = [];
      } else {
        studio.showToast(msg);
      }
    } finally {
      if (seq === loadSeq) loading = false;
    }
  }

  $effect(() => {
    const pageKey = `${docId}:${pageIndex}`;
    void versionBump;
    if (pageKey !== prevPageKey) {
      prevPageKey = pageKey;
      activeBlock = null;
    }
    void loadEditableBlocks();
  });

  $effect(() => {
    if (!initialTargetRect || loading || activeBlock) return;
    const matched = findOverlappingEditBlock(blocks, initialTargetRect);
    const backdrop = blocks.some((b) => b.backdrop === 'RawScan') ? 'RawScan' : 'VectorDigital';
    openEditorForBlock(matched ?? makeManualEditBlock(pageIndex, initialTargetRect, box, backdrop));
  });

  $effect(() => {
    const owner = `${docId}:${pageIndex}`;
    if (!activeBlock) {
      studio.registerInlineEditFlusher(owner, null);
      return;
    }
    studio.registerInlineEditFlusher(owner, () => applyActiveEdit());
    const onPointerDown = (event: PointerEvent) => {
      const target = event.target as Node | null;
      if (editorEl?.contains(target) || toolbarEl?.contains(target)) return;
      void applyActiveEdit();
    };
    window.addEventListener('pointerdown', onPointerDown, true);
    return () => {
      studio.registerInlineEditFlusher(owner, null);
      window.removeEventListener('pointerdown', onPointerDown, true);
    };
  });

  async function applyActiveEdit(): Promise<void> {
    if (inflightCommit) return inflightCommit;
    if (!activeBlock || committing) return;
    const blk = activeBlock;
    const nextText = (editorEl?.innerText ?? draftText).replace(/\r\n/g, '\n');
    const unchanged =
      nextText === blk.text &&
      draftFontFamily === (blk.font_family || 'Arial') &&
      draftFontSizePt === Math.round(blk.font_size_pt || 12) &&
      draftBold === blk.is_bold &&
      draftItalic === blk.is_italic &&
      draftColorHex.toLowerCase() === rgbTupleToHex(blk.text_color_rgb).toLowerCase();
    if (unchanged || (!blk.text && !nextText.trim())) {
      cancelActiveEdit();
      return;
    }

    const commit = buildTextEditCommit(
      blk, nextText, draftFontFamily, draftFontSizePt, draftBold, draftItalic, draftColorHex,
    );
    committing = true;
    const run = (async () => {
      try {
        const ok = await studio.commitInlineTextEdit(commit, docId);
        if (ok) {
          if (activeBlock?.block_id === blk.block_id) activeBlock = null;
          onAfterEdit?.();
        }
      } finally {
        committing = false;
        inflightCommit = null;
      }
    })();
    inflightCommit = run;
    return run;
  }

  function cancelActiveEdit(): void {
    activeBlock = null;
    studio.editTargetHint = null;
  }

  async function handleInstallOcrPack(): Promise<void> {
    installingAddon = true;
    try {
      await installAddon('OcrVietnamesePack', '');
      ocrAddonMissing = false;
      studio.showToast(i18n.msg.addonInstalledOk);
      onAddonInstalled?.();
      await loadEditableBlocks();
    } catch (err) {
      studio.showToast(String(err));
    } finally {
      installingAddon = false;
    }
  }

  function handleLayerPointerDown(event: PointerEvent): void {
    if (event.button !== 0 || activeBlock || event.target !== layerEl || !layerEl) return;
    const r = layerEl.getBoundingClientRect();
    const fx = Math.max(0, Math.min(1, (event.clientX - r.left) / Math.max(1, r.width)));
    const fy = Math.max(0, Math.min(1, (event.clientY - r.top) / Math.max(1, r.height)));
    layerEl.setPointerCapture(event.pointerId);
    dragBox = { x0: fx, y0: fy, x1: fx, y1: fy };
  }

  function handleLayerPointerMove(event: PointerEvent): void {
    if (!dragBox || !layerEl) return;
    const r = layerEl.getBoundingClientRect();
    dragBox = {
      ...dragBox,
      x1: Math.max(0, Math.min(1, (event.clientX - r.left) / Math.max(1, r.width))),
      y1: Math.max(0, Math.min(1, (event.clientY - r.top) / Math.max(1, r.height))),
    };
  }

  function handleLayerPointerUp(event: PointerEvent): void {
    if (!dragBox) return;
    if (layerEl?.hasPointerCapture(event.pointerId)) layerEl.releasePointerCapture(event.pointerId);
    const { x0, y0, x1, y1 } = dragBox;
    dragBox = null;
    if (Math.abs(x1 - x0) < 0.02 || Math.abs(y1 - y0) < 0.012) return;
    const rect = normalizedBoxToPdfRect({ left: x0, top: y0, right: x1, bottom: y1 }, box, totalRot);
    const backdrop = blocks.some((b) => b.backdrop === 'RawScan') ? 'RawScan' : 'VectorDigital';
    openEditorForBlock(makeManualEditBlock(pageIndex, rect, box, backdrop));
  }

  function handleEditorKeydown(event: KeyboardEvent): void {
    if (isComposing || event.isComposing || event.keyCode === 229) return;
    if ((event.ctrlKey || event.metaKey) && event.key === 'Enter') {
      event.preventDefault(); void applyActiveEdit();
    } else if (event.key === 'Escape') {
      event.preventDefault(); cancelActiveEdit();
    }
  }
</script>

<div
  class="edit-layer"
  bind:this={layerEl}
  role="region"
  aria-label={i18n.msg.editHintBanner}
  onpointerdown={handleLayerPointerDown}
  onpointermove={handleLayerPointerMove}
  onpointerup={handleLayerPointerUp}
>
  {#if loading}
    <div class="edit-status-pill" role="status" aria-live="polite">{i18n.msg.editScanDetecting}</div>
  {:else if ocrAddonMissing}
    <div class="ocr-missing-banner" role="region" aria-label={i18n.msg.editAddonMissingNote}>
      <span>{i18n.msg.editAddonMissingNote}</span>
      <button type="button" class="ocr-install-cta" disabled={installingAddon} onclick={handleInstallOcrPack}>
        <Download size={13} />
        <span>{installingAddon ? i18n.msg.addonInstalling : i18n.msg.editInstallOcrNow}</span>
      </button>
    </div>
  {/if}

  {#each blocks as blk (blk.block_id)}
    {#if activeBlock?.block_id !== blk.block_id}
      {@const pos = clampNormPct(blk.rect)}
      <button
        type="button"
        class="edit-block-hit"
        aria-label={blk.text || i18n.msg.ctxEditLine}
        style:left={`${pos.leftPct}%`} style:top={`${pos.topPct}%`}
        style:width={`${pos.widthPct}%`} style:height={`${pos.heightPct}%`}
        onclick={() => openEditorForBlock(blk)}
      ></button>
    {/if}
  {/each}

  {#if dragBox}
    <div
      class="edit-drag-box"
      style:left={`${Math.min(dragBox.x0, dragBox.x1) * 100}%`}
      style:top={`${Math.min(dragBox.y0, dragBox.y1) * 100}%`}
      style:width={`${Math.abs(dragBox.x1 - dragBox.x0) * 100}%`}
      style:height={`${Math.abs(dragBox.y1 - dragBox.y0) * 100}%`}
    ></div>
  {/if}

  {#if activeBlock}
    {@const pos = clampNormPct(activeBlock.rect)}
    {@const maxWidthPct = Math.min(100 - pos.leftPct, maxBoundWidthPct(activeBlock, pos.leftPct, pos.widthPct))}
    {@const scaledFontPx = Math.max(12, Number(((draftFontSizePt / pageHeightPt) * heightPx).toFixed(1)))}
    {@const toolbarAbove = (pos.topPct * heightPx) / 100 >= 46}
    {@const spaceBelowPx = ((100 - (pos.topPct + pos.heightPct)) * heightPx) / 100}

    <div
      bind:this={toolbarEl}
      class="edit-mini-toolbar"
      role="toolbar"
      aria-label={i18n.msg.lensEdit}
      style:left={`clamp(4px, ${pos.leftPct}%, max(4px, calc(100% - 440px)))`}
      style:top={toolbarAbove ? `calc(${pos.topPct}% - 6px)` : spaceBelowPx >= 46 ? `calc(${pos.topPct + pos.heightPct}% + 6px)` : '8px'}
      style:transform={toolbarAbove ? 'translateY(-100%)' : 'none'}
    >
      <select class="tb-select" aria-label={i18n.msg.editFontFamilyLabel} bind:value={draftFontFamily}>
        {#if draftFontFamily && !FONT_PRESETS.includes(draftFontFamily)}
          <option value={draftFontFamily}>{draftFontFamily}</option>
        {/if}
        {#each FONT_PRESETS as preset (preset)}
          <option value={preset}>{preset}</option>
        {/each}
      </select>
      <button type="button" class="tb-btn" aria-label={i18n.msg.editFontSizeDown} onclick={() => (draftFontSizePt = Math.max(6, draftFontSizePt - 1))}>
        <Minus size={13} />
      </button>
      <span class="tb-size">{draftFontSizePt}</span>
      <button type="button" class="tb-btn" aria-label={i18n.msg.editFontSizeUp} onclick={() => (draftFontSizePt = Math.min(72, draftFontSizePt + 1))}>
        <Plus size={13} />
      </button>
      <button type="button" class="tb-btn" class:pressed={draftBold} aria-pressed={draftBold} aria-label={i18n.msg.editFontBold} onclick={() => (draftBold = !draftBold)}>
        <Bold size={13} />
      </button>
      <button type="button" class="tb-btn" class:pressed={draftItalic} aria-pressed={draftItalic} aria-label={i18n.msg.editFontItalic} onclick={() => (draftItalic = !draftItalic)}>
        <Italic size={13} />
      </button>
      <input type="color" class="tb-color" aria-label={i18n.msg.editColorLabel} bind:value={draftColorHex} />
      <button type="button" class="tb-action apply" disabled={committing} aria-label={i18n.msg.editApplyBlock} title={`${i18n.msg.editApplyBlock} (Ctrl+Enter)`} onclick={() => void applyActiveEdit()}>
        <Check size={13} /> <span>{i18n.msg.editApplyBlock}</span>
      </button>
      <button type="button" class="tb-btn" disabled={committing} aria-label={i18n.msg.editCancelBlock} title={`${i18n.msg.editCancelBlock} (Esc)`} onclick={cancelActiveEdit}>
        <X size={13} />
      </button>
    </div>

    <div
      bind:this={editorEl}
      class="inline-editor"
      contenteditable="true"
      role="textbox"
      tabindex="0"
      aria-multiline="true"
      aria-label={i18n.msg.lensEdit}
      style:left={`${pos.leftPct}%`} style:top={`${pos.topPct}%`}
      style:min-width={`${pos.widthPct}%`} style:max-width={`${maxWidthPct}%`} style:min-height={`${pos.heightPct}%`}
      style:font-family={draftFontFamily} style:font-size={`${scaledFontPx}px`}
      style:font-weight={draftBold ? '700' : '400'} style:font-style={draftItalic ? 'italic' : 'normal'}
      style:color={draftColorHex}
      style:background-color={`rgb(${activeBlock.sampled_bg_rgb[0]}, ${activeBlock.sampled_bg_rgb[1]}, ${activeBlock.sampled_bg_rgb[2]})`}
      oncompositionstart={() => (isComposing = true)}
      oncompositionend={() => { isComposing = false; if (editorEl) draftText = editorEl.innerText; }}
      oninput={(e) => (draftText = (e.currentTarget as HTMLDivElement).innerText)}
      onkeydown={handleEditorKeydown}
    ></div>
  {/if}
</div>

<style>
  .edit-layer { position: absolute; inset: 0; z-index: 6; cursor: crosshair; }
  .edit-status-pill {
    position: absolute; top: 10px; left: 50%; transform: translateX(-50%); z-index: 12;
    padding: 5px 12px; border-radius: 999px; border: 1px solid var(--border-strong);
    background-color: var(--bg-chrome); color: var(--ink); font-size: 12px; font-weight: 500; box-shadow: var(--shadow-paper);
  }
  .ocr-missing-banner {
    position: absolute; top: 10px; left: 50%; transform: translateX(-50%); z-index: 12;
    display: flex; align-items: center; gap: 10px; max-width: 92%; padding: 7px 12px;
    border-radius: 8px; border: 1px solid var(--border-strong); background-color: var(--warn-soft);
    color: var(--warn-ink); font-size: 12px; font-weight: 500; box-shadow: var(--shadow-paper);
  }
  .ocr-install-cta {
    display: inline-flex; align-items: center; gap: 5px; padding: 5px 10px; border: none; border-radius: 6px;
    background-color: var(--accent); color: var(--accent-ink); font-size: 12px; font-weight: 600; cursor: pointer; flex-shrink: 0;
  }
  .edit-block-hit {
    position: absolute; padding: 0; border: 1px dashed color-mix(in srgb, var(--accent) 42%, transparent);
    border-radius: 2px; background: transparent; cursor: text; transition: border-color 110ms ease, background-color 110ms ease;
  }
  .edit-block-hit:hover, .edit-block-hit:focus-visible { border-color: var(--accent); background: color-mix(in srgb, var(--accent) 10%, transparent); }
  .edit-drag-box { position: absolute; border: 1.5px dashed var(--accent); background: color-mix(in srgb, var(--accent) 12%, transparent); pointer-events: none; }
  .edit-mini-toolbar {
    position: absolute; z-index: 15; display: flex; flex-wrap: wrap; align-items: center; gap: 8px; padding: 4px 6px;
    max-width: calc(100% - 8px);
    border-radius: 8px; border: 1px solid var(--border-strong); background-color: var(--bg-chrome); box-shadow: var(--shadow-float);
  }
  .tb-select { height: 28px; padding: 0 6px; border: 1px solid var(--border); border-radius: 5px; background-color: var(--bg-paper); color: var(--ink); font-size: 12px; }
  .tb-btn {
    width: 28px; height: 28px; display: inline-flex; align-items: center; justify-content: center;
    border: 1px solid transparent; border-radius: 5px; background: transparent; color: var(--ink); cursor: pointer;
  }
  .tb-btn:hover { background-color: var(--bg-chrome-subtle); }
  .tb-btn.pressed { background-color: var(--accent-soft); color: var(--accent); border-color: var(--accent); }
  .tb-size { min-width: 22px; text-align: center; font-family: var(--font-mono); font-size: 12px; color: var(--ink); }
  .tb-color { width: 28px; height: 28px; padding: 0; border: 1px solid var(--border); border-radius: 4px; cursor: pointer; }
  .tb-action.apply {
    display: inline-flex; align-items: center; gap: 4px; height: 28px; padding: 0 9px;
    border: none; border-radius: 5px; background-color: var(--accent); color: var(--accent-ink); font-size: 12px; font-weight: 600; cursor: pointer;
  }
  .inline-editor {
    position: absolute; z-index: 14; padding: 1px 3px; line-height: 1.15; border: 1.5px solid var(--accent);
    border-radius: 3px; white-space: pre-wrap; word-break: break-word; box-shadow: var(--shadow-paper);
    user-select: text; -webkit-user-select: text;
  }
</style>
