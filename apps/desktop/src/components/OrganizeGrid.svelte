<script lang="ts">
  import { onDestroy } from 'svelte';
  import {
    ArrowLeft,
    ArrowRight,
    FilePlus2,
    ImagePlus,
    RotateCw,
    Save,
    Trash2,
    Undo2,
  } from 'lucide-svelte';
  import { i18n } from '../i18n/index.svelte';
  import { pageCanvasAction } from '../lib/canvas_action';
  import { closeDocument, openDocument, pickPdfFilesDialog } from '../lib/ipc';
  import {
    cleanupTempPdf,
    imagesToTempPdf,
    organizeDocument,
    pickImageFilesDialog,
    pickSavePdfDialog,
  } from '../lib/ipc_office';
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

  let items = $state<OrganizeCard[]>([]);
  let lastInitDocKey = '';
  let dragUid = $state<string | null>(null);
  let saving = $state(false);
  let extOpenedDocIds: number[] = [];
  let extTempPaths: string[] = [];

  const doc = $derived(studio.activeDoc);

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

  function resetDraft(): void {
    if (!doc) return;
    void releaseExternalDocs();
    lastInitDocKey = `${doc.docId}:${doc.pageCount}`;
    items = buildInitialCards(doc.docId, doc.pageCount);
  }

  $effect(() => {
    if (!doc) {
      void releaseExternalDocs();
      items = [];
      lastInitDocKey = '';
      return;
    }
    const key = `${doc.docId}:${doc.pageCount}`;
    if (key !== lastInitDocKey) {
      if (studio.activeLens !== 'organize') return;
      void releaseExternalDocs();
      lastInitDocKey = key;
      items = buildInitialCards(doc.docId, doc.pageCount);
    }
  });

  const activeCount = $derived(items.filter((it) => !it.deleted).length);

  function moveCard(uid: string, delta: number): void {
    const idx = items.findIndex((it) => it.uid === uid);
    const next = idx + delta;
    if (idx < 0 || next < 0 || next >= items.length) return;
    const copy = [...items];
    const [picked] = copy.splice(idx, 1);
    copy.splice(next, 0, picked);
    items = copy;
  }

  function handleDropOn(targetUid: string): void {
    if (!dragUid || dragUid === targetUid) return;
    const from = items.findIndex((it) => it.uid === dragUid);
    const to = items.findIndex((it) => it.uid === targetUid);
    dragUid = null;
    if (from < 0 || to < 0) return;
    const copy = [...items];
    const [picked] = copy.splice(from, 1);
    copy.splice(to, 0, picked);
    items = copy;
  }

  function rotateCard(uid: string): void {
    items = items.map((it) =>
      it.uid === uid ? { ...it, rotateDelta: (it.rotateDelta + 90) % 360 } : it,
    );
  }

  function toggleDelete(uid: string): void {
    items = items.map((it) => (it.uid === uid ? { ...it, deleted: !it.deleted } : it));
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
    if (appended.length > 0) {
      items = [...items, ...appended];
    }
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

  async function handleSaveOrganized(): Promise<void> {
    if (!doc || activeCount === 0) return;
    const outPath = await pickSavePdfDialog(`organized-${doc.title}`);
    if (!outPath) return;
    saving = true;
    try {
      const ops: PageOpSpec[] = items
        .filter((it) => !it.deleted)
        .map((it) => ({
          source_path: it.sourcePath,
          source_page_index: it.sourcePageIndex,
          rotate_delta: it.rotateDelta,
        }));
      await organizeDocument(doc.path, ops, outPath, doc.password);
      await releaseExternalDocs();
      lastInitDocKey = '';
      if (!outPath.startsWith('preview://')) {
        await studio.openOrReloadPath(outPath, doc.password);
      } else {
        studio.showToast(`${i18n.msg.organizeSave}: ${ops.length} ${i18n.msg.pageLabel.toLowerCase()}`);
      }
      studio.activeLens = 'read';
    } catch (err) {
      studio.showToast(String(err));
    } finally {
      saving = false;
    }
  }
</script>

{#if doc}
  <section class="organize-workspace" aria-label={i18n.msg.lensOrganize}>
    <header class="organize-bar">
      <div class="bar-meta">
        <strong>{i18n.msg.qaOrganize}</strong>
        <span class="tabular-nums">
          {i18n.msg.organizeActiveCount
            .replace('{active}', String(activeCount))
            .replace('{total}', String(items.length))}
        </span>
      </div>
      <div class="bar-actions">
        <button type="button" class="btn-outline" onclick={() => resetDraft()}>
          <Undo2 size={15} />
          <span>{i18n.msg.organizeReset}</span>
        </button>
        <button type="button" class="btn-outline" onclick={() => handleInsertPdf()}>
          <FilePlus2 size={15} />
          <span>{i18n.msg.organizeInsertPdf}</span>
        </button>
        <button type="button" class="btn-outline" onclick={() => handleAddImages()}>
          <ImagePlus size={15} />
          <span>{i18n.msg.organizeAddImages}</span>
        </button>
        <button
          type="button"
          class="btn-primary"
          disabled={saving || activeCount === 0}
          onclick={() => handleSaveOrganized()}
        >
          <Save size={15} />
          <span>{i18n.msg.organizeSave}</span>
        </button>
      </div>
    </header>

    <div class="grid-scroll">
      <div class="page-grid">
        {#each items as card, idx (card.uid)}
          <article
            class="page-card"
            class:deleted={card.deleted}
            draggable={true}
            ondragstart={() => (dragUid = card.uid)}
            ondragover={(e) => e.preventDefault()}
            ondrop={() => handleDropOn(card.uid)}
          >
            <div class="thumb-frame">
              <canvas
                class="thumb-canvas"
                use:pageCanvasAction={{
                  docId: card.sourceDocId,
                  pageIndex: card.sourcePageIndex,
                  dpi: 60,
                  version: doc.versionBump,
                  rotation: card.rotateDelta,
                  priority: 0,
                }}
              ></canvas>
            </div>
            <div class="card-footer">
              <span class="card-title tabular-nums">#{idx + 1} · {card.label}</span>
              <div class="card-controls">
                <button
                  type="button"
                  class="mini-btn"
                  disabled={idx === 0}
                  onclick={() => moveCard(card.uid, -1)}
                  title={i18n.msg.organizeMoveLeft}
                  aria-label={i18n.msg.organizeMoveLeft}
                >
                  <ArrowLeft size={14} />
                </button>
                <button
                  type="button"
                  class="mini-btn"
                  disabled={idx === items.length - 1}
                  onclick={() => moveCard(card.uid, 1)}
                  title={i18n.msg.organizeMoveRight}
                  aria-label={i18n.msg.organizeMoveRight}
                >
                  <ArrowRight size={14} />
                </button>
                <button
                  type="button"
                  class="mini-btn"
                  onclick={() => rotateCard(card.uid)}
                  title={i18n.msg.organizeRotate}
                  aria-label={i18n.msg.organizeRotate}
                >
                  <RotateCw size={14} />
                </button>
                <button
                  type="button"
                  class="mini-btn"
                  class:danger={!card.deleted}
                  onclick={() => toggleDelete(card.uid)}
                  title={card.deleted ? i18n.msg.organizeRestore : i18n.msg.organizeDelete}
                  aria-label={card.deleted ? i18n.msg.organizeRestore : i18n.msg.organizeDelete}
                >
                  {#if card.deleted}
                    <Undo2 size={14} />
                  {:else}
                    <Trash2 size={14} />
                  {/if}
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
  .organize-bar { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 12px; padding: 10px 18px; background-color: var(--bg-chrome); border-bottom: 1px solid var(--border); }
  .bar-meta { display: flex; align-items: baseline; gap: 12px; }
  .bar-meta strong { font-size: 13.5px; }
  .bar-meta span { font-size: 12px; color: var(--ink-muted); }
  .bar-actions { display: flex; align-items: center; gap: 8px; }
  .grid-scroll { flex: 1; overflow-y: auto; padding: 20px; }
  .page-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(176px, 1fr)); gap: 16px; }
  .page-card { display: flex; flex-direction: column; gap: 8px; padding: 10px; border-radius: 10px; border: 1px solid var(--border); background-color: var(--bg-chrome); cursor: grab; transition: border-color 140ms ease, opacity 140ms ease; }
  .page-card:hover { border-color: var(--accent); }
  .page-card.deleted { opacity: 0.45; border-style: dashed; }
  .thumb-frame { height: 170px; display: flex; align-items: center; justify-content: center; background-color: var(--bg-desk); border-radius: 6px; overflow: hidden; padding: 6px; }
  .thumb-canvas { max-width: 100%; max-height: 100%; background-color: var(--bg-paper); box-shadow: var(--shadow-paper); }
  .card-footer { display: flex; flex-direction: column; gap: 8px; }
  .card-title { font-size: 11.5px; color: var(--ink-muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .card-controls { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
  .mini-btn { width: 30px; height: 28px; display: inline-flex; align-items: center; justify-content: center; border: 1px solid var(--border); border-radius: 6px; background-color: var(--bg-desk); color: var(--ink-muted); cursor: pointer; }
  .mini-btn:hover:not(:disabled) { color: var(--ink); border-color: var(--border-strong); }
  .mini-btn:disabled { opacity: 0.35; cursor: not-allowed; }
  .mini-btn.danger:hover { color: var(--danger); border-color: var(--danger); }
  .btn-outline, .btn-primary { height: 32px; padding: 0 12px; border-radius: 8px; font-size: 12.5px; font-weight: 600; display: inline-flex; align-items: center; gap: 8px; cursor: pointer; white-space: nowrap; }
  .btn-outline { border: 1px solid var(--border-strong); background-color: var(--bg-chrome); color: var(--ink); }
  .btn-outline:hover { background-color: var(--bg-desk); }
  .btn-primary { border: none; background-color: var(--accent); color: var(--accent-ink); }
  .btn-primary:hover:not(:disabled) { background-color: var(--accent-hover); }
  .btn-primary:disabled { opacity: 0.45; cursor: not-allowed; }
</style>
