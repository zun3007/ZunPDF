<script lang="ts">
  import { ShieldCheck } from 'lucide-svelte';
  import { i18n } from '../i18n/index.svelte';
  import { studio } from '../lib/store.svelte';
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
      <span class="meta-text tabular-nums">
        {i18n.msg.pageLabel} {studio.activeDoc.currentPage + 1} {i18n.msg.ofPages} {studio.activeDoc.pageCount}
      </span>
      <span class="dot-sep">·</span>
      <span class="meta-text tabular-nums">
        {Math.round(studio.activeDoc.zoom * 100)}%
      </span>
      <span class="dot-sep">·</span>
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
    height: 28px;
    min-height: 28px;
    padding: 0 12px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    background-color: var(--bg-chrome);
    border-top: 1px solid var(--border);
    font-size: 12px;
    color: var(--ink-muted);
  }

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
    font-size: 11px;
    font-weight: 500;
  }

  .meta-text {
    color: var(--ink-muted);
  }

  .dot-sep {
    color: var(--border-strong);
  }
</style>
