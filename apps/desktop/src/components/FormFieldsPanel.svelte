<script lang="ts">
  import { CheckSquare, RefreshCw, Save } from 'lucide-svelte';
  import { i18n } from '../i18n/index.svelte';
  import { fillFormFields, listFormFields, pickSavePdfDialog } from '../lib/ipc_office';
  import { studio } from '../lib/store.svelte';
  import type { FormFieldInfo, FormFieldUpdate } from '../lib/types';

  interface EditableField extends FormFieldInfo {
    draftValue: string;
    draftChecked: boolean;
  }

  let fields = $state<EditableField[]>([]);
  let loading = $state(false);
  let saving = $state(false);
  let flattenOnSave = $state(false);
  let loadedKey = '';

  const doc = $derived(studio.activeDoc);

  async function refreshFields(path: string, password: string | null): Promise<void> {
    loading = true;
    try {
      const list = await listFormFields(path, password);
      fields = list.map((f) => ({
        ...f,
        draftValue: f.value,
        draftChecked: f.checked,
      }));
    } catch (err) {
      fields = [];
      studio.showToast(String(err));
    } finally {
      loading = false;
    }
  }

  $effect(() => {
    if (!doc) {
      fields = [];
      loadedKey = '';
      return;
    }
    const key = `${doc.path}:${doc.versionBump}`;
    if (key !== loadedKey) {
      loadedKey = key;
      void refreshFields(doc.path, doc.password);
    }
  });

  async function applyFormSave(): Promise<void> {
    if (!doc || fields.length === 0) return;
    const base = doc.title.replace(/\.pdf$/i, '');
    const outPath = await pickSavePdfDialog(`${base}_DaDien.pdf`);
    if (!outPath) return;
    saving = true;
    try {
      const updates: FormFieldUpdate[] = fields
        .filter((f) => !f.read_only)
        .map((f) => ({
          name: f.name,
          value: f.draftValue,
          checked: f.draftChecked,
        }));
      const rep = await fillFormFields(doc.path, updates, flattenOnSave, outPath, doc.password);
      studio.showToast(i18n.msg.formSavedToast.replace('{count}', String(rep.fields_updated)));
      if (!outPath.startsWith('preview://')) {
        await studio.openOrReloadPath(outPath, doc.password);
      }
    } catch (err) {
      studio.showToast(String(err));
    } finally {
      saving = false;
    }
  }
</script>

<div class="forms-wrap">
  <div class="forms-head">
    <strong>{i18n.msg.signTabForms}</strong>
    <button
      type="button"
      class="mini-btn"
      disabled={loading || !doc}
      onclick={() => doc && void refreshFields(doc.path, doc.password)}
      aria-label={i18n.msg.signTabForms}
    >
      <RefreshCw size={12} />
    </button>
  </div>

  {#if loading}
    <p class="status-msg">{i18n.msg.formLoading}</p>
  {:else if fields.length === 0}
    <p class="status-msg">{i18n.msg.formEmpty}</p>
  {:else}
    <div class="fields-list">
      {#each fields as field (`${field.page_index}:${field.name}:${field.rect[0]}`)}
        <div class="field-card">
          <div class="field-top">
            <button
              type="button"
              class="field-jump"
              onclick={() => studio.jumpToPage(field.page_index)}
            >
              <span class="name">{field.name}</span>
              <span class="pg tabular-nums">p.{field.page_index + 1}</span>
            </button>
            {#if field.read_only}
              <span class="ro-tag">{i18n.msg.formReadOnlyTag}</span>
            {/if}
          </div>

          {#if field.kind === 'Checkbox' || field.kind === 'Radio'}
            <label class="check-row">
              <input
                type="checkbox"
                disabled={field.read_only}
                bind:checked={field.draftChecked}
              />
              <CheckSquare size={13} />
              <span>{field.draftChecked ? (field.value || i18n.msg.formCheckedLabel) : i18n.msg.formUncheckedLabel}</span>
            </label>
          {:else if field.options.length > 0}
            <select
              class="field-input"
              aria-label={field.name}
              disabled={field.read_only}
              bind:value={field.draftValue}
            >
              {#each field.options as opt (opt)}
                <option value={opt}>{opt}</option>
              {/each}
            </select>
          {:else}
            <input
              type="text"
              class="field-input"
              aria-label={field.name}
              disabled={field.read_only}
              bind:value={field.draftValue}
            />
          {/if}
        </div>
      {/each}
    </div>

    <label class="flatten-row">
      <input type="checkbox" bind:checked={flattenOnSave} />
      <span>{i18n.msg.formFlattenCheck}</span>
    </label>

    <button
      type="button"
      class="btn-save-form"
      disabled={saving}
      onclick={() => applyFormSave()}
    >
      <Save size={14} />
      <span>{saving ? i18n.msg.formSaving : i18n.msg.formApplyBtn}</span>
    </button>
  {/if}
</div>

<style>
  .forms-wrap { display: flex; flex-direction: column; gap: 10px; }
  .forms-head { display: flex; align-items: center; justify-content: space-between; font-size: 12.5px; }
  .mini-btn {
    min-width: 28px; min-height: 28px; padding: 0 8px; border: 1px solid var(--border-control);
    border-radius: 6px; background: var(--bg-desk); color: var(--ink); cursor: pointer;
    display: inline-flex; align-items: center; justify-content: center;
  }
  .status-msg { margin: 4px 0; padding: 10px; border: 1px dashed var(--border-strong); border-radius: 8px; color: var(--ink-muted); font-size: 12px; }
  .fields-list { display: flex; flex-direction: column; gap: 8px; max-height: 50vh; overflow-y: auto; padding-right: 2px; }
  .field-card { padding: 8px; border: 1px solid var(--border); border-radius: 8px; background: var(--bg-desk); display: flex; flex-direction: column; gap: 6px; }
  .field-top { display: flex; align-items: center; justify-content: space-between; gap: 6px; }
  .field-jump {
    flex: 1; min-width: 0; border: none; background: transparent; padding: 2px 0; color: var(--ink);
    display: flex; align-items: center; justify-content: space-between; gap: 6px; cursor: pointer; text-align: left;
    font-size: 11.5px; font-weight: 600;
  }
  .field-jump .name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .field-jump .pg { color: var(--accent); font-size: 11px; flex-shrink: 0; }
  .ro-tag { font-size: 10.5px; padding: 1px 6px; border-radius: 999px; background: var(--bg-chrome-subtle); color: var(--ink-muted); }
  .check-row { display: flex; align-items: center; gap: 6px; font-size: 12px; cursor: pointer; }
  .field-input { width: 100%; height: 30px; padding: 0 8px; border: 1px solid var(--border-control); border-radius: 6px; background: var(--bg-chrome); color: var(--ink); font-size: 12px; }
  .flatten-row { display: flex; align-items: flex-start; gap: 8px; font-size: 11.5px; color: var(--ink-muted); cursor: pointer; }
  .btn-save-form {
    min-height: 34px; border: none; border-radius: 8px; background: var(--accent);
    color: var(--accent-ink); font-size: 12.5px; font-weight: 600; display: inline-flex;
    align-items: center; justify-content: center; gap: 6px; cursor: pointer;
  }
  .btn-save-form:disabled { opacity: 0.45; cursor: not-allowed; }
</style>
