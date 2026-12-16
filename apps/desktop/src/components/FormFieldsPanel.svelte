<script lang="ts">
  import { Check, CheckSquare, RefreshCw, Save } from 'lucide-svelte';
  import { i18n } from '../i18n/index.svelte';
  import { exportStagedForms } from '../lib/ipc_edit';
  import { fillFormFields, pickSavePdfDialog } from '../lib/ipc_office';
  import { studio } from '../lib/store.svelte';
  import type { FormFieldInfo, FormFieldUpdate } from '../lib/types';

  interface RadioOptionItem {
    key: string;
    value: string;
    label: string;
    page_index: number;
    read_only: boolean;
  }

  type FormEntry =
    | { kind: 'single'; key: string; field: FormFieldInfo }
    | {
        kind: 'radio';
        key: string;
        groupName: string;
        name: string;
        page_index: number;
        read_only: boolean;
        options: RadioOptionItem[];
      };

  let entries = $state<FormEntry[]>([]);
  let loading = $state(false);
  let saving = $state(false);
  let flattenOnSave = $state(false);
  let loadedKey = '';
  let refreshSeq = 0;

  const doc = $derived(studio.activeDoc);

  function buildFormEntries(list: FormFieldInfo[]): FormEntry[] {
    const out: FormEntry[] = [];
    const radios = new Map<string, Extract<FormEntry, { kind: 'radio' }>>();
    for (const f of list) {
      if (f.kind === 'Radio') {
        let group = radios.get(f.name);
        if (!group) {
          group = {
            kind: 'radio',
            key: `radio:${f.page_index}:${f.name}:${out.length}`,
            groupName: `form-radio-${out.length}`,
            name: f.name,
            page_index: f.page_index,
            read_only: f.read_only,
            options: [],
          };
          radios.set(f.name, group);
          out.push(group);
        }
        const idx = group.options.length;
        const optKey = `${idx}:${f.page_index}:${f.rect[0]}:${f.rect[1]}`;
        const label = f.value.trim() || `#${idx + 1}`;
        group.options.push({ key: optKey, value: f.value, label, page_index: f.page_index, read_only: f.read_only });
        group.read_only = group.read_only && f.read_only;
      } else {
        out.push({
          kind: 'single',
          key: `single:${f.page_index}:${f.name}:${f.rect[0]}:${out.length}`,
          field: f,
        });
      }
    }
    return out;
  }

  async function refreshFields(tabId: string, docId: number): Promise<void> {
    const seq = ++refreshSeq;
    loading = true;
    try {
      const list = await studio.loadDocFormFields(docId, doc?.versionBump ?? 0);
      if (seq !== refreshSeq || doc?.tabId !== tabId || doc?.docId !== docId) return;
      studio.ensureFormDrafts(tabId, list);
      entries = buildFormEntries(list);
    } catch (err) {
      if (seq !== refreshSeq || doc?.tabId !== tabId || doc?.docId !== docId) return;
      entries = [];
      studio.showToast(String(err));
    } finally {
      if (seq === refreshSeq) loading = false;
    }
  }

  $effect(() => {
    if (!doc) {
      entries = [];
      loadedKey = '';
      return;
    }
    const key = `${doc.tabId}:${doc.docId}:${doc.versionBump}`;
    if (key !== loadedKey) {
      loadedKey = key;
      void refreshFields(doc.tabId, doc.docId);
    }
  });

  function fieldDraft(name: string, fallbackValue: string, fallbackChecked: boolean) {
    if (!doc) return { value: fallbackValue, checked: fallbackChecked };
    return studio.formDraftsByTab[doc.tabId]?.[name] ?? { value: fallbackValue, checked: fallbackChecked };
  }

  function collectUpdates(): FormFieldUpdate[] {
    if (!doc) return [];
    const updates: FormFieldUpdate[] = [];
    for (const entry of entries) {
      if (entry.kind === 'radio') {
        if (entry.read_only) continue;
        const d = fieldDraft(entry.name, '', false);
        const picked = entry.options.find((o) => o.value === d.value);
        updates.push(
          picked
            ? { name: entry.name, value: picked.value, checked: true }
            : { name: entry.name, value: d.value || 'Off', checked: d.checked },
        );
      } else if (!entry.field.read_only) {
        const d = fieldDraft(entry.field.name, entry.field.value, entry.field.checked);
        updates.push({ name: entry.field.name, value: d.value, checked: d.checked });
      }
    }
    return updates;
  }

  async function stageFormDraft(): Promise<void> {
    if (!doc || entries.length === 0 || saving) return;
    const updates = collectUpdates();
    if (updates.length === 0) return;
    saving = true;
    try {
      if (await studio.stageTabForms(updates, flattenOnSave)) {
        studio.showToast(i18n.msg.formSavedToast.replace('{count}', String(updates.length)));
      }
    } finally {
      saving = false;
    }
  }

  async function applyFormSave(): Promise<void> {
    if (!doc || entries.length === 0) return;
    const base = doc.title.replace(/\.pdf$/i, '');
    const outPath = await pickSavePdfDialog(`${base}_DaDien.pdf`);
    if (!outPath) return;
    saving = true;
    try {
      const updates = collectUpdates();
      const rep =
        doc.docId > 0
          ? await exportStagedForms(doc.docId, updates, flattenOnSave, outPath)
          : await fillFormFields(doc.path, updates, flattenOnSave, outPath, doc.password);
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
      onclick={() => doc && void refreshFields(doc.tabId, doc.docId)}
      aria-label={i18n.msg.signTabForms}
    >
      <RefreshCw size={12} />
    </button>
  </div>

  {#if loading}
    <p class="status-msg">{i18n.msg.formLoading}</p>
  {:else if entries.length === 0}
    <p class="status-msg">{i18n.msg.formEmpty}</p>
  {:else if doc}
    <div class="fields-list">
      {#each entries as entry (entry.key)}
        {#if entry.kind === 'radio'}
          {@const draft = fieldDraft(entry.name, '', false)}
          <div class="field-card">
            <div class="field-top">
              <button type="button" class="field-jump" onclick={() => studio.jumpToPage(entry.page_index)}>
                <span class="name">{entry.name}</span>
                <span class="pg tabular-nums">{i18n.msg.pageLabel} {entry.page_index + 1}</span>
              </button>
              {#if entry.read_only}<span class="ro-tag">{i18n.msg.formReadOnlyTag}</span>{/if}
            </div>
            <div class="radio-group" role="radiogroup" aria-label={entry.name}>
              {#each entry.options as opt (opt.key)}
                <label class="radio-row">
                  <input
                    type="radio"
                    name={entry.groupName}
                    value={opt.value}
                    checked={draft.checked && draft.value === opt.value}
                    disabled={opt.read_only}
                    onchange={() => studio.setFormFieldDraft(doc.tabId, entry.name, opt.value, true)}
                  />
                  <span>{opt.label}</span>
                </label>
              {/each}
            </div>
          </div>
        {:else}
          {@const field = entry.field}
          {@const draft = fieldDraft(field.name, field.value, field.checked)}
          <div class="field-card">
            <div class="field-top">
              <button type="button" class="field-jump" onclick={() => studio.jumpToPage(field.page_index)}>
                <span class="name">{field.name}</span>
                <span class="pg tabular-nums">{i18n.msg.pageLabel} {field.page_index + 1}</span>
              </button>
              {#if field.read_only}<span class="ro-tag">{i18n.msg.formReadOnlyTag}</span>{/if}
            </div>

            {#if field.kind === 'Checkbox'}
              <label class="check-row">
                <input
                  type="checkbox"
                  disabled={field.read_only}
                  checked={draft.checked}
                  onchange={(e) => {
                    const checked = (e.currentTarget as HTMLInputElement).checked;
                    studio.setFormFieldDraft(doc.tabId, field.name, checked ? 'Yes' : 'Off', checked);
                  }}
                />
                <CheckSquare size={13} />
                <span>{draft.checked ? (field.value || i18n.msg.formCheckedLabel) : i18n.msg.formUncheckedLabel}</span>
              </label>
            {:else if field.options.length > 0}
              <select
                class="field-input"
                aria-label={field.name}
                disabled={field.read_only}
                value={draft.value}
                onchange={(e) => studio.setFormFieldDraft(doc.tabId, field.name, (e.currentTarget as HTMLSelectElement).value, false)}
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
                value={draft.value}
                oninput={(e) => studio.setFormFieldDraft(doc.tabId, field.name, (e.currentTarget as HTMLInputElement).value, false)}
              />
            {/if}
          </div>
        {/if}
      {/each}
    </div>

    <label class="flatten-row">
      <input type="checkbox" bind:checked={flattenOnSave} />
      <span>{i18n.msg.formFlattenCheck}</span>
    </label>

    <button type="button" class="btn-stage-form" disabled={saving} onclick={() => void stageFormDraft()}>
      <Check size={14} />
      <span>{i18n.msg.organizeStageInPlace}</span>
    </button>

    <button type="button" class="btn-save-form" disabled={saving} onclick={() => applyFormSave()}>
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
  .mini-btn:disabled, .btn-stage-form:disabled, .btn-save-form:disabled { opacity: 0.45; cursor: not-allowed; }
  .status-msg { margin: 4px 0; padding: 10px; border: 1px dashed var(--border-strong); border-radius: 8px; color: var(--ink-muted); font-size: 12px; }
  .fields-list { display: flex; flex-direction: column; gap: 8px; max-height: 50vh; overflow-y: auto; padding-right: 2px; }
  .field-card { padding: 8px; border: 1px solid var(--border); border-radius: 8px; background: var(--bg-desk); display: flex; flex-direction: column; gap: 8px; }
  .field-top { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
  .field-jump {
    flex: 1; min-width: 0; border: none; background: transparent; padding: 2px 0; color: var(--ink);
    display: flex; align-items: center; justify-content: space-between; gap: 8px; cursor: pointer; text-align: left;
    font-size: 12px; font-weight: 600;
  }
  .field-jump .name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .field-jump .pg { color: var(--accent); font-size: 12px; flex-shrink: 0; }
  .ro-tag { font-size: 12px; padding: 1px 6px; border-radius: 999px; background: var(--bg-chrome-subtle); color: var(--ink-muted); }
  .check-row, .radio-row { display: flex; align-items: center; gap: 8px; font-size: 12px; cursor: pointer; }
  .radio-group { display: flex; flex-direction: column; gap: 8px; }
  .field-input { width: 100%; height: 30px; padding: 0 8px; border: 1px solid var(--border-control); border-radius: 6px; background: var(--bg-chrome); color: var(--ink); font-size: 12px; }
  .flatten-row { display: flex; align-items: flex-start; gap: 8px; font-size: 12px; color: var(--ink-muted); cursor: pointer; }
  .btn-stage-form {
    min-height: 32px; border: 1px solid var(--border-control); border-radius: 8px; background: var(--bg-desk);
    color: var(--ink); font-size: 12.5px; font-weight: 600; display: inline-flex; align-items: center; justify-content: center; gap: 6px; cursor: pointer;
  }
  .btn-save-form {
    min-height: 34px; border: none; border-radius: 8px; background: var(--accent);
    color: var(--accent-ink); font-size: 12.5px; font-weight: 600; display: inline-flex;
    align-items: center; justify-content: center; gap: 6px; cursor: pointer;
  }
  .btn-stage-form:disabled, .btn-save-form:disabled { opacity: 0.45; cursor: not-allowed; }
</style>
