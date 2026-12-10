<script lang="ts">
  import { onDestroy } from 'svelte';
  import { flip } from 'svelte/animate';
  import { cubicOut } from 'svelte/easing';
  import { scale } from 'svelte/transition';
  import {
    ArrowLeft, ArrowRight, Copy, FileDown, FilePlus2, FileSpreadsheet, ImagePlus,
    Minimize2, RotateCw, Save, Sparkles, Trash2, Undo2,
  } from 'lucide-svelte';
  import { i18n } from '../i18n/index.svelte';
  import { pageCanvasAction } from '../lib/canvas_action';
  import { closeDocument, openDocument, pickPdfFilesDialog } from '../lib/ipc';
  import {
    cleanupTempPdf, imagesToTempPdf, organizeDocument, pickImageFilesDialog, pickSavePdfDialog,
  } from '../lib/ipc_office';
  import { findCardUidUnderPointer, reorderListByUid } from '../lib/organize_dnd';
  import { studio } from '../lib/store.svelte';
  import type { PageOpSpec } from '../lib/types';

  interface OrganizeCard {
    uid: string;
    sourcePath: string | null;
    sourceDocId: number;
    sourcePageIndex: number;
    rotateDelta: number;
    deleted: boolean;
    label: string;
  }

  type CardSize = 'sm' | 'md' | 'lg';
  const SIZE_DPI: Record<CardSize, number> = { sm: 96, md: 120, lg: 150 };
  const reducedMotion = typeof window !== 'undefined' && window.matchMedia('(prefers-reduced-motion: reduce)').matches;

  let items = $state<OrganizeCard[]>([]);
  let selectedUids = $state<Set<string>>(new Set());
  let cardSize = $state<CardSize>('md');
  let lastInitDocKey = '';
  let draggingUid = $state<string | null>(null);
  let pendingDrag: { uid: string; startX: number; startY: number } | null = null;
  let saving = $state(false);
  let showToolsMenu = $state(false);
  $effect(() => { if (studio.toolsModalOpen || studio.compressModalOpen) showToolsMenu = false; });
  let extOpenedDocIds: number[] = [];
  let extTempPaths: string[] = [];

  const doc = $derived(studio.activeDoc);
  const activeCount = $derived(items.filter((it) => !it.deleted).length);
  const selectedCount = $derived(selectedUids.size);

  async function releaseExternalDocs(): Promise<void> {
    const staleIds = extOpenedDocIds.splice(0, extOpenedDocIds.length);
    const stalePaths = extTempPaths.splice(0, extTempPaths.length);
    await Promise.all(staleIds.map((id) => closeDocument(id).catch(() => undefined)));
    await Promise.all(stalePaths.map((p) => cleanupTempPdf(p).catch(() => undefined)));
  }

  onDestroy(() => {
    void releaseExternalDocs();
  });

  function buildInitialCards(docId: number, pageCount: number): OrganizeCard[] {
    return Array.from({ length: pageCount }, (_, idx) => ({
      uid: `base-${docId}-${idx}`,
      sourcePath: null,
      sourceDocId: docId,
      sourcePageIndex: idx,
      rotateDelta: 0,
      deleted: false,
      label: `${i18n.msg.pageLabel} ${idx + 1}`,
    }));
  }

  function syncOrganizeDraft(nextItems: OrganizeCard[]): void {
    if (!doc) return;
    if (nextItems.every((it) => !it.sourcePath && !it.deleted)) {
      const ops: PageOpSpec[] = nextItems.map((it) => ({
        source_path: null,
        source_page_index: it.sourcePageIndex,
        rotate_delta: it.rotateDelta,
      }));
      studio.organizeDraftsByTab = { ...studio.organizeDraftsByTab, [doc.tabId]: ops };
    }
  }

  function clearOrganizeDraft(): void {
    if (!doc || !(doc.tabId in studio.organizeDraftsByTab)) return;
    const next = { ...studio.organizeDraftsByTab };
    delete next[doc.tabId];
    studio.organizeDraftsByTab = next;
  }

  function resetDraft(): void {
    if (!doc) return;
    void releaseExternalDocs();
    clearOrganizeDraft();
    selectedUids = new Set();
    lastInitDocKey = `${doc.docId}:${doc.pageCount}`;
    items = buildInitialCards(doc.docId, doc.pageCount);
  }

  $effect(() => {
    if (!doc) {
      void releaseExternalDocs();
      items = [];
      selectedUids = new Set();
      lastInitDocKey = '';
      return;
    }
    const key = `${doc.docId}:${doc.pageCount}`;
    if (key !== lastInitDocKey && studio.activeLens === 'organize') {
      void releaseExternalDocs();
      selectedUids = new Set();
      lastInitDocKey = key;
      const saved = studio.organizeDraftsByTab[doc.tabId];
      if (saved && saved.length > 0 && saved.every((op) => !op.source_path)) {
        items = saved.map((op, i) => ({
          uid: `draft-${doc.docId}-${op.source_page_index}-${i}`,
          sourcePath: null,
          sourceDocId: doc.docId,
          sourcePageIndex: op.source_page_index,
          rotateDelta: op.rotate_delta,
          deleted: false,
          label: `${i18n.msg.pageLabel} ${op.source_page_index + 1}`,
        }));
      } else {
        items = buildInitialCards(doc.docId, doc.pageCount);
      }
    }
  });

  function startPointerCandidate(e: PointerEvent, uid: string): void {
    if (e.button !== 0) return;
    if ((e.target as HTMLElement | null)?.closest('button, input, label')) return;
    pendingDrag = { uid, startX: e.clientX, startY: e.clientY };
  }

  function handleWindowPointerMove(e: PointerEvent): void {
    if (!pendingDrag && !draggingUid) return;
    if (pendingDrag && !draggingUid) {
      if (Math.hypot(e.clientX - pendingDrag.startX, e.clientY - pendingDrag.startY) < 6) return;
      draggingUid = pendingDrag.uid;
    }
    if (!draggingUid) return;
    const hoverUid = findCardUidUnderPointer(e.clientX, e.clientY);
    if (hoverUid && hoverUid !== draggingUid) {
      items = reorderListByUid(items, draggingUid, hoverUid);
    }
  }

  function endPointerDrag(): void {
    if (draggingUid) syncOrganizeDraft(items);
    pendingDrag = null;
    draggingUid = null;
  }

  function toggleSelect(uid: string): void {
    const next = new Set(selectedUids);
    if (next.has(uid)) next.delete(uid);
    else next.add(uid);
    selectedUids = next;
  }

  function moveCard(uid: string, delta: number): void {
    const idx = items.findIndex((it) => it.uid === uid);
    const next = idx + delta;
    if (idx < 0 || next < 0 || next >= items.length) return;
    items = reorderListByUid(items, uid, items[next].uid);
    syncOrganizeDraft(items);
  }

  function duplicateCard(uid: string): void {
    const idx = items.findIndex((it) => it.uid === uid);
    if (idx < 0) return;
    const src = items[idx];
    const clone: OrganizeCard = { ...src, uid: `${src.uid}-dup-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`, deleted: false };
    const copy = [...items];
    copy.splice(idx + 1, 0, clone);
    items = copy;
    syncOrganizeDraft(items);
  }

  function rotateCard(uid: string): void {
    items = items.map((it) => (it.uid === uid ? { ...it, rotateDelta: (it.rotateDelta + 90) % 360 } : it));
    syncOrganizeDraft(items);
  }

  function toggleDelete(uid: string): void {
    items = items.map((it) => (it.uid === uid ? { ...it, deleted: !it.deleted } : it));
  }

  function batchRotateSelected(): void {
    items = items.map((it) => (selectedUids.has(it.uid) ? { ...it, rotateDelta: (it.rotateDelta + 90) % 360 } : it));
    syncOrganizeDraft(items);
  }

  function batchDeleteSelected(): void {
    items = items.map((it) => (selectedUids.has(it.uid) ? { ...it, deleted: true } : it));
    selectedUids = new Set();
  }

  async function saveSubset(cards: OrganizeCard[], defaultPrefix: string): Promise<void> {
    if (!doc || cards.length === 0) return;
    const outPath = await pickSavePdfDialog(`${defaultPrefix}-${doc.title}`);
    if (!outPath) return;
    saving = true;
    try {
      const ops: PageOpSpec[] = cards.map((it) => ({
        source_path: it.sourcePath,
        source_page_index: it.sourcePageIndex,
        rotate_delta: it.rotateDelta,
      }));
      await organizeDocument(doc.path, ops, outPath, doc.password);
      await releaseExternalDocs();
      clearOrganizeDraft();
      lastInitDocKey = '';
      if (!outPath.startsWith('preview://')) {
        await studio.openOrReloadPath(outPath, doc.password);
      } else {
        studio.showToast(`${i18n.msg.organizeSave}: ${ops.length} ${i18n.msg.pageLabel.toLowerCase()}`);
      }
      studio.setLens('read');
    } catch (err) {
      studio.showToast(String(err));
    } finally {
      saving = false;
    }
  }

  async function handleInsertPdf(): Promise<void> {
    if (!doc) return;
    const picked = await pickPdfFilesDialog();
    if (picked.length === 0) return;
    const appended: OrganizeCard[] = [];
    for (const extPath of picked) {
      try {
        const opened = await openDocument(extPath);
        extOpenedDocIds.push(opened.doc_id);
        const fileName = extPath.split(/[/\\]/).pop() ?? 'PDF';
        const stamp = Date.now();
        for (let p = 0; p < opened.page_count; p += 1) {
          appended.push({
            uid: `ext-${stamp}-${opened.doc_id}-${p}`,
            sourcePath: extPath.startsWith('preview://') ? null : extPath,
            sourceDocId: opened.doc_id,
            sourcePageIndex: p,
            rotateDelta: 0,
            deleted: false,
            label: `+ ${fileName} (${p + 1})`,
          });
        }
      } catch (err) {
        studio.showToast(String(err));
      }
    }
    if (appended.length > 0) items = [...items, ...appended];
  }

  async function handleAddImages(): Promise<void> {
    if (!doc) return;
    const imgs = await pickImageFilesDialog(true);
    if (imgs.length === 0) return;
    try {
      const tempOut = await imagesToTempPdf(imgs);
      extTempPaths.push(tempOut);
      const opened = await openDocument(tempOut);
      extOpenedDocIds.push(opened.doc_id);
      const stamp = Date.now();
      const extra: OrganizeCard[] = Array.from({ length: opened.page_count }, (_, idx) => ({
        uid: `img-${stamp}-${opened.doc_id}-${idx}`,
        sourcePath: tempOut.startsWith('preview://') ? null : tempOut,
        sourceDocId: opened.doc_id,
        sourcePageIndex: idx,
        rotateDelta: 0,
        deleted: false,
        label: `+ ${i18n.msg.pageLabel} (${idx + 1})`,
      }));
      items = [...items, ...extra];
    } catch (err) {
      studio.showToast(String(err));
    }
  }
</script>

<svelte:window onpointermove={handleWindowPointerMove} onpointerup={endPointerDrag} onpointercancel={endPointerDrag} onpointerdown={(e) => { if (showToolsMenu && !(e.target instanceof Element && e.target.closest('.tools-menu-wrap'))) showToolsMenu = false; }} onkeydown={(e) => { if (e.key === 'Escape') showToolsMenu = false; }} />

{#if doc}
  <section class="organize-workspace" aria-label={i18n.msg.lensOrganize}>
    <header class="organize-bar">
      <div class="bar-meta">
        <strong>{i18n.msg.qaOrganize}</strong>
        <span class="tabular-nums">
          {i18n.msg.organizeActiveCount.replace('{active}', String(activeCount)).replace('{total}', String(items.length))}
        </span>
        <span class="hint-chip">{i18n.msg.organizeDragHint}</span>
      </div>

      <div class="bar-actions">
        <div class="size-seg" role="group" aria-label={i18n.msg.organizeCardSizeLabel}>
          {#each (['sm', 'md', 'lg'] as const) as sz}
            <button type="button" class="seg-chip" class:selected={cardSize === sz} aria-pressed={cardSize === sz} onclick={() => (cardSize = sz)}>
              {sz === 'sm' ? i18n.msg.organizeSizeSm : sz === 'md' ? i18n.msg.organizeSizeMd : i18n.msg.organizeSizeLg}
            </button>
          {/each}
        </div>
        <button type="button" class="btn-outline" onclick={() => resetDraft()}><Undo2 size={14} /><span>{i18n.msg.organizeReset}</span></button>
        <button type="button" class="btn-outline" onclick={() => handleInsertPdf()}><FilePlus2 size={14} /><span>{i18n.msg.organizeInsertPdf}</span></button>
        <button type="button" class="btn-outline" onclick={() => handleAddImages()}><ImagePlus size={14} /><span>{i18n.msg.organizeAddImages}</span></button>
        <div class="tools-menu-wrap">
          <button type="button" class="btn-outline" aria-haspopup="menu" aria-expanded={showToolsMenu} onclick={() => (showToolsMenu = !showToolsMenu)}>
            <Sparkles size={14} /><span>{i18n.msg.toolsMenu}</span>
          </button>
          {#if showToolsMenu}
            <div class="tools-menu-pop" role="menu">
              <button type="button" role="menuitem" onclick={() => { studio.toolsModalTab = 'watermark'; studio.toolsModalOpen = true; }}><Sparkles size={14} /><span>{i18n.msg.organizeToolsBtn}</span></button>
              <button type="button" role="menuitem" onclick={() => (studio.compressModalOpen = true)}><Minimize2 size={14} /><span>{i18n.msg.organizeCompressBtn}</span></button>
              <button type="button" role="menuitem" onclick={() => { studio.toolsModalTab = 'export'; studio.toolsModalOpen = true; }}><FileSpreadsheet size={14} /><span>{i18n.msg.organizeExportBtn}</span></button>
            </div>
          {/if}
        </div>
        <button type="button" class="btn-primary" disabled={saving || activeCount === 0} onclick={() => saveSubset(items.filter((i) => !i.deleted), 'organized')}>
          <Save size={14} /><span>{i18n.msg.organizeSave}</span>
        </button>
      </div>
    </header>

    {#if selectedCount > 0}
      <div class="batch-strip">
        <strong>{i18n.msg.organizeClearSelection.replace('{count}', String(selectedCount))}</strong>
        <button type="button" class="btn-outline" onclick={() => batchRotateSelected()}><RotateCw size={13} /><span>{i18n.msg.organizeRotateSelected}</span></button>
        <button type="button" class="btn-outline" onclick={() => batchDeleteSelected()}><Trash2 size={13} /><span>{i18n.msg.organizeDeleteSelected}</span></button>
        <button type="button" class="btn-primary" disabled={saving} onclick={() => saveSubset(items.filter((i) => selectedUids.has(i.uid) && !i.deleted), 'extracted')}>
          <FileDown size={13} /><span>{i18n.msg.organizeExtractSelected}</span>
        </button>
        <button type="button" class="btn-outline" onclick={() => (selectedUids = new Set())}>{i18n.msg.cancel}</button>
      </div>
    {/if}

    <div class="grid-scroll">
      <div class="page-grid" class:size-sm={cardSize === 'sm'} class:size-lg={cardSize === 'lg'}>
        {#each items as card, idx (card.uid)}
          <article
            data-card-uid={card.uid}
            class="page-card"
            class:deleted={card.deleted}
            class:is-current={!card.sourcePath && card.sourcePageIndex === doc.currentPage}
            class:is-dragging={draggingUid === card.uid}
            class:is-selected={selectedUids.has(card.uid)}
            animate:flip={{ duration: reducedMotion ? 0 : 220, easing: cubicOut }}
            in:scale={{ duration: reducedMotion ? 0 : 170, start: 0.94 }}
            onpointerdown={(e) => startPointerCandidate(e, card.uid)}
            ondblclick={() => {
              if (!card.sourcePath && doc) {
                studio.jumpToPage(card.sourcePageIndex);
                studio.setLens('read');
              }
            }}
          >
            <div class="thumb-frame">
              <label class="card-select" title={i18n.msg.organizeSelectPage}>
                <input
                  type="checkbox"
                  aria-label={`${i18n.msg.organizeSelectPage} ${idx + 1}`}
                  checked={selectedUids.has(card.uid)}
                  onchange={() => toggleSelect(card.uid)}
                />
              </label>
              <span class="page-badge tabular-nums">#{idx + 1}</span>
              <canvas
                class="thumb-canvas"
                use:pageCanvasAction={{
                  docId: card.sourceDocId,
                  pageIndex: card.sourcePageIndex,
                  dpi: SIZE_DPI[cardSize],
                  version: doc.versionBump,
                  rotation: card.rotateDelta,
                  priority: 0,
                }}
              ></canvas>
            </div>
            <div class="card-footer">
            <button type="button" class="card-title-btn tabular-nums" disabled={Boolean(card.sourcePath)} onclick={() => { if (!card.sourcePath && doc) { studio.jumpToPage(card.sourcePageIndex); studio.setLens('read'); } }}>#{idx + 1} · {card.label}</button>
              <div class="card-controls">
                <button type="button" class="mini-btn" disabled={idx === 0} onclick={() => moveCard(card.uid, -1)} title={i18n.msg.organizeMoveLeft} aria-label={i18n.msg.organizeMoveLeft}><ArrowLeft size={14} /></button>
                <button type="button" class="mini-btn" disabled={idx === items.length - 1} onclick={() => moveCard(card.uid, 1)} title={i18n.msg.organizeMoveRight} aria-label={i18n.msg.organizeMoveRight}><ArrowRight size={14} /></button>
                <button type="button" class="mini-btn" onclick={() => duplicateCard(card.uid)} title={i18n.msg.organizeDuplicate} aria-label={i18n.msg.organizeDuplicate}><Copy size={14} /></button>
                <button type="button" class="mini-btn" onclick={() => rotateCard(card.uid)} title={i18n.msg.organizeRotate} aria-label={i18n.msg.organizeRotate}><RotateCw size={14} /></button>
                <button type="button" class="mini-btn" class:danger={!card.deleted} onclick={() => toggleDelete(card.uid)} title={card.deleted ? i18n.msg.organizeRestore : i18n.msg.organizeDelete} aria-label={card.deleted ? i18n.msg.organizeRestore : i18n.msg.organizeDelete}>
                  {#if card.deleted}<Undo2 size={14} />{:else}<Trash2 size={14} />{/if}
                </button>
              </div>
            </div>
          </article>
        {/each}
      </div>
    </div>
  </section>
{/if}

<style>
  .organize-workspace { flex: 1; min-width: 0; display: flex; flex-direction: column; background-color: var(--bg-desk); overflow: hidden; }
  .organize-bar { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 10px; padding: 10px 16px; background-color: var(--bg-chrome); border-bottom: 1px solid var(--border); }
  .bar-meta { display: flex; flex-wrap: wrap; align-items: center; gap: 10px; }
  .bar-meta strong { font-size: 13.5px; }
  .bar-meta span { font-size: 12px; color: var(--ink-muted); }
  .hint-chip { padding: 2px 8px; border-radius: 999px; background: var(--accent-soft); color: var(--accent) !important; font-weight: 500; }
  .bar-actions, .batch-strip { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }
  .batch-strip { padding: 8px 16px; background: var(--accent-soft); border-bottom: 1px solid var(--accent); font-size: 12px; }
  .size-seg { display: inline-flex; padding: 2px; border-radius: 7px; background: var(--bg-desk); border: 1px solid var(--border); gap: 8px; }
  .seg-chip { height: 26px; padding: 0 9px; border: none; border-radius: 5px; background: transparent; color: var(--ink-muted); font-size: 12px; font-weight: 600; cursor: pointer; }
  .seg-chip.selected { background: var(--tab-active-bg, var(--bg-paper)); color: var(--ink); box-shadow: 0 1px 2px rgba(0, 0, 0, 0.08); }
  .grid-scroll { flex: 1; overflow-y: auto; padding: 20px; }
  .page-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(256px, 1fr)); gap: 18px; }
  .page-grid.size-sm { grid-template-columns: repeat(auto-fill, minmax(196px, 1fr)); gap: 14px; }
  .page-grid.size-lg { grid-template-columns: repeat(auto-fill, minmax(336px, 1fr)); gap: 22px; }
  .page-card { position: relative; display: flex; flex-direction: column; gap: 10px; padding: 8px; border-radius: 14px; border: 1.5px solid var(--border); background-color: var(--bg-chrome); cursor: grab; touch-action: none; transition: transform 160ms cubic-bezier(0.22, 1, 0.36, 1), box-shadow 160ms ease, border-color 140ms ease, opacity 140ms ease; }
  .page-card:hover { border-color: var(--accent); transform: translateY(-2px); box-shadow: var(--shadow-paper); }
  .page-card.is-dragging { cursor: grabbing; transform: scale(1.03); border-color: var(--accent); box-shadow: var(--shadow-float); z-index: 20; opacity: 0.92; }
  .page-card.is-current { border-color: var(--accent); box-shadow: var(--shadow-paper); }
  .page-card.is-selected { border-color: var(--accent); background: var(--accent-soft); }
  .page-card.deleted { opacity: 0.45; border-style: dashed; }
  .thumb-frame { position: relative; height: 320px; display: flex; align-items: center; justify-content: center; background-color: var(--bg-desk); border-radius: 6px; overflow: hidden; padding: 10px; }
  .size-sm .thumb-frame { height: 228px; }
  .size-lg .thumb-frame { height: 420px; }
  .card-select { position: absolute; top: 8px; left: 8px; z-index: 3; width: 28px; height: 28px; border-radius: 6px; background: var(--bg-chrome); border: 1px solid var(--border); display: inline-flex; align-items: center; justify-content: center; cursor: pointer; }
  .card-select input { width: 24px; height: 24px; margin: 0; accent-color: var(--accent); cursor: pointer; }
  .page-badge { position: absolute; top: 8px; right: 8px; z-index: 3; padding: 2px 7px; border-radius: 6px; background: var(--bg-chrome); border: 1px solid var(--border); font-size: 12px; font-weight: 600; color: var(--ink); }
  .thumb-canvas { max-width: 100%; max-height: 100%; background-color: var(--bg-paper); box-shadow: var(--shadow-paper); pointer-events: none; }
  .card-footer { display: flex; flex-direction: column; gap: 8px; }
  .card-title-btn { min-height: 24px; padding: 2px 0; border: none; background: transparent; text-align: left; font-size: 12px; font-weight: 500; color: var(--ink-muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; cursor: pointer; }
  .card-title-btn:hover:not(:disabled) { color: var(--accent); text-decoration: underline; }
  .card-title-btn:disabled { cursor: default; }
  .card-controls { display: grid; grid-template-columns: repeat(5, 1fr); gap: 8px; }
  .mini-btn { height: 30px; display: inline-flex; align-items: center; justify-content: center; border: 1px solid var(--border); border-radius: 7px; background-color: var(--bg-desk); color: var(--ink-muted); cursor: pointer; transition: background-color 120ms ease, color 120ms ease; }
  .mini-btn:hover:not(:disabled) { color: var(--ink); border-color: var(--border-strong); background: var(--bg-chrome); }
  .mini-btn:disabled { opacity: 0.35; cursor: not-allowed; }
  .mini-btn.danger:hover { color: var(--danger); border-color: var(--danger); }
  .btn-outline, .btn-primary { height: 32px; padding: 0 11px; border-radius: 8px; font-size: 12px; font-weight: 600; display: inline-flex; align-items: center; gap: 6px; cursor: pointer; white-space: nowrap; }
  .btn-outline { border: 1px solid var(--border-control); background-color: var(--bg-chrome); color: var(--ink); }
  .btn-outline:hover { background-color: var(--bg-desk); }
  .btn-primary { border: none; background-color: var(--accent); color: var(--accent-ink); }
  .btn-primary:hover:not(:disabled) { background-color: var(--accent-hover); }
  .btn-primary:disabled { opacity: 0.45; cursor: not-allowed; }
  .tools-menu-wrap { position: relative; }
  .tools-menu-pop { position: absolute; right: 0; top: calc(100% + 6px); z-index: 30; min-width: 176px; padding: 6px; border-radius: 10px; border: 1px solid var(--border); background: var(--bg-chrome); box-shadow: var(--shadow-float); display: flex; flex-direction: column; gap: 4px; }
  .tools-menu-pop button { min-height: 32px; padding: 0 10px; border: none; border-radius: 6px; background: transparent; color: var(--ink); font-size: 12px; font-weight: 500; display: inline-flex; align-items: center; gap: 8px; cursor: pointer; text-align: left; }
  .tools-menu-pop button:hover { background: var(--accent-soft); color: var(--accent); }
  @media (prefers-reduced-motion: reduce) { .page-card { transition: none; } }
</style>
