<script lang="ts">
  import { ShieldCheck } from 'lucide-svelte';
  import { i18n } from '../i18n/index.svelte';
  import { studio } from '../lib/store.svelte';
  import { computeDocScalePct } from '../lib/viewport_nav';

  let pageDraft = $state('1');
  let pageJumpEl = $state<HTMLInputElement | null>(null);

  const scalePct = $derived(
    studio.activeDoc
      ? computeDocScalePct(studio.activeDoc, studio.sideRailOpen, studio.activeLens)
      : 100,
  );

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
</style>
