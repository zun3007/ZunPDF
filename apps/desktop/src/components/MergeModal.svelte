<script lang="ts">
  import { ArrowDown, ArrowUp, Files, FolderPlus, GripVertical, Trash2, X } from 'lucide-svelte';
  import { i18n } from '../i18n/index.svelte';
  import { modalDialog } from '../lib/a11y';
  import { closeDocument, mergeDocuments, openDocument, pickPdfFilesDialog } from '../lib/ipc';
  import { pickSavePdfDialog } from '../lib/ipc_office';
  import { studio } from '../lib/store.svelte';

  interface MergeItem {
    uid: string;
    path: string;
    name: string;
    pageCount: number;
  }

  let dialogEl = $state<HTMLDialogElement | null>(null);
  let items = $state<MergeItem[]>([]);
  let merging = $state(false);
  let adding = $state(false);
  let errorMsg = $state<string | null>(null);
  let dragUid = $state<string | null>(null);
  let pressedOutside = false;

  const totalPages = $derived(items.reduce((sum, it) => sum + it.pageCount, 0));

  $effect(() => {
    if (!dialogEl) return;
    if (studio.mergeModalOpen && !dialogEl.open) {
      errorMsg = null;
      if (items.length === 0 && studio.activeDoc && !studio.activeDoc.path.startsWith('preview://')) {
        items = [{
          uid: `m-${Date.now()}`,
          path: studio.activeDoc.path,
          name: studio.activeDoc.title,
          pageCount: studio.activeDoc.pageCount,
        }];
      }
      dialogEl.showModal();
    } else if (!studio.mergeModalOpen && dialogEl.open) {
      dialogEl.close();
    }
  });

  function close(): void {
    if (!merging) {
      items = [];
      studio.mergeModalOpen = false;
    }
  }

  function isOutside(e: PointerEvent): boolean {
    if (!dialogEl) return false;
    const r = dialogEl.getBoundingClientRect();
    return e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
  }

  async function addFiles(): Promise<void> {
    if (adding || merging) return;
    adding = true;
    errorMsg = null;
    try {
      const picked = await pickPdfFilesDialog();
      const added: MergeItem[] = [];
      for (const p of picked) {
        let pages = 0;
        try {
          const opened = await openDocument(p);
          pages = opened.page_count;
          await closeDocument(opened.doc_id).catch(() => undefined);
        } catch {
          pages = 0;
        }
        added.push({
          uid: `m-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`,
          path: p,
          name: p.split(/[/\\]/).pop() || p,
          pageCount: pages,
        });
      }
      if (studio.mergeModalOpen && added.length > 0) items = [...items, ...added];
    } catch (err) {
      errorMsg = String(err);
    } finally {
      adding = false;
    }
  }

  function moveItem(idx: number, delta: number): void {
    const nextIdx = idx + delta;
    if (idx < 0 || nextIdx < 0 || nextIdx >= items.length) return;
    const copy = [...items];
    const [picked] = copy.splice(idx, 1);
    copy.splice(nextIdx, 0, picked);
    items = copy;
  }

  function reorderByUid(fromUid: string, toUid: string): void {
    if (fromUid === toUid) return;
    const fromIdx = items.findIndex((i) => i.uid === fromUid);
    const toIdx = items.findIndex((i) => i.uid === toUid);
    if (fromIdx < 0 || toIdx < 0) return;
    const copy = [...items];
    const [picked] = copy.splice(fromIdx, 1);
    copy.splice(toIdx, 0, picked);
    items = copy;
  }

  function removeItem(uid: string): void {
    items = items.filter((i) => i.uid !== uid);
  }

  async function runMerge(): Promise<void> {
    if (items.length < 2 || merging) return;
    const out = await pickSavePdfDialog('merged.pdf');
    if (!out) return;
    merging = true;
    errorMsg = null;
    try {
      await mergeDocuments(items.map((i) => i.path), out);
      studio.showToast(
        i18n.msg.mergeSuccess
          .replace('{files}', String(items.length))
          .replace('{pages}', String(totalPages)),
      );
      if (!out.startsWith('preview://')) await studio.openOrReloadPath(out);
      items = [];
      studio.mergeModalOpen = false;
    } catch (err) {
      errorMsg = String(err);
    } finally {
      merging = false;
    }
  }
</script>

<dialog
  bind:this={dialogEl}
  use:modalDialog={{ open: studio.mergeModalOpen, onClose: close }}
  closedby={merging ? 'none' : 'any'}
  aria-labelledby="merge-modal-title"
  class="merge-dialog"
  oncancel={(e) => { e.preventDefault(); if (!merging) close(); }}
  onclose={() => { if (!merging) close(); }}
  onpointerdown={(e) => (pressedOutside = isOutside(e))}
  onpointerup={(e) => {
    const outside = pressedOutside && isOutside(e);
    pressedOutside = false;
    if (outside && !merging) close();
  }}
>
  <header class="modal-head">
    <div class="head-title">
      <Files size={16} />
      <h2 id="merge-modal-title" class="modal-title">{i18n.msg.mergeTitle}</h2>
    </div>
    <button type="button" class="close-btn" disabled={merging} onclick={close} aria-label={i18n.msg.cancel}>
      <X size={15} />
    </button>
  </header>

  <div class="modal-body">
    <div class="top-bar">
      <button type="button" class="btn-outline" disabled={adding || merging} onclick={() => void addFiles()}>
        <FolderPlus size={14} />
        <span>{i18n.msg.mergeAddFiles}</span>
      </button>
      {#if totalPages > 0}
        <span class="total-badge tabular-nums">{i18n.msg.mergePagesCount.replace('{count}', String(totalPages))}</span>
      {/if}
    </div>

    {#if items.length === 0}
      <p class="empty-msg">{i18n.msg.mergeEmpty}</p>
    {:else}
      <ul class="merge-list">
        {#each items as item, idx (item.uid)}
          <li
            class="merge-row"
            class:dragging={dragUid === item.uid}
            draggable="true"
            ondragstart={() => (dragUid = item.uid)}
            ondragover={(e) => e.preventDefault()}
            ondrop={() => { if (dragUid) reorderByUid(dragUid, item.uid); dragUid = null; }}
            ondragend={() => (dragUid = null)}
          >
            <GripVertical size={14} class="drag-grip" />
            <span class="row-idx tabular-nums">{idx + 1}.</span>
            <span class="row-name" title={item.path}>{item.name}</span>
            {#if item.pageCount > 0}
              <span class="row-pages tabular-nums">{i18n.msg.mergePagesCount.replace('{count}', String(item.pageCount))}</span>
            {/if}
            <button type="button" class="mini-btn" disabled={idx === 0 || merging} onclick={() => moveItem(idx, -1)} aria-label={i18n.msg.mergeMoveUp} title={i18n.msg.mergeMoveUp}>
              <ArrowUp size={13} />
            </button>
            <button type="button" class="mini-btn" disabled={idx === items.length - 1 || merging} onclick={() => moveItem(idx, 1)} aria-label={i18n.msg.mergeMoveDown} title={i18n.msg.mergeMoveDown}>
              <ArrowDown size={13} />
            </button>
            <button type="button" class="mini-btn danger" disabled={merging} onclick={() => removeItem(item.uid)} aria-label={i18n.msg.mergeRemoveFile} title={i18n.msg.mergeRemoveFile}>
              <Trash2 size={13} />
            </button>
          </li>
        {/each}
      </ul>
    {/if}

    {#if errorMsg}
      <p class="error-banner" role="alert">{errorMsg}</p>
    {/if}
  </div>

  <footer class="modal-foot">
    <button type="button" class="btn-outline" disabled={merging} onclick={close}>{i18n.msg.cancel}</button>
    <button type="button" class="btn-primary" disabled={merging || items.length < 2} onclick={() => void runMerge()}>
      {merging ? i18n.msg.mergeRunning : i18n.msg.mergeRunBtn}
    </button>
  </footer>
</dialog>

<style>
  .merge-dialog { width: min(580px, 94vw); }
  .modal-head { display: flex; align-items: center; justify-content: space-between; padding: 14px 18px; border-bottom: 1px solid var(--border); }
  .head-title { display: flex; align-items: center; gap: 8px; color: var(--accent); }
  .modal-title { margin: 0; font-size: 14.5px; font-weight: 600; color: var(--ink); }
  .close-btn { width: 28px; height: 28px; border: none; border-radius: 6px; background: transparent; color: var(--ink-muted); cursor: pointer; display: inline-flex; align-items: center; justify-content: center; }
  .modal-body { padding: 16px 18px; display: flex; flex-direction: column; gap: 12px; max-height: 68vh; overflow-y: auto; }
  .top-bar { display: flex; align-items: center; justify-content: space-between; gap: 10px; }
  .total-badge { font-size: 12px; font-weight: 600; padding: 3px 9px; border-radius: 999px; background: var(--accent-soft); color: var(--accent); }
  .empty-msg { margin: 0; padding: 16px; border: 1px dashed var(--border-strong); border-radius: 8px; text-align: center; font-size: 12.5px; color: var(--ink-muted); }
  .merge-list { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 6px; }
  .merge-row { display: flex; align-items: center; gap: 8px; padding: 7px 10px; border: 1px solid var(--border); border-radius: 8px; background: var(--bg-desk); font-size: 12.5px; cursor: grab; }
  .merge-row.dragging { opacity: 0.55; border-color: var(--accent); }
  .row-idx { font-weight: 600; color: var(--ink-muted); min-width: 18px; }
  .row-name { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-weight: 500; }
  .row-pages { font-size: 12px; color: var(--ink-muted); flex-shrink: 0; }
  .mini-btn { width: 26px; height: 26px; border: 1px solid var(--border-control); border-radius: 6px; background: var(--bg-chrome); color: var(--ink-muted); display: inline-flex; align-items: center; justify-content: center; cursor: pointer; flex-shrink: 0; }
  .mini-btn:hover:not(:disabled) { color: var(--ink); border-color: var(--border-strong); }
  .mini-btn.danger:hover:not(:disabled) { color: var(--danger); border-color: var(--danger); }
  .mini-btn:disabled { opacity: 0.35; cursor: not-allowed; }
  .error-banner { margin: 0; padding: 8px 10px; border-radius: 8px; background: var(--danger-soft); color: var(--danger); font-size: 12px; }
  .modal-foot { display: flex; justify-content: flex-end; gap: 8px; padding: 12px 18px; border-top: 1px solid var(--border); }
  .btn-outline, .btn-primary { height: 32px; padding: 0 13px; border-radius: 7px; font-size: 12.5px; font-weight: 600; display: inline-flex; align-items: center; gap: 6px; cursor: pointer; }
  .btn-outline { border: 1px solid var(--border-control); background: var(--bg-desk); color: var(--ink); }
  .btn-primary { border: none; background: var(--accent); color: var(--accent-ink); }
  .close-btn:disabled, .btn-primary:disabled, .btn-outline:disabled { opacity: 0.45; cursor: not-allowed; }
</style>
