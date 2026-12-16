<script lang="ts">
  import { ScanText, X } from 'lucide-svelte';
  import { i18n } from '../i18n/index.svelte';
  import { modalDialog } from '../lib/a11y';
  import { pickSavePdfDialog } from '../lib/ipc_office';
  import { listAddons, runOcrDocument } from '../lib/ipc_phase3';
  import { ensureOcrPack } from '../lib/ipc_stage';
  import { studio } from '../lib/store.svelte';
  import type { AddonStatus, OcrDocumentReport } from '../lib/types';

  let dialogEl = $state<HTMLDialogElement | null>(null);
  let pageRanges = $state('');
  let autoRotate = $state(true);
  let deskew = $state(true);
  let running = $state(false);
  let installingPack = $state(false);
  let ocrPackReady = $state(false);
  let errorMsg = $state<string | null>(null);
  let report = $state<OcrDocumentReport | null>(null);

  let pressedOutside = false;

  const doc = $derived(studio.activeDoc);

  $effect(() => {
    if (!dialogEl) return;
    if (studio.ocrModalOpen && !dialogEl.open) {
      errorMsg = null;
      report = null;
      dialogEl.showModal();
      void listAddons()
        .then((items: AddonStatus[]) => {
          const pack = items.find((a) => a.id === 'OcrVietnamesePack');
          ocrPackReady = Boolean(pack?.installed);
        })
        .catch(() => {
          ocrPackReady = false;
        });
    } else if (!studio.ocrModalOpen && dialogEl.open) {
      dialogEl.close();
    }
  });

  function isOutside(e: PointerEvent): boolean {
    if (!dialogEl) return false;
    const r = dialogEl.getBoundingClientRect();
    return e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
  }

  function close(): void {
    if (running || installingPack) return;
    errorMsg = null;
    studio.ocrModalOpen = false;
  }

  async function installOcrPackNow(): Promise<void> {
    installingPack = true;
    errorMsg = null;
    try {
      const updated = await ensureOcrPack();
      ocrPackReady = Boolean(updated.installed);
      if (ocrPackReady) studio.showToast(i18n.msg.addonInstalledOk);
    } catch (err) {
      errorMsg = String(err);
    } finally {
      installingPack = false;
    }
  }

  async function startOcr(): Promise<void> {
    if (!doc) return;
    const base = doc.title.replace(/\.pdf$/i, '');
    const out = await pickSavePdfDialog(`${base}_CoTheTimKiem.pdf`);
    if (!out) return;
    running = true;
    errorMsg = null;
    try {
      report = await runOcrDocument(
        doc.path,
        { language: 'vi+en', auto_rotate: autoRotate, deskew, page_ranges: pageRanges, render_dpi: 300 },
        out,
        doc.password,
      );
      studio.showToast(
        i18n.msg.ocrSuccess
          .replace('{pages}', String(report.pages_processed))
          .replace('{blocks}', String(report.total_blocks))
          .replace('{path}', out),
      );
      if (!out.startsWith('preview://')) {
        await studio.openOrReloadPath(out, doc.password);
      }
    } catch (err) {
      errorMsg = String(err);
    } finally {
      running = false;
    }
  }
</script>

<dialog
  bind:this={dialogEl}
  use:modalDialog={{ open: studio.ocrModalOpen, onClose: close }}
  closedby={running || installingPack ? 'none' : 'any'}
  aria-labelledby="ocr-modal-title"
  class="ocr-dialog"
  oncancel={(e) => {
    e.preventDefault();
    close();
  }}
  onclose={close}
  onpointerdown={(e) => (pressedOutside = isOutside(e))}
  onpointerup={(e) => {
    const outside = pressedOutside && isOutside(e);
    pressedOutside = false;
    if (outside && !running && !installingPack) close();
  }}
>
  <header class="modal-head">
    <div class="head-title"><ScanText size={16} /> <h2 id="ocr-modal-title" class="modal-title">{i18n.msg.ocrTitle}</h2></div>
    <button type="button" class="close-btn" disabled={running || installingPack} onclick={close} aria-label={i18n.msg.cancel}><X size={15} /></button>
  </header>
  <div class="modal-body">
    <p class="hint-text">{i18n.msg.ocrDesc}</p>
    {#if !ocrPackReady}
      <div class="pack-warn">
        <span>{i18n.msg.ocrPackMissingHint}</span>
        <button type="button" class="btn-soft" disabled={running || installingPack} onclick={() => installOcrPackNow()}>
          {installingPack ? i18n.msg.addonInstalling : i18n.msg.ocrQuickInstallBtn}
        </button>
        {#if studio.ocrAddonProgress && studio.ocrAddonProgress.phase === 'downloading'}
          <span class="tabular-nums">
            {i18n.msg.ocrLiveDownloading.replace('{pct}', String(Math.round(studio.ocrAddonProgress.percent)))}
          </span>
        {/if}
      </div>
    {/if}
    <label class="field-label">
      <span>{i18n.msg.wmPagesLabel}</span>
      <input type="text" class="field-in" disabled={running || installingPack} bind:value={pageRanges} placeholder="1-3, 5" />
    </label>
    <label class="check-row"><input type="checkbox" disabled={running || installingPack} bind:checked={autoRotate} /> <span>{i18n.msg.ocrAutoRotate}</span></label>
    <label class="check-row"><input type="checkbox" disabled={running || installingPack} bind:checked={deskew} /> <span>{i18n.msg.ocrDeskew}</span></label>
    {#if report}
      <div class="result-card">
        {i18n.msg.ocrDoneSummary
          .replace('{pages}', String(report.pages_processed))
          .replace('{blocks}', String(report.total_blocks))
          .replace('{chars}', String(report.total_chars))}
      </div>
    {/if}
    {#if errorMsg}<p class="err-text">{errorMsg}</p>{/if}
  </div>
  <footer class="modal-foot">
    <button type="button" class="btn-outline" disabled={running || installingPack} onclick={close}>{i18n.msg.cancel}</button>
    <button type="button" class="btn-primary" disabled={running || installingPack || !ocrPackReady || !doc} onclick={() => startOcr()}>
      {running ? i18n.msg.ocrRunning : i18n.msg.ocrStartBtn}
    </button>
  </footer>
</dialog>

<style>
  .ocr-dialog { width: min(460px, 92vw); }
  .modal-head { display: flex; align-items: center; justify-content: space-between; padding: 14px 18px; border-bottom: 1px solid var(--border); }
  .head-title { display: flex; align-items: center; gap: 8px; font-size: 14px; }
  .modal-title { margin: 0; font-size: 14px; font-weight: 600; }
  .close-btn { width: 28px; height: 28px; border: none; border-radius: 6px; background: transparent; color: var(--ink-muted); cursor: pointer; display: inline-flex; align-items: center; justify-content: center; }
  .close-btn:disabled, .btn-outline:disabled { opacity: 0.45; cursor: not-allowed; }
  .modal-body { padding: 16px 18px; display: flex; flex-direction: column; gap: 10px; }
  .hint-text { margin: 0; font-size: 12.5px; color: var(--ink-muted); line-height: 1.45; }
  .pack-warn { padding: 10px; border-radius: 8px; border: 1px solid var(--warn-ink); background: var(--warn-soft); color: var(--warn-ink); font-size: 12px; display: flex; flex-direction: column; gap: 8px; }
  .field-label { display: flex; flex-direction: column; gap: 4px; font-size: 12px; font-weight: 500; }
  .field-in { height: 34px; padding: 0 10px; border: 1px solid var(--border-control); border-radius: 7px; background: var(--bg-desk); color: var(--ink); font-size: 12.5px; }
  .field-in:disabled { opacity: 0.55; cursor: not-allowed; }
  .check-row { display: flex; align-items: center; gap: 8px; font-size: 12.5px; cursor: pointer; }
  .check-row:has(input:disabled) { opacity: 0.6; cursor: not-allowed; }
  .result-card { padding: 10px; border-radius: 8px; border: 1px solid var(--accent); background: var(--accent-soft); color: var(--accent); font-size: 12.5px; font-weight: 500; }
  .err-text { margin: 0; font-size: 12px; color: var(--danger); }
  .modal-foot { display: flex; justify-content: flex-end; gap: 8px; padding: 12px 18px; border-top: 1px solid var(--border); }
  .btn-soft, .btn-outline, .btn-primary { height: 32px; padding: 0 12px; border-radius: 7px; font-size: 12.5px; font-weight: 600; cursor: pointer; }
  .btn-soft { border: 1px solid var(--accent); background: var(--accent-soft); color: var(--accent); align-self: flex-start; }
  .btn-soft:disabled { opacity: 0.45; cursor: not-allowed; }
  .btn-outline { border: 1px solid var(--border-control); background: transparent; color: var(--ink); }
  .btn-primary { border: none; background: var(--accent); color: var(--accent-ink); }
  .btn-primary:disabled { opacity: 0.5; cursor: not-allowed; }
</style>
