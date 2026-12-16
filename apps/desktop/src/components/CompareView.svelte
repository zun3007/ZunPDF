<script lang="ts">
  import { onDestroy } from 'svelte';
  import { FolderOpen, GitCompare, X, ZoomIn, ZoomOut } from 'lucide-svelte';
  import { i18n } from '../i18n/index.svelte';
  import { modalDialog } from '../lib/a11y';
  import { pageCanvasAction } from '../lib/canvas_action';
  import { IS_TAURI_BRIDGE, closeDocument, openDocument, pickPdfFilesDialog } from '../lib/ipc';
  import { compareDocuments, renderCompareDiffBitmap } from '../lib/ipc_office';
  import { studio } from '../lib/store.svelte';
  import type { CompareReport } from '../lib/types';

  let rightDocId = $state<number | null>(null);
  let rightDocOwned = $state(false);
  let rightPageCount = $state(0);
  let showDiffOverlay = $state(true);
  let pageIndex = $state(0);
  let compareZoom = $state(1);
  let report = $state<CompareReport | null>(null);
  let loading = $state(false);
  let rightPassword = $state('');
  let rightNeedsPassword = $state(false);
  let overlayCanvas = $state<HTMLCanvasElement | null>(null);
  let leftStageEl = $state<HTMLDivElement | null>(null);
  let rightStageEl = $state<HTMLDivElement | null>(null);
  let syncingScroll = false;

  const leftDoc = $derived(
    studio.tabs.find((t) => t.path === studio.compareLeftPath) ?? null,
  );
  const rightOpenTab = $derived(
    studio.tabs.find((t) => t.path === studio.compareRightPath) ?? null,
  );

  function syncPaneScroll(from: 'left' | 'right'): void {
    if (syncingScroll || !leftStageEl || !rightStageEl) return;
    const src = from === 'left' ? leftStageEl : rightStageEl;
    const dst = from === 'left' ? rightStageEl : leftStageEl;
    syncingScroll = true;
    dst.scrollTop = src.scrollTop;
    dst.scrollLeft = src.scrollLeft;
    queueMicrotask(() => { syncingScroll = false; });
  }

  function releaseRightDoc(): void {
    if (rightDocId !== null && rightDocOwned) {
      const stale = rightDocId;
      void closeDocument(stale);
    }
    rightDocId = null;
    rightDocOwned = false;
    rightPageCount = 0;
    report = null;
    pageIndex = 0;
    rightPassword = '';
    rightNeedsPassword = false;
    studio.compareRightPath = '';
  }

  onDestroy(() => releaseRightDoc());

  async function pickRightFile(): Promise<void> {
    const picked = await pickPdfFilesDialog();
    if (!picked[0]) return;
    rightPassword = '';
    rightNeedsPassword = false;
    studio.compareRightPath = picked[0];
    await runComparison();
  }

  function closeCompare(): void {
    releaseRightDoc();
    studio.compareModeOpen = false;
  }

  async function runComparison(): Promise<void> {
    if (!studio.compareLeftPath || !studio.compareRightPath) return;
    loading = true;
    try {
      const prevId = rightDocOwned ? rightDocId : null;
      const pw = rightPassword.trim() || undefined;
      if (rightOpenTab) {
        rightDocId = rightOpenTab.docId;
        rightDocOwned = false;
        rightPageCount = rightOpenTab.pageCount;
        rightNeedsPassword = false;
      } else {
        const opened = await openDocument(studio.compareRightPath, pw);
        rightDocId = opened.doc_id;
        rightDocOwned = true;
        rightPageCount = opened.page_count;
        rightNeedsPassword = false;
      }
      if (prevId !== null && prevId !== rightDocId) {
        void closeDocument(prevId);
      }
      report = await compareDocuments(
        studio.compareLeftPath,
        studio.compareRightPath,
        leftDoc?.password ?? null,
        rightOpenTab?.password ?? pw ?? null,
      );
      pageIndex = 0;
    } catch (err) {
      const msg = String(err);
      if (msg.toLowerCase().includes('password')) {
        rightNeedsPassword = true;
      } else {
        studio.showToast(msg);
      }
    } finally {
      loading = false;
    }
  }

  $effect(() => {
    if (!studio.compareModeOpen) {
      releaseRightDoc();
      return;
    }
    if (!IS_TAURI_BRIDGE && !studio.compareRightPath) {
      studio.compareRightPath = 'preview://contract-2026-v2.pdf';
      void runComparison();
    }
  });

  $effect(() => {
    if (!studio.compareModeOpen || !showDiffOverlay || !overlayCanvas || !report) return;
    let canceled = false;
    void renderCompareDiffBitmap(
      studio.compareLeftPath,
      studio.compareRightPath,
      pageIndex,
      leftDoc?.password ?? null,
      rightOpenTab?.password ?? (rightPassword.trim() || null),
    )
      .then((frame) => {
        if (canceled || !overlayCanvas) {
          frame.bitmap.close();
          return;
        }
        overlayCanvas.width = frame.width;
        overlayCanvas.height = frame.height;
        const ctx = overlayCanvas.getContext('2d');
        ctx?.drawImage(frame.bitmap, 0, 0);
        frame.bitmap.close();
      })
      .catch((err) => {
        if (!canceled) {
          studio.showToast(String(err));
        }
      });
    return () => {
      canceled = true;
    };
  });

  const currentSummary = $derived(
    report?.pages.find((p) => p.page_index === pageIndex) ?? null,
  );
</script>

{#if studio.compareModeOpen}
  <div
    class="compare-shell"
    role="dialog"
    aria-modal="true"
    tabindex="-1"
    aria-label={i18n.msg.compareTitle}
    use:modalDialog={{ open: studio.compareModeOpen, onClose: closeCompare }}
  >
    <header class="compare-bar">
      <div class="bar-left">
        <GitCompare size={16} />
        <strong>{i18n.msg.compareTitle}</strong>
        {#if report}
          <span class="changed-badge tabular-nums">
            {i18n.msg.compareChangedCount.replace('{count}', String(report.changed_pages))}
          </span>
        {/if}
      </div>

      <div class="bar-controls">
        <div class="zoom-pair" role="group" aria-label={i18n.msg.compareSyncZoom}>
          <button type="button" class="mini-zoom" onclick={() => (compareZoom = Math.max(0.5, Number((compareZoom - 0.15).toFixed(2))))} aria-label={i18n.msg.zoomOut}>
            <ZoomOut size={13} />
          </button>
          <span class="zoom-pct tabular-nums">{Math.round(compareZoom * 100)}%</span>
          <button type="button" class="mini-zoom" onclick={() => (compareZoom = Math.min(2.0, Number((compareZoom + 0.15).toFixed(2))))} aria-label={i18n.msg.zoomIn}>
            <ZoomIn size={13} />
          </button>
        </div>
        {#if studio.tabs.length > 1}
          <select
            class="tab-select"
            aria-label={i18n.msg.compareLeftLabel}
            value={leftDoc ? String(leftDoc.docId) : ''}
            onchange={(e) => {
              const picked = studio.tabs.find((t) => String(t.docId) === e.currentTarget.value);
              if (picked) { studio.compareLeftPath = picked.path; if (studio.compareRightPath) void runComparison(); }
            }}
          >
            {#each studio.tabs as t (t.tabId)}
              <option value={String(t.docId)}>{t.title}</option>
            {/each}
          </select>
          <select
            class="tab-select"
            aria-label={i18n.msg.compareRightLabel}
            value={rightOpenTab ? String(rightOpenTab.docId) : ''}
            onchange={(e) => {
              const picked = studio.tabs.find((t) => String(t.docId) === e.currentTarget.value);
              if (picked) { studio.compareRightPath = picked.path; void runComparison(); }
            }}
          >
            <option value="">{i18n.msg.compareSelectOpenTab}</option>
            {#each studio.tabs as t (t.tabId)}
              <option value={String(t.docId)}>{t.title}</option>
            {/each}
          </select>
        {/if}
        <label class="check-pill">
          <input type="checkbox" bind:checked={showDiffOverlay} />
          <span>{i18n.msg.compareShowOverlay}</span>
        </label>
        <button type="button" class="btn-outline" onclick={() => pickRightFile()}>
          <FolderOpen size={14} />
          <span>{i18n.msg.comparePickRight}</span>
        </button>
        {#if rightNeedsPassword}
          <input
            type="password"
            class="pw-inline"
            bind:value={rightPassword}
            placeholder={i18n.msg.passwordDialogPlaceholder}
            aria-label={i18n.msg.passwordDialogPlaceholder}
            onkeydown={(e) => {
              if (e.key === 'Enter') void runComparison();
            }}
          />
          <button type="button" class="btn-outline" onclick={() => runComparison()}>
            {i18n.msg.passwordUnlockOpen}
          </button>
        {/if}
        <button
          type="button"
          class="btn-close"
          onclick={() => closeCompare()}
          aria-label={i18n.msg.cancel}
        >
          <X size={16} />
        </button>
      </div>
    </header>

    <div class="compare-body">
      <div class="panes">
        <div class="pane">
          <span class="pane-label">{leftDoc?.title ?? studio.compareLeftPath.split(/[/\\]/).pop()}</span>
          <div class="canvas-stage" bind:this={leftStageEl} onscroll={() => syncPaneScroll('left')}>
            {#if leftDoc && pageIndex < leftDoc.pageCount}
              <canvas
                class="compare-canvas"
                style:width={`${Math.round(compareZoom * 100)}%`}
                use:pageCanvasAction={{
                  docId: leftDoc.docId,
                  pageIndex,
                  dpi: 110,
                  version: leftDoc.versionBump,
                  rotation: 0,
                  priority: 2,
                }}
              ></canvas>
            {/if}
          </div>
        </div>

        <div class="pane">
          <span class="pane-label">{studio.compareRightPath.split(/[/\\]/).pop()}</span>
          <div class="canvas-stage" bind:this={rightStageEl} onscroll={() => syncPaneScroll('right')}>
            {#if showDiffOverlay && report}
              <canvas bind:this={overlayCanvas} class="compare-canvas" style:width={`${Math.round(compareZoom * 100)}%`}></canvas>
            {:else if !showDiffOverlay && rightDocId !== null && pageIndex < rightPageCount}
              <canvas
                class="compare-canvas"
                style:width={`${Math.round(compareZoom * 100)}%`}
                use:pageCanvasAction={{
                  docId: rightDocId,
                  pageIndex,
                  dpi: 110,
                  version: 0,
                  rotation: 0,
                  priority: 2,
                }}
              ></canvas>
            {/if}
          </div>
        </div>
      </div>

      <aside class="diff-sidebar">
        <div class="page-pills">
          {#if report}
            {#each report.pages as p (p.page_index)}
              {@const changed = p.has_text_diff || p.visual_diff_pct > 0.05}
              <button
                type="button"
                class="page-pill tabular-nums"
                class:active={pageIndex === p.page_index}
                class:changed={changed}
                aria-current={pageIndex === p.page_index ? 'page' : undefined}
                aria-label={`${i18n.msg.pageLabel} ${p.page_index + 1} — ${changed ? i18n.msg.compareChangedCount.replace('{count}', '1') : i18n.msg.compareNoDiff}`}
                onclick={() => (pageIndex = p.page_index)}
              >
                {i18n.msg.pageLabel} {p.page_index + 1}{changed ? '*' : ''}
              </button>
            {/each}
          {/if}
        </div>

        <div class="diff-details">
          {#if loading}
            <p class="muted">{i18n.msg.compareLoading}</p>
          {:else if currentSummary && (currentSummary.added_lines.length > 0 || currentSummary.removed_lines.length > 0)}
            {#if currentSummary.added_lines.length > 0}
              <span class="diff-tag add">{i18n.msg.compareAdded}</span>
              {#each currentSummary.added_lines as line}
                <p class="line add">+ {line}</p>
              {/each}
            {/if}
            {#if currentSummary.removed_lines.length > 0}
              <span class="diff-tag del">{i18n.msg.compareRemoved}</span>
              {#each currentSummary.removed_lines as line}
                <p class="line del">- {line}</p>
              {/each}
            {/if}
          {:else}
            <p class="muted">{i18n.msg.compareNoDiff}</p>
          {/if}
        </div>
      </aside>
    </div>
  </div>
{/if}

<style>
  .compare-shell {
    position: fixed;
    inset: 0;
    z-index: 50;
    display: flex;
    flex-direction: column;
    background: var(--bg-desk);
  }
  .compare-bar {
    min-height: 46px;
    padding: 6px 16px;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    background: var(--bg-chrome);
    border-bottom: 1px solid var(--border);
  }
  .bar-left, .bar-controls { display: flex; flex-wrap: wrap; align-items: center; gap: 10px; }
  .bar-left { color: var(--accent); }
  .bar-left strong { color: var(--ink); font-size: 13.5px; }
  .changed-badge { font-size: 11.5px; padding: 2px 8px; border-radius: 999px; background: var(--danger-soft); color: var(--danger); font-weight: 600; }
  .check-pill { display: inline-flex; align-items: center; gap: 6px; font-size: 12px; cursor: pointer; }
  .btn-outline { height: 30px; padding: 0 10px; border-radius: 7px; border: 1px solid var(--border-strong); background: transparent; color: var(--ink); font-size: 12px; font-weight: 600; display: inline-flex; align-items: center; gap: 6px; cursor: pointer; }
  .pw-inline, .tab-select { height: 30px; max-width: 155px; padding: 0 9px; border-radius: 7px; border: 1px solid var(--border-strong); background: var(--bg-desk); color: var(--ink); font-size: 12px; }
  .zoom-pair { display: inline-flex; align-items: center; gap: 4px; padding: 2px; border: 1px solid var(--border); border-radius: 7px; background: var(--bg-desk); }
  .mini-zoom { width: 24px; height: 24px; border: none; border-radius: 5px; background: transparent; color: var(--ink); cursor: pointer; display: inline-flex; align-items: center; justify-content: center; }
  .zoom-pct { font-size: 12px; font-weight: 600; min-width: 38px; text-align: center; }
  .btn-close { width: 30px; height: 30px; border: none; border-radius: 6px; background: transparent; color: var(--ink-muted); cursor: pointer; display: inline-flex; align-items: center; justify-content: center; }
  .compare-body { flex: 1; min-height: 0; display: flex; overflow: hidden; }
  .panes { flex: 1; min-width: 0; display: grid; grid-template-columns: 1fr 1fr; gap: 12px; padding: 14px; overflow: hidden; }
  .pane { display: flex; flex-direction: column; gap: 6px; min-height: 0; }
  .pane-label { font-size: 12px; font-weight: 600; color: var(--ink-muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .canvas-stage { flex: 1; overflow: auto; display: flex; justify-content: center; align-items: flex-start; background: var(--bg-chrome-subtle); border-radius: 8px; padding: 12px; }
  .compare-canvas { height: auto; background: #ffffff; box-shadow: var(--shadow-paper); flex-shrink: 0; }
  .diff-sidebar { width: 276px; border-left: 1px solid var(--border); background: var(--bg-chrome); display: flex; flex-direction: column; padding: 12px; gap: 12px; overflow-y: auto; }
  .page-pills { display: flex; flex-wrap: wrap; gap: 8px; }
  .page-pill { height: 28px; padding: 0 10px; border-radius: 6px; border: 1px solid var(--border); background: var(--bg-desk); color: var(--ink-muted); font-size: 12px; cursor: pointer; }
  .page-pill.changed { border-color: var(--danger); color: var(--danger); }
  .page-pill.active { background: var(--accent); border-color: var(--accent); color: var(--accent-ink); font-weight: 600; }
  .diff-details { display: flex; flex-direction: column; gap: 8px; }
  .diff-tag { font-size: 11px; font-weight: 700; text-transform: uppercase; letter-spacing: 0.03em; }
  .diff-tag.add { color: var(--accent); }
  .diff-tag.del { color: var(--danger); }
  .line { margin: 0; padding: 6px 8px; border-radius: 6px; font-size: 12px; user-select: text; }
  .line.add { background: var(--accent-soft); }
  .line.del { background: var(--danger-soft); }
  .muted { margin: 0; font-size: 12px; color: var(--ink-muted); }

  @media (max-width: 860px) {
    .compare-body { flex-direction: column; }
    .panes { grid-template-columns: 1fr; }
    .diff-sidebar { width: 100%; max-height: 36vh; border-left: none; border-top: 1px solid var(--border); }
  }
</style>
