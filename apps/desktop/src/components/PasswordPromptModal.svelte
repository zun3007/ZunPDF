<script lang="ts">
  import { KeyRound, X } from 'lucide-svelte';
  import { i18n } from '../i18n/index.svelte';
  import { modalDialog } from '../lib/a11y';
  import { studio } from '../lib/store.svelte';

  let dialogEl = $state<HTMLDialogElement | null>(null);
  let pwInputEl = $state<HTMLInputElement | null>(null);
  let pw = $state('');
  let busy = $state(false);
  let pressedOutside = false;

  const prompt = $derived(studio.passwordPrompt);
  const fileName = $derived(prompt?.path.split(/[/\\]/).pop() ?? 'PDF');

  $effect(() => {
    if (!dialogEl) return;
    if (prompt && !dialogEl.open) {
      pw = '';
      dialogEl.showModal();
      pwInputEl?.focus();
    } else if (!prompt && dialogEl.open) {
      pw = '';
      dialogEl.close();
    }
  });

  function close(): void {
    if (busy) return;
    pw = '';
    studio.dismissPasswordPrompt();
  }

  function isOutside(e: PointerEvent): boolean {
    if (!dialogEl) return false;
    const r = dialogEl.getBoundingClientRect();
    return e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
  }

  async function handleSubmit(e: SubmitEvent): Promise<void> {
    e.preventDefault();
    if (!prompt || busy) return;
    busy = true;
    try {
      await studio.submitPasswordPrompt(pw);
      pw = '';
    } finally {
      busy = false;
    }
  }
</script>

<dialog
  bind:this={dialogEl}
  use:modalDialog={{ open: Boolean(prompt), onClose: close }}
  closedby={busy ? 'none' : 'any'}
  class="pw-dialog"
  aria-label={i18n.msg.passwordDialogTitle}
  oncancel={(e) => {
    e.preventDefault();
    if (!busy) close();
  }}
  onclose={() => { if (!busy) close(); }}
  onpointerdown={(e) => {
    pressedOutside = isOutside(e);
  }}
  onpointerup={(e) => {
    if (pressedOutside && isOutside(e) && !busy) close();
    pressedOutside = false;
  }}
>
  <form onsubmit={handleSubmit}>
    <header class="modal-head">
      <div class="head-title">
        <KeyRound size={17} />
        <div>
          <h2>{i18n.msg.passwordDialogTitle}</h2>
          <p>{i18n.msg.passwordDialogHint.replace('{name}', fileName)}</p>
        </div>
      </div>
      <button type="button" class="close-btn" disabled={busy} onclick={() => close()} aria-label={i18n.msg.cancel}>
        <X size={16} />
      </button>
    </header>

    <div class="modal-body">
      <label class="pw-field">
        <span>{i18n.msg.passwordDialogPlaceholder}</span>
        <input
          bind:this={pwInputEl}
          type="password"
          bind:value={pw}
          disabled={busy}
          placeholder={i18n.msg.passwordDialogPlaceholder}
          autocomplete="current-password"
        />
      </label>

      {#if prompt?.error}
        <p class="error-banner" role="alert">{prompt.error}</p>
      {/if}
    </div>

    <footer class="modal-foot">
      <button type="button" class="btn-outline" disabled={busy} onclick={() => close()}>{i18n.msg.cancel}</button>
      <button type="submit" class="btn-primary" disabled={busy || !pw}>
        {i18n.msg.passwordUnlockOpen}
      </button>
    </footer>
  </form>
</dialog>

<style>
  .pw-dialog { width: min(440px, 92vw); }
  .modal-head { display: flex; align-items: flex-start; justify-content: space-between; gap: 12px; padding: 16px 18px 12px; border-bottom: 1px solid var(--border); }
  .head-title { display: flex; align-items: flex-start; gap: 10px; color: var(--accent); min-width: 0; }
  .head-title h2 { margin: 0 0 2px 0; font-size: 15px; color: var(--ink); }
  .head-title p { margin: 0; font-size: 12px; color: var(--ink-muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .close-btn { width: 30px; height: 30px; border: none; border-radius: 6px; background: transparent; color: var(--ink-muted); cursor: pointer; display: inline-flex; align-items: center; justify-content: center; flex-shrink: 0; }
  .modal-body { padding: 16px 18px; display: flex; flex-direction: column; gap: 12px; }
  .pw-field { display: flex; flex-direction: column; gap: 6px; font-size: 12.5px; font-weight: 600; color: var(--ink); }
  .pw-field input { height: 36px; padding: 0 10px; border-radius: 8px; border: 1px solid var(--border-control); background: var(--bg-desk); color: var(--ink); font-size: 13px; }
  .error-banner { margin: 0; padding: 8px 10px; border-radius: 8px; background: var(--danger-soft); color: var(--danger); font-size: 12px; }
  .modal-foot { display: flex; justify-content: flex-end; gap: 8px; padding: 12px 18px 16px; border-top: 1px solid var(--border); }
  .btn-outline, .btn-primary { height: 32px; padding: 0 14px; border-radius: 8px; font-size: 12.5px; font-weight: 600; cursor: pointer; }
  .btn-outline { border: 1px solid var(--border-control); background: transparent; color: var(--ink); }
  .btn-primary { border: none; background: var(--accent); color: var(--accent-ink); }
  .pw-field input:disabled, .close-btn:disabled, .btn-outline:disabled, .btn-primary:disabled { opacity: 0.45; cursor: not-allowed; }
</style>
