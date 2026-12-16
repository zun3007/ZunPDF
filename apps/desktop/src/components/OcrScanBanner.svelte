<script lang="ts">
  import { ScanText, X } from 'lucide-svelte';
  import { i18n } from '../i18n/index.svelte';
  import { detectScannedPages } from '../lib/ipc_edit';
  import { studio } from '../lib/store.svelte';

  let scannedPages = $state<number[]>([]);
  let dismissedForPath = $state('');
  let lastCheckedKey = '';

  const doc = $derived(studio.activeDoc);

  $effect(() => {
    if (!doc) {
      scannedPages = [];
      lastCheckedKey = '';
      return;
    }
    const ocrSeq = studio.lastOcrReady?.docId === doc.docId ? studio.lastOcrReady.seq : 0;
    const key = `${doc.docId}:${doc.versionBump}:${ocrSeq}`;
    if (key === lastCheckedKey) return;
    lastCheckedKey = key;
    let canceled = false;
    void detectScannedPages(doc.path, doc.password, doc.docId)
      .then((pages) => {
        if (!canceled) scannedPages = pages;
      })
      .catch(() => {
        if (!canceled) scannedPages = [];
      });
    return () => {
      canceled = true;
    };
  });

  const showBanner = $derived(
    Boolean(doc && scannedPages.length > 0 && dismissedForPath !== doc?.path),
  );
</script>

{#if showBanner && doc}
  <div class="ocr-banner" role="region" aria-label={i18n.msg.ocrTitle}>
    <div class="banner-copy">
      <ScanText size={15} />
      <span>{i18n.msg.ocrBannerHint.replace('{count}', String(scannedPages.length))}</span>
    </div>
    <div class="banner-actions">
      <button type="button" class="banner-cta" onclick={() => (studio.ocrModalOpen = true)}>
        {i18n.msg.ocrBannerAction}
      </button>
      <button
        type="button"
        class="banner-close"
        onclick={() => (dismissedForPath = doc.path)}
        aria-label={i18n.msg.dismiss}
      >
        <X size={13} />
      </button>
    </div>
  </div>
{/if}

<style>
  .ocr-banner {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 7px 14px;
    border-bottom: 1px solid var(--border);
    background-color: var(--accent-soft);
    color: var(--ink);
    font-size: 12px;
  }
  .banner-copy { display: flex; align-items: center; gap: 8px; color: var(--accent); font-weight: 500; }
  .banner-actions { display: flex; align-items: center; gap: 8px; flex-shrink: 0; }
  .banner-cta {
    height: 26px; padding: 0 11px; border: none; border-radius: 6px;
    background: var(--accent); color: var(--accent-ink); font-size: 11.5px; font-weight: 600; cursor: pointer;
  }
  .banner-close {
    width: 24px; height: 24px; border: none; border-radius: 5px; background: transparent;
    color: var(--ink-muted); display: inline-flex; align-items: center; justify-content: center; cursor: pointer;
  }
</style>
