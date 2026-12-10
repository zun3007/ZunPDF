<script lang="ts">
  import { CheckCircle2, ShieldAlert, Trash2 } from 'lucide-svelte';
  import { i18n } from '../i18n/index.svelte';
  import { pickSavePdfDialog, redactDocument } from '../lib/ipc_office';
  import { studio } from '../lib/store.svelte';
  import type { RedactionReceipt, RedactionRegion } from '../lib/types';

  interface Props {
    embedded?: boolean;
  }

  let { embedded = false }: Props = $props();

  let confirmed = $state(false);
  let running = $state(false);
  let receipt = $state<RedactionReceipt | null>(null);

  const doc = $derived(studio.activeDoc);

  $effect(() => {
    const _tabKey = doc?.tabId ?? '';
    receipt = null;
    confirmed = false;
  });

  async function handleApplyRedaction(): Promise<void> {
    if (!doc || studio.pendingRedactions.length === 0 || !confirmed) return;
    const outPath = await pickSavePdfDialog(`redacted-${doc.title}`);
    if (!outPath) return;
    running = true;
    receipt = null;
    try {
      const payloadRegions: RedactionRegion[] = studio.pendingRedactions.map(
        ({ page_index, rect, label, fill_rgb }) => ({ page_index, rect, label, fill_rgb }),
      );
      receipt = await redactDocument(doc.path, payloadRegions, outPath, doc.password);
      studio.clearPendingRedactions();
      confirmed = false;
      if (!outPath.startsWith('preview://')) {
        await studio.reloadTabsForPath(outPath, doc.password);
      }
      studio.showToast(i18n.msg.redactVerifiedBanner);
    } catch (err) {
      studio.showToast(String(err));
    } finally {
      running = false;
    }
  }
</script>

{#if doc && (embedded || studio.activeLens === 'annotate')}
  <div class={embedded ? 'redact-embedded' : 'redact-drawer'} aria-label={i18n.msg.redactTitle}>
    {#if !embedded}
      <div class="drawer-header">
        <div class="title-row">
          <ShieldAlert size={16} />
          <strong>{i18n.msg.redactTitle}</strong>
        </div>
        <p class="hint">{i18n.msg.redactHint}</p>
      </div>
    {:else}
      <p class="hint embedded-hint">{i18n.msg.redactHint}</p>
    {/if}

    <div class="regions-list">
      {#if studio.pendingRedactions.length === 0}
        <p class="empty-msg">{i18n.msg.redactEmpty}</p>
      {:else}
        {#each studio.pendingRedactions as box (box.uid)}
          <div class="region-item">
            <div class="region-meta">
              <span class="badge tabular-nums">{i18n.msg.pageLabel} {box.page_index + 1}</span>
              <button
                type="button"
                class="del-btn"
                onclick={() => studio.removePendingRedaction(box.uid)}
                title={i18n.msg.redactRemoveBox}
                aria-label={i18n.msg.redactRemoveBox}
              >
                <Trash2 size={14} />
              </button>
            </div>
            <input
              type="text"
              class="label-input"
              aria-label={i18n.msg.redactLabelPlaceholder}
              placeholder={i18n.msg.redactLabelPlaceholder}
              value={box.label ?? ''}
              oninput={(e) => {
                box.label = e.currentTarget.value || null;
              }}
            />
          </div>
        {/each}
      {/if}
    </div>

    {#if receipt}
      <div class="receipt-box" role="status">
        <div class="receipt-head">
          <CheckCircle2 size={16} />
          <strong>{i18n.msg.redactVerifiedBanner}</strong>
        </div>
        <p>
          {i18n.msg.redactSummary
            .replace('{regions}', String(receipt.regions_applied))
            .replace('{pages}', String(receipt.pages_redacted))}
        </p>
        {#if !receipt.output_path.startsWith('preview://')}
          <button
            type="button"
            class="btn-soft"
            onclick={() => receipt && studio.openOrReloadPath(receipt.output_path, doc.password)}
          >
            {i18n.msg.openResultFile}
          </button>
        {/if}
      </div>
    {/if}

    <div class="drawer-footer">
      <label class="confirm-row">
        <input type="checkbox" bind:checked={confirmed} />
        <span>{i18n.msg.redactConfirmCheck}</span>
      </label>

      <button
        type="button"
        class="btn-danger-cta"
        disabled={running || !confirmed || studio.pendingRedactions.length === 0}
        onclick={() => handleApplyRedaction()}
      >
        <span>{running ? i18n.msg.redactApplying : i18n.msg.redactApply}</span>
      </button>
    </div>
  </div>
{/if}

<style>
  .redact-embedded {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .embedded-hint {
    padding: 10px 12px 0;
  }

  .redact-drawer {
    width: 296px;
    min-width: 272px;
    border-left: 1px solid var(--border);
    background-color: var(--bg-chrome);
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .drawer-header {
    padding: 14px 16px;
    border-bottom: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .title-row {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--danger);
    font-size: 13.5px;
  }

  .hint {
    margin: 0;
    font-size: 12px;
    color: var(--ink-muted);
    line-height: 1.4;
  }

  .regions-list {
    flex: 1;
    overflow-y: auto;
    padding: 12px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .empty-msg {
    margin: 8px 4px;
    padding: 12px;
    border-radius: 8px;
    border: 1px dashed var(--border-strong);
    color: var(--ink-muted);
    font-size: 12px;
  }

  .region-item {
    padding: 10px;
    border-radius: 8px;
    border: 1px solid var(--border);
    background-color: var(--bg-desk);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .region-meta {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .badge {
    font-size: 11.5px;
    font-weight: 600;
    color: var(--danger);
    background-color: var(--danger-soft);
    padding: 2px 8px;
    border-radius: 999px;
  }

  .del-btn {
    width: 28px;
    height: 28px;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--bg-chrome);
    color: var(--ink-muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
  }

  .del-btn:hover { color: var(--danger); border-color: var(--danger); }

  .label-input {
    width: 100%;
    height: 30px;
    padding: 0 10px;
    border: 1px solid var(--border-strong);
    border-radius: 6px;
    background-color: var(--bg-chrome);
    color: var(--ink);
    font-size: 12px;
  }

  .receipt-box {
    margin: 0 12px 12px;
    padding: 10px 12px;
    border-radius: 8px;
    border: 1px solid var(--accent);
    background-color: var(--accent-soft);
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-size: 12px;
  }

  .receipt-head {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--accent);
  }

  .receipt-box p { margin: 0; color: var(--ink); }

  .btn-soft {
    align-self: flex-start;
    height: 28px;
    padding: 0 10px;
    border-radius: 6px;
    border: 1px solid var(--accent);
    background: var(--bg-chrome);
    color: var(--accent);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
  }

  .drawer-footer {
    padding: 12px 16px;
    border-top: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .confirm-row {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    font-size: 11.5px;
    color: var(--ink-muted);
    cursor: pointer;
  }

  .btn-danger-cta {
    min-height: 34px;
    border: none;
    border-radius: 8px;
    background-color: var(--danger-bg);
    color: var(--danger-ink);
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
  }

  .btn-danger-cta:disabled { opacity: 0.4; cursor: not-allowed; }

  @media (max-width: 720px) {
    .redact-drawer {
      width: 100%;
      min-width: 0;
      max-height: 45vh;
      border-left: none;
      border-top: 1px solid var(--border);
    }
  }
</style>
