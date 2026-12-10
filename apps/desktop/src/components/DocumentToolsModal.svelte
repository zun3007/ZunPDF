<script lang="ts">
  import { FileImage, FileSpreadsheet, Hash, KeyRound, Type, X } from 'lucide-svelte';
  import { i18n } from '../i18n/index.svelte';
  import { modalDialog, rovingTabs } from '../lib/a11y';
  import {
    applyPageNumbers,
    applyWatermark,
    imagesToPdf,
    pickImageFilesDialog,
    pickSavePdfDialog,
    protectDocument,
    unlockDocument,
  } from '../lib/ipc_office';
  import { exportOfficeDocument, pickSaveOfficeDialog } from '../lib/ipc_phase3';
  import { studio } from '../lib/store.svelte';
  import type { DocumentToolTab, PageNumberPosition } from '../lib/types';

  let dialogEl = $state<HTMLDialogElement | null>(null);
  let running = $state(false);
  let errorMsg = $state<string | null>(null);
  let pressedOutside = false;

  // Watermark fields
  let wmText = $state(i18n.locale === 'vi' ? 'TÀI LIỆU NỘI BỘ' : 'CONFIDENTIAL');
  let wmOpacity = $state(0.25);
  let wmAngle = $state(38);
  let wmPages = $state('');

  // Page numbering fields
  let numPrefix = $state(i18n.locale === 'vi' ? 'Trang ' : 'Page ');
  let numStart = $state(1);
  let numPad = $state(1);
  let numPos = $state<PageNumberPosition>('BottomCenter');

  // Lock/Unlock fields
  let secMode = $state<'protect' | 'unlock'>('protect');
  let userPw = $state('');
  let ownerPw = $state('');
  let allowPrint = $state(true);
  let allowCopy = $state(true);
  let allowModify = $state(false);
  let unlockPw = $state('');

  // Images to PDF
  let pickedImages = $state<string[]>([]);

  const doc = $derived(studio.activeDoc);

  function resetPasswords(): void {
    userPw = '';
    ownerPw = '';
    unlockPw = '';
  }

  $effect(() => {
    if (!dialogEl) return;
    if (studio.toolsModalOpen && !dialogEl.open) {
      errorMsg = null;
      resetPasswords();
      dialogEl.showModal();
    } else if (!studio.toolsModalOpen && dialogEl.open) {
      resetPasswords();
      dialogEl.close();
    }
  });

  function close(): void {
    resetPasswords();
    studio.toolsModalOpen = false;
  }

  function isOutside(e: PointerEvent): boolean {
    if (!dialogEl) return false;
    const r = dialogEl.getBoundingClientRect();
    return e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
  }

  async function runWatermark(): Promise<void> {
    if (!doc) return;
    const out = await pickSavePdfDialog(`watermarked-${doc.title}`);
    if (!out) return;
    running = true;
    errorMsg = null;
    try {
      await applyWatermark(
        doc.path,
        {
          text: wmText,
          opacity: wmOpacity,
          font_size: 48,
          angle_deg: wmAngle,
          color_rgb: [15, 110, 110],
          page_ranges: wmPages,
        },
        out,
        doc.password,
      );
      if (!out.startsWith('preview://')) await studio.openOrReloadPath(out, doc.password);
      close();
    } catch (err) {
      errorMsg = String(err);
    } finally {
      running = false;
    }
  }

  async function runNumbers(): Promise<void> {
    if (!doc) return;
    const out = await pickSavePdfDialog(`numbered-${doc.title}`);
    if (!out) return;
    running = true;
    errorMsg = null;
    try {
      await applyPageNumbers(
        doc.path,
        {
          prefix: numPrefix,
          start_number: Math.max(1, Math.floor(Number(numStart) || 1)),
          pad_digits: Math.min(8, Math.max(1, Math.floor(Number(numPad) || 1))),
          position: numPos,
          font_size: 10.5,
          page_ranges: '',
        },
        out,
        doc.password,
      );
      if (!out.startsWith('preview://')) await studio.openOrReloadPath(out, doc.password);
      close();
    } catch (err) {
      errorMsg = String(err);
    } finally {
      running = false;
    }
  }

  async function runSecurity(): Promise<void> {
    if (!doc) return;
    const out = await pickSavePdfDialog(
      secMode === 'protect' ? `protected-${doc.title}` : `unlocked-${doc.title}`,
    );
    if (!out) return;
    running = true;
    errorMsg = null;
    try {
      if (secMode === 'protect') {
        await protectDocument(
          doc.path,
          {
            user_password: userPw,
            owner_password: ownerPw,
            allow_print: allowPrint,
            allow_copy: allowCopy,
            allow_modify: allowModify,
          },
          out,
          doc.password,
        );
        if (!out.startsWith('preview://')) {
          await studio.openOrReloadPath(out, userPw || null);
        }
      } else {
        await unlockDocument(doc.path, unlockPw, out);
        if (!out.startsWith('preview://')) await studio.openOrReloadPath(out, null);
      }
      studio.showToast(
        secMode === 'protect' ? i18n.msg.secProtectedSuccess : i18n.msg.secUnlockedSuccess,
      );
      close();
    } catch (err) {
      errorMsg = String(err);
    } finally {
      running = false;
    }
  }

  async function runImagesBuild(): Promise<void> {
    if (pickedImages.length === 0) return;
    const out = await pickSavePdfDialog('images-bundle.pdf');
    if (!out) return;
    running = true;
    errorMsg = null;
    try {
      await imagesToPdf(pickedImages, out);
      if (!out.startsWith('preview://')) await studio.openOrReloadPath(out);
      close();
    } catch (err) {
      errorMsg = String(err);
    } finally {
      running = false;
    }
  }

  const tabs: Array<{ id: DocumentToolTab; labelKey: keyof typeof i18n.msg }> = [
    { id: 'watermark', labelKey: 'toolWatermark' },
    { id: 'numbers', labelKey: 'toolPageNumbers' },
    { id: 'security', labelKey: 'toolSecurity' },
    { id: 'images', labelKey: 'toolImagesToPdf' },
    { id: 'export', labelKey: 'toolExportOffice' },
  ];

  async function runExport(format: 'Docx' | 'Xlsx'): Promise<void> {
    if (!doc) return;
    const base = doc.title.replace(/\.pdf$/i, '');
    const out = await pickSaveOfficeDialog(base, format);
    if (!out) return;
    running = true;
    errorMsg = null;
    try {
      const rep = await exportOfficeDocument(doc.docId, format, out);
      studio.showToast(
        i18n.msg.exportOfficeDone.replace('{count}', String(rep.page_or_sheet_count)),
      );
      close();
    } catch (err) {
      errorMsg = String(err);
    } finally {
      running = false;
    }
  }
</script>

<dialog
  bind:this={dialogEl}
  use:modalDialog={{ open: studio.toolsModalOpen, onClose: close }}
  class="tools-dialog"
  aria-label={i18n.msg.toolsTitle}
  oncancel={(e) => {
    e.preventDefault();
    close();
  }}
  onpointerdown={(e) => {
    pressedOutside = isOutside(e);
  }}
  onpointerup={(e) => {
    if (pressedOutside && isOutside(e)) close();
    pressedOutside = false;
  }}
>
  <header class="modal-head">
    <h2>{i18n.msg.toolsTitle}</h2>
    <button type="button" class="close-btn" onclick={() => close()} aria-label={i18n.msg.cancel}>
      <X size={16} />
    </button>
  </header>

  <div class="tab-bar" role="tablist" use:rovingTabs>
    {#each tabs as tab (tab.id)}
      <button
        type="button"
        role="tab"
        tabindex={studio.toolsModalTab === tab.id ? 0 : -1}
        class="tab-btn"
        class:selected={studio.toolsModalTab === tab.id}
        aria-selected={studio.toolsModalTab === tab.id}
        onclick={() => (studio.toolsModalTab = tab.id)}
      >
        {#if tab.id === 'watermark'}<Type size={14} />{:else if tab.id === 'numbers'}<Hash size={14} />{:else if tab.id === 'security'}<KeyRound size={14} />{:else if tab.id === 'export'}<FileSpreadsheet size={14} />{:else}<FileImage size={14} />{/if}
        <span>{i18n.msg[tab.labelKey]}</span>
      </button>
    {/each}
  </div>

  <div class="modal-body">
    {#if studio.toolsModalTab === 'watermark'}
      <label class="field">
        <span>{i18n.msg.wmTextLabel}</span>
        <input type="text" bind:value={wmText} />
      </label>
      <div class="field-row">
        <label class="field">
          <span>{i18n.msg.wmOpacityLabel}: {Math.round(wmOpacity * 100)}%</span>
          <input type="range" min="0.08" max="0.8" step="0.05" bind:value={wmOpacity} />
        </label>
        <label class="field">
          <span>{i18n.msg.wmAngleLabel}: {wmAngle}°</span>
          <input type="range" min="-60" max="60" step="5" bind:value={wmAngle} />
        </label>
      </div>
      <label class="field">
        <span>{i18n.msg.wmPagesLabel}</span>
        <input type="text" bind:value={wmPages} placeholder="1-3, 5" />
      </label>
      <button type="button" class="btn-primary" disabled={running || !doc || !wmText.trim()} onclick={() => runWatermark()}>
        {i18n.msg.wmApply}
      </button>
    {:else if studio.toolsModalTab === 'numbers'}
      <label class="field">
        <span>{i18n.msg.numPrefixLabel}</span>
        <input type="text" bind:value={numPrefix} />
      </label>
      <div class="field-row">
        <label class="field">
          <span>{i18n.msg.numStartLabel}</span>
          <input type="number" min="1" bind:value={numStart} />
        </label>
        <label class="field">
          <span>{i18n.msg.numPadLabel}</span>
          <input type="number" min="1" max="6" bind:value={numPad} />
        </label>
      </div>
      <label class="field">
        <span>{i18n.msg.numPosLabel}</span>
        <select bind:value={numPos}>
          <option value="BottomCenter">{i18n.msg.numPosBottomCenter}</option>
          <option value="BottomRight">{i18n.msg.numPosBottomRight}</option>
          <option value="TopRight">{i18n.msg.numPosTopRight}</option>
        </select>
      </label>
      <button type="button" class="btn-primary" disabled={running || !doc} onclick={() => runNumbers()}>
        {i18n.msg.numApply}
      </button>
    {:else if studio.toolsModalTab === 'security'}
      <div class="seg-row">
        <button type="button" class="seg-btn" class:selected={secMode === 'protect'} aria-pressed={secMode === 'protect'} onclick={() => (secMode = 'protect')}>
          {i18n.msg.secModeProtect}
        </button>
        <button type="button" class="seg-btn" class:selected={secMode === 'unlock'} aria-pressed={secMode === 'unlock'} onclick={() => (secMode = 'unlock')}>
          {i18n.msg.secModeUnlock}
        </button>
      </div>
      {#if secMode === 'protect'}
        <label class="field">
          <span>{i18n.msg.secUserPw}</span>
          <input type="password" bind:value={userPw} />
        </label>
        <label class="field">
          <span>{i18n.msg.secOwnerPw}</span>
          <input type="password" bind:value={ownerPw} />
        </label>
        <label class="check-row"><input type="checkbox" bind:checked={allowPrint} /><span>{i18n.msg.secAllowPrint}</span></label>
        <label class="check-row"><input type="checkbox" bind:checked={allowCopy} /><span>{i18n.msg.secAllowCopy}</span></label>
        <label class="check-row"><input type="checkbox" bind:checked={allowModify} /><span>{i18n.msg.secAllowModify}</span></label>
        <button type="button" class="btn-primary" disabled={running || !doc || (!userPw && !ownerPw)} onclick={() => runSecurity()}>
          {i18n.msg.secApplyProtect}
        </button>
      {:else}
        <label class="field">
          <span>{i18n.msg.secUnlockPw}</span>
          <input type="password" bind:value={unlockPw} />
        </label>
        <button type="button" class="btn-primary" disabled={running || !doc || !unlockPw} onclick={() => runSecurity()}>
          {i18n.msg.secApplyUnlock}
        </button>
      {/if}
    {:else if studio.toolsModalTab === 'images'}
      <button
        type="button"
        class="btn-outline"
        onclick={async () => (pickedImages = await pickImageFilesDialog(true))}
      >
        {i18n.msg.imgPickBtn}
      </button>
      {#if pickedImages.length === 0}
        <p class="muted">{i18n.msg.imgEmpty}</p>
      {:else}
        <ul class="img-list">
          {#each pickedImages as path}
            <li>{path.split(/[/\\]/).pop()}</li>
          {/each}
        </ul>
      {/if}
      <button type="button" class="btn-primary" disabled={running || pickedImages.length === 0} onclick={() => runImagesBuild()}>
        {i18n.msg.imgBuildPdf}
      </button>
    {:else}
      <p class="muted">{i18n.msg.exportOfficeDesc}</p>
      <div class="seg-row">
        <button type="button" class="btn-primary" disabled={running || !doc} onclick={() => runExport('Docx')}>
          {i18n.msg.exportDocxBtn}
        </button>
        <button type="button" class="btn-outline" disabled={running || !doc} onclick={() => runExport('Xlsx')}>
          {i18n.msg.exportXlsxBtn}
        </button>
      </div>
    {/if}

    {#if errorMsg}
      <p class="error-banner" role="alert">{errorMsg}</p>
    {/if}
  </div>
</dialog>

<style>
  .tools-dialog { width: min(660px, 94vw); }
  .modal-head { display: flex; justify-content: space-between; align-items: center; padding: 14px 18px 10px; border-bottom: 1px solid var(--border); }
  .modal-head h2 { margin: 0; font-size: 15px; }
  .close-btn { width: 30px; height: 30px; border: none; border-radius: 6px; background: transparent; color: var(--ink-muted); cursor: pointer; display: inline-flex; align-items: center; justify-content: center; }
  .tab-bar { display: flex; flex-wrap: wrap; gap: 8px; padding: 10px 18px; border-bottom: 1px solid var(--border); background: var(--bg-desk); }
  .tab-btn { height: 30px; padding: 0 10px; border-radius: 7px; border: 1px solid var(--border); background: var(--bg-chrome); color: var(--ink-muted); font-size: 12px; font-weight: 600; display: inline-flex; align-items: center; gap: 6px; cursor: pointer; }
  .tab-btn.selected { border-color: var(--accent); background: var(--accent-soft); color: var(--accent); }
  .modal-body { padding: 16px 18px; display: flex; flex-direction: column; gap: 12px; max-height: 70vh; overflow-y: auto; }
  .field { display: flex; flex-direction: column; gap: 4px; font-size: 12px; color: var(--ink-muted); }
  .field input[type="text"], .field input[type="number"], .field input[type="password"], .field select { height: 32px; padding: 0 10px; border-radius: 7px; border: 1px solid var(--border-control); background: var(--bg-desk); color: var(--ink); font-size: 12.5px; }
  .field-row { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; }
  .seg-row { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; }
  .seg-btn { height: 30px; border-radius: 7px; border: 1px solid var(--border-control); background: var(--bg-desk); color: var(--ink-muted); font-size: 12px; font-weight: 600; cursor: pointer; }
  .seg-btn.selected { border-color: var(--accent); background: var(--accent-soft); color: var(--accent); }
  .check-row { display: flex; align-items: center; gap: 8px; font-size: 12.5px; cursor: pointer; }
  .btn-outline, .btn-primary { height: 34px; padding: 0 14px; border-radius: 8px; font-size: 12.5px; font-weight: 600; cursor: pointer; }
  .btn-outline { border: 1px solid var(--border-control); background: var(--bg-desk); color: var(--ink); }
  .btn-primary { border: none; background: var(--accent); color: var(--accent-ink); margin-top: 4px; }
  .seg-row .btn-primary { margin-top: 0; }
  .btn-primary:disabled { opacity: 0.45; cursor: not-allowed; }
  .muted { margin: 0; font-size: 12px; color: var(--ink-muted); }
  .img-list { margin: 0; padding-left: 18px; font-size: 12px; }
  .error-banner { margin: 0; padding: 8px 10px; border-radius: 8px; background: var(--danger-soft); color: var(--danger); font-size: 12px; }
</style>
