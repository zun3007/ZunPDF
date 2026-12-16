<script lang="ts">
  import { Download, Paperclip } from 'lucide-svelte';
  import { i18n } from '../i18n/index.svelte';
  import { extractDocAttachment, formatAttachmentSizeMb } from '../lib/rail_helpers';
  import { studio } from '../lib/store.svelte';
  import type { DocumentTabState } from '../lib/types';

  interface Props {
    doc: DocumentTabState;
  }

  let { doc }: Props = $props();
  let busyIdx = $state<number | null>(null);

  async function handleExtract(index: number, name: string): Promise<void> {
    if (busyIdx !== null) return;
    busyIdx = index;
    try {
      const ok = await extractDocAttachment(doc, index, name);
      if (ok) studio.showToast(i18n.msg.attachmentExtractedToast.replace('{name}', name));
    } catch (err) {
      studio.showToast(String(err));
    } finally {
      busyIdx = null;
    }
  }
</script>

{#if doc.attachments.length === 0}
  <p class="rail-empty">{i18n.msg.attachmentsEmpty}</p>
{:else}
  <div class="att-list">
    {#each doc.attachments as att, idx (`${att.name}:${idx}`)}
      <div class="att-row">
        <div class="att-meta">
          <div class="att-name-row">
            <Paperclip size={13} />
            <span class="att-name" title={att.name}>{att.name}</span>
          </div>
          {#if att.size_bytes !== null}
            <span class="att-size tabular-nums">{formatAttachmentSizeMb(att.size_bytes)}</span>
          {/if}
        </div>
        <button
          type="button"
          class="att-btn"
          disabled={busyIdx !== null}
          onclick={() => void handleExtract(idx, att.name)}
          title={i18n.msg.attachmentSaveAsBtn}
          aria-label={`${i18n.msg.attachmentExtractBtn} ${att.name}`}
        >
          <Download size={13} />
        </button>
      </div>
    {/each}
  </div>
{/if}

<style>
  .rail-empty { margin: 0; padding: 8px; font-size: 12px; color: var(--ink-muted); line-height: 1.4; }
  .att-list { display: flex; flex-direction: column; gap: 8px; }
  .att-row {
    display: flex; align-items: center; justify-content: space-between; gap: 8px;
    padding: 8px; border: 1px solid var(--border); border-radius: 7px; background: var(--bg-desk);
  }
  .att-meta { min-width: 0; flex: 1; display: flex; flex-direction: column; gap: 2px; }
  .att-name-row { display: flex; align-items: center; gap: 5px; color: var(--ink); font-size: 12px; font-weight: 500; }
  .att-name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .att-size { font-size: 12px; color: var(--ink-muted); }
  .att-btn {
    width: 28px; height: 28px; flex-shrink: 0; border: 1px solid var(--border-control); border-radius: 6px;
    background: var(--bg-chrome); color: var(--ink); display: inline-flex; align-items: center; justify-content: center; cursor: pointer;
  }
  .att-btn:hover:not(:disabled) { border-color: var(--accent); color: var(--accent); background: var(--accent-soft); }
  .att-btn:disabled { opacity: 0.45; cursor: not-allowed; }
</style>
