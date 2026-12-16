<script lang="ts">
  import { AlertTriangle, X } from 'lucide-svelte';
  import { i18n } from '../i18n/index.svelte';
  import { modalDialog } from '../lib/a11y';
  import { closeMainWindow } from '../lib/ipc';
  import { studio } from '../lib/store.svelte';

  let dialogEl = $state<HTMLDialogElement | null>(null);
  let busy = $state(false);
  let pressedOutside = false;

  const prompt = $derived(studio.unsavedPrompt);
  const targetTab = $derived(prompt ? (studio.tabs.find((t) => t.tabId === prompt.tabId) ?? null) : null);

  $effect(() => {
    if (!dialogEl) return;
    if (prompt && !dialogEl.open) {
      busy = false;
      dialogEl.showModal();
    } else if (!prompt && dialogEl.open) {
      dialogEl.close();
    }
  });

  function close(): void {
    if (!busy) studio.dismissUnsavedPrompt();
  }

  function isOutside(e: PointerEvent): boolean {
    if (!dialogEl) return false;
    const r = dialogEl.getBoundingClientRect();
    return e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
  }

  async function handleSaveAndClose(): Promise<void> {
    if (!prompt || busy) return;
    const tabId = prompt.tabId;
    const shouldCloseWin = Boolean(prompt.closeWindowAfter);
    const shouldQuitApp = Boolean(prompt.quitAppAfter);
    busy = true;
    try {
      await studio.setActiveTab(tabId);
      const ok = await studio.saveActiveDoc();
      if (ok) {
        await studio.closeTab(tabId, true);
        if (shouldQuitApp) await studio.handleTrayRequestQuit();
        else if (shouldCloseWin) await closeMainWindow();
      }
    } finally {
      busy = false;
    }
  }

  async function handleDiscardClose(): Promise<void> {
    if (!prompt || busy) return;
    const tabId = prompt.tabId;
    const shouldCloseWin = Boolean(prompt.closeWindowAfter);
    const shouldQuitApp = Boolean(prompt.quitAppAfter);
    busy = true;
    try {
      await studio.closeTab(tabId, true);
      if (shouldQuitApp) await studio.handleTrayRequestQuit();
      else if (shouldCloseWin) await closeMainWindow();
    } finally {
      busy = false;
    }
  }

  async function finishCloseAfterSave(tabId: string, shouldCloseWin: boolean, shouldQuitApp: boolean): Promise<void> {
    await studio.closeTab(tabId, true);
    if (shouldQuitApp) await studio.handleTrayRequestQuit();
    else if (shouldCloseWin) await closeMainWindow();
  }

  async function handleSaveSignedCopy(): Promise<void> {
    if (!prompt || busy) return;
    const { tabId, closeWindowAfter, quitAppAfter } = prompt;
    busy = true;
    try {
      await studio.setActiveTab(tabId);
      const ok = await studio.saveActiveDocAs();
      if (ok && (closeWindowAfter || quitAppAfter)) {
        await finishCloseAfterSave(tabId, Boolean(closeWindowAfter), Boolean(quitAppAfter));
      }
    } finally {
      busy = false;
    }
  }

  async function handleOverwriteSigned(): Promise<void> {
    if (!prompt || busy) return;
    const { tabId, closeWindowAfter, quitAppAfter } = prompt;
    busy = true;
    try {
      await studio.setActiveTab(tabId);
      const ok = await studio.saveActiveDoc(true);
      if (ok && (closeWindowAfter || quitAppAfter)) {
        await finishCloseAfterSave(tabId, Boolean(closeWindowAfter), Boolean(quitAppAfter));
      }
    } finally {
      busy = false;
    }
  }
</script>

<dialog
  bind:this={dialogEl}
  use:modalDialog={{ open: Boolean(prompt), onClose: close }}
  closedby="any"
  aria-labelledby="unsaved-modal-title"
  class="unsaved-dialog"
  oncancel={(e) => {
    e.preventDefault();
    close();
  }}
  onclose={close}
  onpointerdown={(e) => (pressedOutside = isOutside(e))}
  onpointerup={(e) => {
    const outside = pressedOutside && isOutside(e);
    pressedOutside = false;
    if (outside) close();
  }}
>
  {#if prompt}
    <header class="modal-head">
      <div class="head-title">
        <AlertTriangle size={16} />
        <h2 id="unsaved-modal-title" class="modal-title">
          {prompt.mode === 'close-tab' ? i18n.msg.unsavedCloseTitle : i18n.msg.signedSaveTitle}
        </h2>
      </div>
      <button type="button" class="close-btn" disabled={busy} onclick={close} aria-label={i18n.msg.cancel}>
        <X size={15} />
      </button>
    </header>

    <div class="modal-body">
      <p class="desc-text">
        {prompt.mode === 'close-tab'
          ? i18n.msg.unsavedCloseDesc.replace('{name}', targetTab?.title ?? '')
          : i18n.msg.signedSaveDesc}
      </p>
    </div>

    <footer class="modal-foot">
      <button type="button" class="btn-outline" disabled={busy} onclick={close}>
        {i18n.msg.cancel}
      </button>
      {#if prompt.mode === 'close-tab'}
        <button type="button" class="btn-danger" disabled={busy} onclick={() => void handleDiscardClose()}>
          {i18n.msg.unsavedDiscard}
        </button>
        <button type="button" class="btn-primary" disabled={busy} onclick={() => void handleSaveAndClose()}>
          {i18n.msg.unsavedSave}
        </button>
      {:else}
        <button type="button" class="btn-danger" disabled={busy} onclick={() => void handleOverwriteSigned()}>
          {i18n.msg.signedOverwriteBtn}
        </button>
        <button type="button" class="btn-primary" disabled={busy} onclick={() => void handleSaveSignedCopy()}>
          {i18n.msg.signedSaveCopyBtn}
        </button>
      {/if}
    </footer>
  {/if}
</dialog>

<style>
  .unsaved-dialog { width: min(440px, 92vw); }
  .modal-head {
    display: flex; align-items: center; justify-content: space-between; gap: 10px;
    padding: 14px 18px; border-bottom: 1px solid var(--border);
  }
  .head-title { display: flex; align-items: center; gap: 8px; color: var(--warn-ink); }
  .modal-title { margin: 0; font-size: 14px; font-weight: 600; color: var(--ink); }
  .close-btn {
    width: 28px; height: 28px; border: none; border-radius: 6px; background: transparent;
    color: var(--ink-muted); cursor: pointer; display: inline-flex; align-items: center; justify-content: center;
  }
  .modal-body { padding: 16px 18px; }
  .desc-text { margin: 0; font-size: 13px; color: var(--ink); line-height: 1.5; }
  .modal-foot { display: flex; justify-content: flex-end; flex-wrap: wrap; gap: 8px; padding: 12px 18px; border-top: 1px solid var(--border); }
  .btn-outline, .btn-danger, .btn-primary {
    height: 32px; padding: 0 12px; border-radius: 7px; font-size: 12.5px; font-weight: 600; cursor: pointer;
  }
  .btn-outline { border: 1px solid var(--border-control); background: transparent; color: var(--ink); }
  .btn-danger { border: 1px solid var(--danger); background: var(--danger-soft); color: var(--danger); }
  .btn-primary { border: none; background: var(--accent); color: var(--accent-ink); }
  button:disabled { opacity: 0.45; cursor: not-allowed; }
</style>
