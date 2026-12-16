<script lang="ts">
  import { onDestroy } from 'svelte';
  import { flip } from 'svelte/animate';
  import { cubicOut } from 'svelte/easing';
  import { scale } from 'svelte/transition';
  import {
    ArrowLeft, ArrowRight, Check, Copy, FileDown, FilePlus2, FileSpreadsheet, ImagePlus,
    Minimize2, RotateCw, Save, Sparkles, Trash2, Undo2,
  } from 'lucide-svelte';
  import { i18n } from '../i18n/index.svelte';
  import { menuPopover } from '../lib/a11y';
  import { pageCanvasAction } from '../lib/canvas_action';
  import { closeDocument, openDocument, pickPdfFilesDialog } from '../lib/ipc';
  import { exportStagedOrganize } from '../lib/ipc_edit';
  import { cleanupTempPdf, imagesToTempPdf, organizeDocument, pickImageFilesDialog, pickSavePdfDialog } from '../lib/ipc_office';
  import {
    buildInitialOrganizeCards, clearTabOrganizeCards, findCardUidUnderPointer,
    loadTabOrganizeCards, nextSelectionAfterClick, organizeCardsToOps, reorderListByUid,
    reorderSelectionByUid, saveTabOrganizeCards, selectCardRange, type OrganizeCard,
  } from '../lib/organize_dnd';
  import { studio } from '../lib/store.svelte';

  type CardSize = 'sm' | 'md' | 'lg';
  const SIZE_DPI: Record<CardSize, number> = { sm: 96, md: 120, lg: 150 };
  const reducedMotion = typeof window !== 'undefined' && window.matchMedia('(prefers-reduced-motion: reduce)').matches;

  let items = $state<OrganizeCard[]>([]);
  let selectedUids = $state<Set<string>>(new Set());
  let lastSelectedUid = $state<string | null>(null);
  let visibleUids = $state<Set<string>>(new Set());
  let cardSize = $state<CardSize>('md');
  let lastInitDocKey = '';
  let lastInitTabId = '';
  let draggingUid = $state<string | null>(null);
  let dropTargetUid = $state<string | null>(null);
  let pendingDrag: { uid: string; startX: number; startY: number } | null = null;
  let saving = $state(false);
  let showToolsMenu = $state(false);
  let gridScrollEl = $state<HTMLDivElement | null>(null);
  let cardObserver: IntersectionObserver | null = null;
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
    cardObserver?.disconnect();
    cardObserver = null;
    void releaseExternalDocs();
  });

  $effect(() => {
    const root = gridScrollEl;
    if (!root || typeof IntersectionObserver === 'undefined') return;
    cardObserver?.disconnect();
    const obs = new IntersectionObserver(
      (entries) => {
        const next = new Set(visibleUids);
        let changed = false;
        for (const entry of entries) {
          const uid = (entry.target as HTMLElement).dataset.cardUid;
          if (!uid) continue;
          if (entry.isIntersecting && !next.has(uid)) { next.add(uid); changed = true; }
          else if (!entry.isIntersecting && next.has(uid)) { next.delete(uid); changed = true; }
        }
        if (changed) visibleUids = next;
      },
      { root, rootMargin: '400px' },
    );
    for (const el of root.querySelectorAll<HTMLElement>('[data-card-uid]')) obs.observe(el);
    cardObserver = obs;
    return () => { obs.disconnect(); if (cardObserver === obs) cardObserver = null; };
  });

  function observeCardNode(node: HTMLElement) {
    cardObserver?.observe(node);
    return { destroy() { cardObserver?.unobserve(node); } };
  }

  function syncOrganizeDraft(nextItems: OrganizeCard[]): void {
    if (!doc) return;
    saveTabOrganizeCards(doc.tabId, `${doc.docId}:${doc.pageCount}:${doc.versionBump}`, nextItems);
    studio.organizeDraftsByTab = { ...studio.organizeDraftsByTab, [doc.tabId]: organizeCardsToOps(nextItems) };
    studio.markDirtyAndSyncWal(doc.tabId);
  }

  function clearOrganizeDraft(): void {
    if (!doc) return;
    clearTabOrganizeCards(doc.tabId);
    if (doc.tabId in studio.organizeDraftsByTab) {
      const next = { ...studio.organizeDraftsByTab };
      delete next[doc.tabId];
      studio.organizeDraftsByTab = next;
    }
  }

  function resetDraft(): void {
    if (!doc) return;
    void releaseExternalDocs();
    clearOrganizeDraft();
    selectedUids = new Set();
    lastSelectedUid = null;
    lastInitDocKey = `${doc.docId}:${doc.pageCount}:${doc.versionBump}`;
    lastInitTabId = doc.tabId;
    items = buildInitialOrganizeCards(doc.docId, doc.pageCount, i18n.msg.pageLabel);
  }

  $effect(() => {
    if (!doc) {
      void releaseExternalDocs();
      items = []; selectedUids = new Set(); lastSelectedUid = null; lastInitDocKey = ''; lastInitTabId = '';
      return;
    }
    const key = `${doc.docId}:${doc.pageCount}:${doc.versionBump}`;
    if ((key !== lastInitDocKey || doc.tabId !== lastInitTabId) && studio.activeLens === 'organize') {
      selectedUids = new Set();
      lastSelectedUid = null;
      lastInitDocKey = key;
      lastInitTabId = doc.tabId;
      const savedCards = loadTabOrganizeCards(doc.tabId, key);
      if (savedCards) {
        items = savedCards;
      } else {
        const savedOps = studio.organizeDraftsByTab[doc.tabId];
        items = savedOps && savedOps.length > 0 && savedOps.every((op) => !op.source_path)
          ? savedOps.map((op, i) => ({
              uid: `draft-${doc.docId}-${op.source_page_index}-${i}`, sourcePath: null,
              sourceDocId: doc.docId, sourcePageIndex: op.source_page_index, rotateDelta: op.rotate_delta,
              deleted: false, label: `${i18n.msg.pageLabel} ${op.source_page_index + 1}`,
            }))
          : buildInitialOrganizeCards(doc.docId, doc.pageCount, i18n.msg.pageLabel);
      }
    }
  });

  function startPointerCandidate(e: PointerEvent, uid: string): void {
    if (e.button !== 0 || (e.target as HTMLElement | null)?.closest('button, input, label')) return;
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
    dropTargetUid = hoverUid && hoverUid !== draggingUid ? hoverUid : null;
    if (hoverUid && hoverUid !== draggingUid) items = reorderSelectionByUid(items, selectedUids, draggingUid, hoverUid);
  }

  function endPointerDrag(e: PointerEvent): void {
    if (draggingUid) syncOrganizeDraft(items);
    else if (pendingDrag) {
      selectedUids = nextSelectionAfterClick(items, selectedUids, lastSelectedUid, pendingDrag.uid, e.shiftKey, e.ctrlKey || e.metaKey);
      lastSelectedUid = pendingDrag.uid;
    }
    pendingDrag = null;
    draggingUid = null;
    dropTargetUid = null;
  }

  function toggleCheckboxSelect(e: MouseEvent, uid: string): void {
    selectedUids = e.shiftKey
      ? selectCardRange(items, lastSelectedUid, uid, selectedUids)
      : nextSelectionAfterClick(items, selectedUids, lastSelectedUid, uid, false, true);
    lastSelectedUid = uid;
  }

  function handleGridKeydown(e: KeyboardEvent): void {
    if (!doc || studio.activeLens !== 'organize') return;
    const t = e.target as HTMLElement | null;
    if (t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.tagName === 'SELECT' || t.isContentEditable)) return;
    if (studio.commandPaletteOpen || studio.toolsModalOpen || studio.compressModalOpen || studio.unsavedPrompt) return;
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'a') {
      e.preventDefault();
      selectedUids = new Set(items.map((it) => it.uid));
    } else if ((e.key === 'Delete' || e.key === 'Backspace') && selectedUids.size > 0) {
      e.preventDefault();
      batchDeleteSelected();
    } else if (e.key === 'Escape' && selectedUids.size > 0) {
      selectedUids = new Set();
    }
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
    syncOrganizeDraft(items);
  }

  function batchRotateSelected(): void {
    items = items.map((it) => (selectedUids.has(it.uid) ? { ...it, rotateDelta: (it.rotateDelta + 90) % 360 } : it));
    syncOrganizeDraft(items);
  }

  function batchDeleteSelected(): void {
    items = items.map((it) => (selectedUids.has(it.uid) ? { ...it, deleted: true } : it));
    selectedUids = new Set();
    syncOrganizeDraft(items);
  }

  async function stageInPlace(): Promise<void> {
    if (!doc || activeCount === 0 || saving) return;
    saving = true;
    try {
      const ops = organizeCardsToOps(items);
      if (await studio.stageTabOrganize(ops)) {
        await releaseExternalDocs(); clearOrganizeDraft(); lastInitDocKey = '';
        studio.showToast(`${i18n.msg.organizeStageInPlace}: ${ops.length} ${i18n.msg.pageLabel.toLowerCase()}`);
        studio.setLens('read');
      }
    } finally { saving = false; }
  }

  async function saveSubset(cards: OrganizeCard[], defaultPrefix: string): Promise<void> {
    if (!doc || cards.length === 0) return;
    const outPath = await pickSavePdfDialog(`${defaultPrefix}-${doc.title}`);
    if (!outPath) return;
    saving = true;
    try {
      const ops = organizeCardsToOps(cards);
      if (doc.docId > 0) await exportStagedOrganize(doc.docId, ops, outPath);
      else await organizeDocument(doc.path, ops, outPath, doc.password);
      await releaseExternalDocs(); clearOrganizeDraft(); lastInitDocKey = '';
      if (!outPath.startsWith('preview://')) await studio.openOrReloadPath(outPath, doc.password);
      else studio.showToast(`${i18n.msg.organizeSave}: ${ops.length} ${i18n.msg.pageLabel.toLowerCase()}`);
      studio.setLens('read');
    } catch (err) { studio.showToast(String(err)); }
    finally { saving = false; }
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
        const name = extPath.split(/[/\\]/).pop() ?? 'PDF';
        const stamp = Date.now();
        for (let p = 0; p < opened.page_count; p += 1) {
          appended.push({ uid: `ext-${stamp}-${opened.doc_id}-${p}`, sourcePath: extPath.startsWith('preview://') ? null : extPath, sourceDocId: opened.doc_id, sourcePageIndex: p, rotateDelta: 0, deleted: false, label: `+ ${name} (${p + 1})` });
        }
      } catch (err) { studio.showToast(String(err)); }
    }
    if (appended.length > 0) { items = [...items, ...appended]; syncOrganizeDraft(items); }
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
      const extra: OrganizeCard[] = Array.from({ length: opened.page_count }, (_, idx) => ({ uid: `img-${stamp}-${opened.doc_id}-${idx}`, sourcePath: tempOut.startsWith('preview://') ? null : tempOut, sourceDocId: opened.doc_id, sourcePageIndex: idx, rotateDelta: 0, deleted: false, label: `+ ${i18n.msg.pageLabel} (${idx + 1})` }));
      items = [...items, ...extra]; syncOrganizeDraft(items);
    } catch (err) { studio.showToast(String(err)); }
  }
</script>

<svelte:window onkeydown={handleGridKeydown} onpointermove={handleWindowPointerMove} onpointerup={endPointerDrag} onpointercancel={() => { pendingDrag = null; draggingUid = null; }} />

{#if doc}
  <section class="organize-workspace" aria-label={i18n.msg.lensOrganize}>
    <header class="organize-bar">
      <div class="bar-meta">
        <strong>{i18n.msg.qaOrganize}</strong>
        <span class="tabular-nums">{i18n.msg.organizeActiveCount.replace('{active}', String(activeCount)).replace('{total}', String(items.length))}</span>
        <span class="hint-chip">{i18n.msg.organizeDragHint}</span>
      </div>
      <div class="bar-actions">
        <div class="size-seg" role="group" aria-label={i18n.msg.organizeCardSizeLabel}>
          {#each (['sm', 'md', 'lg'] as const) as sz (sz)}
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
            <div class="tools-menu-pop" role="menu" use:menuPopover={{ onClose: () => (showToolsMenu = false) }}>
              <button type="button" role="menuitem" onclick={() => { studio.toolsModalTab = 'watermark'; studio.toolsModalOpen = true; }}><Sparkles size={14} /><span>{i18n.msg.organizeToolsBtn}</span></button>
              <button type="button" role="menuitem" onclick={() => (studio.compressModalOpen = true)}><Minimize2 size={14} /><span>{i18n.msg.organizeCompressBtn}</span></button>
              <button type="button" role="menuitem" onclick={() => { studio.toolsModalTab = 'export'; studio.toolsModalOpen = true; }}><FileSpreadsheet size={14} /><span>{i18n.msg.organizeExportBtn}</span></button>
            </div>
          {/if}
        </div>
        <button type="button" class="btn-outline" disabled={saving || activeCount === 0} onclick={() => void stageInPlace()}><Check size={14} /><span>{i18n.msg.organizeStageInPlace}</span></button>
        <button type="button" class="btn-primary" disabled={saving || activeCount === 0} onclick={() => saveSubset(items.filter((i) => !i.deleted), 'organized')}><Save size={14} /><span>{i18n.msg.organizeSave}</span></button>
      </div>
    </header>
    {#if selectedCount > 0}
      <div class="batch-strip">
        <strong>{i18n.msg.organizeClearSelection.replace('{count}', String(selectedCount))}</strong>
        <button type="button" class="btn-outline" onclick={() => batchRotateSelected()}><RotateCw size={13} /><span>{i18n.msg.organizeRotateSelected}</span></button>
        <button type="button" class="btn-outline" onclick={() => batchDeleteSelected()}><Trash2 size={13} /><span>{i18n.msg.organizeDeleteSelected}</span></button>
        <button type="button" class="btn-primary" disabled={saving} onclick={() => saveSubset(items.filter((i) => selectedUids.has(i.uid) && !i.deleted), 'extracted')}><FileDown size={13} /><span>{i18n.msg.organizeExtractSelected}</span></button>
        <button type="button" class="btn-outline" onclick={() => (selectedUids = new Set())}>{i18n.msg.cancel}</button>
      </div>
    {/if}

    <div class="grid-scroll" bind:this={gridScrollEl}>
      <div class="page-grid" class:size-sm={cardSize === 'sm'} class:size-lg={cardSize === 'lg'}>
        {#each items as card, idx (card.uid)}
          <article
            use:observeCardNode data-card-uid={card.uid} class="page-card"
            class:deleted={card.deleted} class:is-current={!card.sourcePath && card.sourcePageIndex === doc.currentPage}
            class:is-dragging={draggingUid === card.uid} class:is-drop-target={dropTargetUid === card.uid} class:is-selected={selectedUids.has(card.uid)}
            animate:flip={{ duration: reducedMotion ? 0 : 220, easing: cubicOut }}
            in:scale={{ duration: reducedMotion ? 0 : 170, start: 0.94 }}
            onpointerdown={(e) => startPointerCandidate(e, card.uid)}
            ondblclick={() => { if (!card.sourcePath && doc) { studio.jumpToPage(card.sourcePageIndex); studio.setLens('read'); } }}
          >
            <div class="thumb-frame">
              <label class="card-select" title={i18n.msg.organizeSelectPage}>
                <input type="checkbox" aria-label={`${i18n.msg.organizeSelectPage} ${idx + 1}`} checked={selectedUids.has(card.uid)} onclick={(e) => toggleCheckboxSelect(e, card.uid)} />
              </label>
              <span class="page-badge tabular-nums">#{idx + 1}</span>
              {#if visibleUids.has(card.uid) || idx < 24}
                <canvas class="thumb-canvas" use:pageCanvasAction={{ docId: card.sourceDocId, pageIndex: card.sourcePageIndex, dpi: SIZE_DPI[cardSize], version: doc.versionBump, rotation: card.rotateDelta, priority: 0 }}></canvas>
              {:else}
                <div class="thumb-placeholder" aria-hidden="true"></div>
              {/if}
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
  .page-card.is-drop-target { border-style: dashed; border-color: var(--accent); box-shadow: 0 0 0 2px var(--accent-soft); }
  .page-card.is-current, .page-card.is-selected { border-color: var(--accent); box-shadow: var(--shadow-paper); }
  .page-card.is-selected { background: var(--accent-soft); }
  .page-card.deleted { opacity: 0.45; border-style: dashed; }
  .thumb-frame { position: relative; height: 320px; display: flex; align-items: center; justify-content: center; background-color: var(--bg-desk); border-radius: 6px; overflow: hidden; padding: 10px; }
  .size-sm .thumb-frame { height: 228px; }
  .size-lg .thumb-frame { height: 420px; }
  .card-select { position: absolute; top: 8px; left: 8px; z-index: 3; width: 28px; height: 28px; border-radius: 6px; background: var(--bg-chrome); border: 1px solid var(--border); display: inline-flex; align-items: center; justify-content: center; cursor: pointer; }
  .card-select input { width: 24px; height: 24px; margin: 0; accent-color: var(--accent); cursor: pointer; }
  .page-badge { position: absolute; top: 8px; right: 8px; z-index: 3; padding: 2px 7px; border-radius: 6px; background: var(--bg-chrome); border: 1px solid var(--border); font-size: 12px; font-weight: 600; color: var(--ink); }
  .thumb-canvas { max-width: 100%; max-height: 100%; background-color: var(--bg-paper); box-shadow: var(--shadow-paper); pointer-events: none; }
  .thumb-placeholder { width: 72%; height: 90%; border-radius: 4px; background: var(--bg-chrome-subtle); opacity: 0.5; }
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
  .btn-outline:hover:not(:disabled) { background-color: var(--bg-desk); }
  .btn-outline:disabled, .btn-primary:disabled { opacity: 0.45; cursor: not-allowed; }
  .btn-primary { border: none; background-color: var(--accent); color: var(--accent-ink); }
  .btn-primary:hover:not(:disabled) { background-color: var(--accent-hover); }
  .tools-menu-wrap { position: relative; }
  .tools-menu-pop { position: absolute; right: 0; top: calc(100% + 6px); z-index: 30; min-width: 176px; padding: 6px; border-radius: 10px; border: 1px solid var(--border); background: var(--bg-chrome); box-shadow: var(--shadow-float); display: flex; flex-direction: column; gap: 4px; }
  .tools-menu-pop button { min-height: 32px; padding: 0 10px; border: none; border-radius: 6px; background: transparent; color: var(--ink); font-size: 12px; font-weight: 500; display: inline-flex; align-items: center; gap: 8px; cursor: pointer; text-align: left; }
  .tools-menu-pop button:hover { background: var(--accent-soft); color: var(--accent); }
  @media (prefers-reduced-motion: reduce) { .page-card { transition: none; } }
</style>
