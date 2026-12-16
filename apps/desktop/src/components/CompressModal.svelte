<script lang="ts">
  import { CheckCircle2, Minimize2, X } from 'lucide-svelte';
  import { i18n } from '../i18n/index.svelte';
  import { modalDialog } from '../lib/a11y';
  import { compressDocument, pickSavePdfDialog } from '../lib/ipc_office';
  import { stageCompress } from '../lib/ipc_stage';
  import { studio } from '../lib/store.svelte';
  import type { CompressPreset, CompressReport } from '../lib/types';

  let dialogEl = $state<HTMLDialogElement | null>(null);
  let preset = $state<CompressPreset>('Balanced');
  let stripMetadata = $state(true);
  let running = $state(false);
  let report = $state<CompressReport | null>(null);
  let savedPath = $state<string | null>(null);
  let errorMsg = $state<string | null>(null);
  let pressedOutside = false;

  const doc = $derived(studio.activeDoc);

  $effect(() => {
    if (!dialogEl) return;
    if (studio.compressModalOpen && !dialogEl.open) {
      report = null;
      savedPath = null;
      errorMsg = null;
      dialogEl.showModal();
    } else if (!studio.compressModalOpen && dialogEl.open) {
      dialogEl.close();
    }
  });

  function close(force = false): void {
    if (force === true || !running) studio.compressModalOpen = false;
  }

  function isOutside(e: PointerEvent): boolean {
    if (!dialogEl) return false;
    const r = dialogEl.getBoundingClientRect();
    return e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
  }

  async function stageInRam(): Promise<void> {
    if (!doc || running) return;
    running = true; errorMsg = null;
    try {
      if (await studio.runDocMutation(doc, () => stageCompress(doc.docId, { preset, strip_metadata: stripMetadata, min_ssim: 0.9 }))) {
        studio.showToast(i18n.msg.stagedToDraftToast);
        close(true);
      }
    } catch (err) { errorMsg = String(err); }
    finally { running = false; }
  }

  async function handleSubmit(e: SubmitEvent): Promise<void> {
    e.preventDefault();
    if (!doc) return;
    const out = await pickSavePdfDialog(`compressed-${doc.title}`);
    if (!out) return;
    running = true;
    errorMsg = null;
    try {
      report = await compressDocument(
        doc.path,
        { preset, strip_metadata: stripMetadata, min_ssim: 0.9 },
        out,
        doc.password,
      );
      savedPath = out;
      if (!out.startsWith('preview://')) {
        await studio.openOrReloadPath(out, doc.password);
      }
    } catch (err) {
      errorMsg = String(err);
    } finally {
      running = false;
    }
  }

  const presetItems: Array<{
    id: CompressPreset;
    titleKey: keyof typeof i18n.msg;
    descKey: keyof typeof i18n.msg;
  }> = [
    { id: 'EmailSmallest', titleKey: 'presetEmail', descKey: 'presetEmailDesc' },
    { id: 'Balanced', titleKey: 'presetBalanced', descKey: 'presetBalancedDesc' },
    { id: 'PrintQuality', titleKey: 'presetPrint', descKey: 'presetPrintDesc' },
  ];
</script>

<dialog
  bind:this={dialogEl}
  use:modalDialog={{ open: studio.compressModalOpen, onClose: close }}
  closedby={running ? 'none' : 'any'}
  class="compress-dialog"
  aria-label={i18n.msg.compressTitle}
  oncancel={(e) => {
    e.preventDefault();
    if (!running) close();
  }}
  onclose={() => { if (!running) close(); }}
  onpointerdown={(e) => {
    pressedOutside = isOutside(e);
  }}
  onpointerup={(e) => {
    if (pressedOutside && isOutside(e) && !running) close();
    pressedOutside = false;
  }}
>
  <form onsubmit={handleSubmit}>
    <header class="modal-head">
      <div class="head-title">
        <Minimize2 size={17} />
        <div>
          <h2>{i18n.msg.compressTitle}</h2>
          <p>{i18n.msg.compressSubtitle}</p>
        </div>
      </div>
      <button type="button" class="close-btn" disabled={running} onclick={() => close()} aria-label={i18n.msg.cancel}>
        <X size={16} />
      </button>
    </header>

    <div class="modal-body">
      {#if doc}
        <div class="source-meta">
          <span class="doc-name">{doc.title}</span>
          <span class="doc-size tabular-nums">{doc.fileSizeMb.toFixed(2)} MB</span>
        </div>
      {/if}

      <div class="preset-list">
        {#each presetItems as item (item.id)}
          <label class="preset-card" class:selected={preset === item.id}>
            <input type="radio" name="compressPreset" value={item.id} bind:group={preset} />
            <div class="preset-copy">
              <strong>{i18n.msg[item.titleKey]}</strong>
              <span>{i18n.msg[item.descKey]}</span>
            </div>
          </label>
        {/each}
      </div>

      <label class="toggle-row">
        <input type="checkbox" bind:checked={stripMetadata} />
        <span>{i18n.msg.stripMetadataLabel}</span>
      </label>

      {#if errorMsg}
        <p class="error-banner" role="alert">{errorMsg}</p>
      {/if}

      {#if report}
        <div class="result-card" role="status">
          <div class="result-head">
            <CheckCircle2 size={17} />
            <span class="tabular-nums">
              {report.original_mb.toFixed(2)} MB → {report.compressed_mb.toFixed(2)} MB
            </span>
          </div>
          <p>
            {i18n.msg.compressSuccess
              .replace('{after}', report.compressed_mb.toFixed(2))
              .replace('{pct}', String(Math.round(report.reduction_pct)))}
          </p>
          {#if savedPath && !savedPath.startsWith('preview://')}
            <button
              type="button"
              class="btn-soft"
              onclick={() => {
                if (savedPath) void studio.openOrReloadPath(savedPath, doc?.password);
                close();
              }}
            >
              {i18n.msg.openResultFile}
            </button>
          {/if}
        </div>
      {/if}
    </div>

    <footer class="modal-foot">
      <button type="button" class="btn-outline" disabled={running} onclick={() => close()}>{i18n.msg.cancel}</button>
      <button type="button" class="btn-outline" disabled={running || !doc} onclick={() => void stageInRam()}>
        {i18n.msg.organizeStageInPlace}
      </button>
      <button type="submit" class="btn-primary" disabled={running || !doc}>
        {running ? i18n.msg.compressRunning : i18n.msg.compressRun}
      </button>
    </footer>
  </form>
</dialog>

<style>
  .compress-dialog { width: min(500px, 94vw); }
  .modal-head {
    display: flex; align-items: flex-start; justify-content: space-between; gap: 12px;
    padding: 16px 18px 12px; border-bottom: 1px solid var(--border);
  }
  .head-title { display: flex; align-items: flex-start; gap: 10px; color: var(--accent); }
  .head-title h2 { margin: 0 0 2px 0; font-size: 15px; color: var(--ink); }
  .head-title p { margin: 0; font-size: 12px; color: var(--ink-muted); }
  .close-btn { width: 30px; height: 30px; border: none; border-radius: 6px; background: transparent; color: var(--ink-muted); cursor: pointer; display: inline-flex; align-items: center; justify-content: center; }
  .modal-body { padding: 14px 18px; display: flex; flex-direction: column; gap: 12px; }
  .source-meta { display: flex; justify-content: space-between; align-items: center; padding: 8px 12px; border-radius: 8px; background: var(--bg-desk); font-size: 12.5px; }
  .doc-name { font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .doc-size { color: var(--ink-muted); }
  .preset-list { display: flex; flex-direction: column; gap: 8px; }
  .preset-card { display: flex; align-items: flex-start; gap: 10px; padding: 10px 12px; border-radius: 8px; border: 1px solid var(--border); background: var(--bg-desk); cursor: pointer; }
  .preset-card.selected { border-color: var(--accent); background: var(--accent-soft); }
  .preset-copy { display: flex; flex-direction: column; gap: 2px; }
  .preset-copy strong { font-size: 13px; }
  .preset-copy span { font-size: 12px; color: var(--ink-muted); }
  .toggle-row { display: flex; align-items: center; gap: 8px; font-size: 12.5px; color: var(--ink); cursor: pointer; }
  .error-banner { margin: 0; padding: 8px 10px; border-radius: 8px; background: var(--danger-soft); color: var(--danger); font-size: 12px; }
  .result-card { padding: 12px; border-radius: 8px; border: 1px solid var(--accent); background: var(--accent-soft); display: flex; flex-direction: column; gap: 6px; font-size: 12.5px; }
  .result-head { display: flex; align-items: center; gap: 8px; font-weight: 700; color: var(--accent); }
  .result-card p { margin: 0; color: var(--ink); }
  .modal-foot { display: flex; justify-content: flex-end; gap: 8px; padding: 12px 18px 16px; border-top: 1px solid var(--border); }
  .btn-outline, .btn-primary, .btn-soft { height: 32px; padding: 0 14px; border-radius: 8px; font-size: 12.5px; font-weight: 600; cursor: pointer; }
  .btn-outline { border: 1px solid var(--border-strong); background: transparent; color: var(--ink); }
  .btn-soft { align-self: flex-start; border: 1px solid var(--accent); background: var(--bg-chrome); color: var(--accent); }
  .btn-primary { border: none; background: var(--accent); color: var(--accent-ink); }
  .close-btn:disabled, .btn-outline:disabled, .btn-primary:disabled { opacity: 0.45; cursor: not-allowed; }
</style>
