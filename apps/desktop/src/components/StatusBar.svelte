<script lang="ts">
  import { ShieldCheck, X } from 'lucide-svelte';
  import { i18n } from '../i18n/index.svelte';
  import { installAppUpdate } from '../lib/ipc_phase3';
  import { studio } from '../lib/store.svelte';
  import { computeDocScalePct } from '../lib/viewport_nav';

  let pageDraft = $state('1');
  let pageJumpEl = $state<HTMLInputElement | null>(null);
  let installingUpdate = $state(false);

  const scalePct = $derived(
    studio.activeDoc
      ? computeDocScalePct(studio.activeDoc, studio.sideRailOpen, studio.activeLens)
      : 100,
  );

  async function handleUpdateClick(): Promise<void> {
    if (installingUpdate) return;
    installingUpdate = true;
    try {
      const ok = await installAppUpdate();
      if (ok) {
        const { relaunch } = await import('@tauri-apps/plugin-process');
        await relaunch();
      }
    } catch (err) {
      studio.showToast(String(err));
    } finally {
      installingUpdate = false;
    }
  }

  $effect(() => {
    if (studio.activeDoc && (!pageJumpEl || document.activeElement !== pageJumpEl)) {
      pageDraft = String(studio.activeDoc.currentPage + 1);
    }
  });

  function commitPageJump(): void {
    const doc = studio.activeDoc;
    if (!doc) return;
    const parsed = Number.parseInt(pageDraft, 10);
    if (Number.isFinite(parsed)) {
      const clamped = Math.max(1, Math.min(doc.pageCount, parsed));
      pageDraft = String(clamped);
      studio.jumpToPage(clamped - 1);
    } else {
      pageDraft = String(doc.currentPage + 1);
    }
  }
</script>

<footer class="status-bar">
  <div class="status-left">
    <span class="privacy-chip">
      <ShieldCheck size={13} />
      <span>{i18n.msg.privacyBadge}</span>
    </span>
    {#if studio.activeDoc?.anyStripSliced}
      <span class="badge-chip">{i18n.msg.stripSlicedBadge}</span>
    {/if}
    {#if studio.ocrProgress.phase === 'downloading'}
      <span class="ocr-pill tabular-nums" role="status">
        {i18n.msg.ocrLiveDownloading.replace('{pct}', String(studio.ocrProgress.percent))}
      </span>
    {:else if studio.ocrProgress.phase === 'scanning' && studio.ocrProgress.totalPages > 0}
      <span class="ocr-pill tabular-nums" role="status">
        {i18n.msg.ocrLiveScanning.replace('{done}', String(studio.ocrProgress.pagesReady)).replace('{total}', String(studio.ocrProgress.totalPages))}
      </span>
    {:else if studio.ocrProgress.phase === 'error'}
      <span class="badge-chip" role="status">{i18n.msg.ocrLiveError}</span>
    {/if}
    {#if studio.availableUpdateVersion && !studio.updateBannerDismissed}
      <span class="update-pill">
        <button type="button" class="update-btn" disabled={installingUpdate} onclick={() => void handleUpdateClick()}>
          {installingUpdate ? i18n.msg.updateInstalling : i18n.msg.updatePillBtn.replace('{version}', studio.availableUpdateVersion)}
        </button>
        <button type="button" class="update-dismiss" onclick={() => (studio.updateBannerDismissed = true)} aria-label={i18n.msg.updateDismissBtn} title={i18n.msg.updateDismissBtn}>
          <X size={12} />
        </button>
      </span>
    {/if}
  </div>

  <div class="status-right">
    {#if studio.activeDoc}
      <form
        class="page-jump-form"
        onsubmit={(e) => {
          e.preventDefault();
          commitPageJump();
        }}
      >
        <label class="meta-text" for="status-page-jump">{i18n.msg.pageLabel}</label>
        <input
          bind:this={pageJumpEl}
          id="status-page-jump"
          type="text"
          inputmode="numeric"
          class="page-jump-input tabular-nums"
          bind:value={pageDraft}
          onblur={commitPageJump}
          aria-label={i18n.msg.pageJumpLabel}
        />
        <span class="meta-text tabular-nums">
          {i18n.msg.ofPages} {studio.activeDoc.pageCount}
        </span>
      </form>
      <span class="dot-sep" aria-hidden="true">·</span>
      <span class="meta-text tabular-nums">
        {scalePct}%
      </span>
      <span class="dot-sep" aria-hidden="true">·</span>
      <span class="meta-text tabular-nums">
        {studio.activeDoc.fileSizeMb.toFixed(2)} MB
      </span>
    {:else}
      <span class="meta-text meta-hint">{i18n.msg.openDocsTip}</span>
    {/if}
  </div>
</footer>

<style>
  .status-bar {
    height: 34px;
    min-height: 34px;
    padding: 0 12px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    overflow-x: auto;
    scrollbar-width: none;
    background-color: var(--bg-chrome);
    border-top: 1px solid var(--border);
    font-size: 12px;
    color: var(--ink-muted);
  }
  .status-bar::-webkit-scrollbar { display: none; }

  .status-left,
  .status-right {
    display: flex;
    align-items: center;
    gap: 8px;
    white-space: nowrap;
  }

  @media (max-width: 640px) {
    .meta-hint {
      display: none;
    }
  }

  .privacy-chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    color: var(--accent);
    font-weight: 500;
  }

  .badge-chip {
    padding: 1px 7px;
    border-radius: 999px;
    background-color: var(--warn-soft);
    color: var(--warn-ink);
    font-size: 12px;
    font-weight: 500;
  }

  .meta-text {
    color: var(--ink-muted);
  }

  .page-jump-form {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }

  .page-jump-input {
    width: 52px;
    height: 24px;
    padding: 0 4px;
    border: 1px solid var(--border-control);
    border-radius: 5px;
    background-color: var(--bg-desk);
    color: var(--ink);
    font-size: 12px;
    text-align: center;
  }

  .dot-sep {
    color: var(--ink-muted);
  }
  .ocr-pill { padding: 1px 8px; border-radius: 999px; background: var(--accent-soft); color: var(--accent); font-size: 12px; font-weight: 500; }
  .update-pill { display: inline-flex; align-items: center; gap: 4px; padding: 1px 6px 1px 8px; border-radius: 999px; background: var(--accent); color: var(--accent-ink); }
  .update-btn, .update-dismiss { border: none; background: transparent; color: inherit; font-size: 12px; font-weight: 600; cursor: pointer; display: inline-flex; align-items: center; padding: 0; }
  .update-btn { min-height: 24px; padding: 0 4px; }
  .update-dismiss { min-width: 24px; min-height: 24px; justify-content: center; padding: 2px; border-radius: 999px; }
</style>
