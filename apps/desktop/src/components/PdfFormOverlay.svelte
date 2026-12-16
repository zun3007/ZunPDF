<script lang="ts">
  import { i18n } from '../i18n/index.svelte';
  import { studio } from '../lib/store.svelte';
  import type { FormFieldInfo, PageMetrics } from '../lib/types';
  import { effectiveBox, nativeRotationDeg, projectPdfRectToNormalized } from '../lib/viewport_math';

  interface Props {
    tabId: string;
    docId?: number;
    pageIndex: number;
    metric: PageMetrics;
    viewRotation: number;
    versionBump?: number;
    fields?: FormFieldInfo[];
  }

  let { tabId, docId, pageIndex, metric, viewRotation, versionBump = 0, fields }: Props = $props();
  let loadedFields = $state<FormFieldInfo[]>([]);

  const activeFields = $derived((fields ?? loadedFields).filter((f) => f.page_index === pageIndex));
  const box = $derived(effectiveBox(metric));
  const totalRot = $derived((nativeRotationDeg(metric.rotation) + viewRotation) % 360);

  $effect(() => {
    void versionBump;
    if (fields !== undefined) {
      studio.ensureFormDrafts(tabId, fields);
      return;
    }
    loadedFields = [];
    if (docId === undefined) return;
    let canceled = false;
    void studio.loadDocFormFields(docId, versionBump)
      .then((res) => {
        if (canceled) return;
        loadedFields = res;
        studio.ensureFormDrafts(tabId, res);
      })
      .catch(() => {
        if (!canceled) loadedFields = [];
      });
    return () => {
      canceled = true;
    };
  });

  function fieldBoxPct(rect: [number, number, number, number]) {
    const n = projectPdfRectToNormalized(
      { left: rect[0], bottom: rect[1], right: rect[2], top: rect[3] },
      box,
      totalRot,
    );
    const left = Math.max(0, Math.min(1, n.left));
    const top = Math.max(0, Math.min(1, n.top));
    const right = Math.max(left, Math.min(1, n.right));
    const bottom = Math.max(top, Math.min(1, n.bottom));
    return {
      left: `${left * 100}%`,
      top: `${top * 100}%`,
      cx: `${((left + right) * 0.5) * 100}%`,
      cy: `${((top + bottom) * 0.5) * 100}%`,
      width: `${Math.max(1.8, (right - left) * 100)}%`,
      height: `${Math.max(1.8, (bottom - top) * 100)}%`,
    };
  }

  function currentDraft(field: FormFieldInfo): { value: string; checked: boolean } {
    return (
      studio.formDraftsByTab[tabId]?.[field.name] ?? {
        value: field.value,
        checked: field.checked,
      }
    );
  }
</script>

{#if activeFields.length > 0}
  <div class="form-overlay" role="group" aria-label={i18n.msg.signTabForms}>
    {#each activeFields as field, idx (`${field.page_index}:${field.name}:${field.rect.join(',')}:${idx}`)}
      {@const pos = fieldBoxPct(field.rect)}
      {@const draft = currentDraft(field)}
      {#if field.kind === 'Radio'}
        {@const radioVal = field.value || `__radio_${idx}`}
        {@const isSelected = draft.checked && draft.value === radioVal}
        <input
          class="form-check"
          type="radio"
          name={`${tabId}-${field.name}`}
          aria-label={field.value ? `${field.name}: ${field.value}` : field.name}
          disabled={field.read_only}
          checked={isSelected}
          style:left={pos.cx}
          style:top={pos.cy}
          style:width={pos.width}
          style:height={pos.height}
          onchange={(e) => {
            const checked = (e.currentTarget as HTMLInputElement).checked;
            if (checked) {
              studio.setFormFieldDraft(tabId, field.name, radioVal, true);
            }
          }}
        />
      {:else if field.kind === 'Checkbox'}
        {@const onVal = field.value && field.value !== 'Off' ? field.value : 'Yes'}
        <input
          class="form-check"
          type="checkbox"
          aria-label={field.name}
          disabled={field.read_only}
          checked={draft.checked}
          style:left={pos.cx}
          style:top={pos.cy}
          style:width={pos.width}
          style:height={pos.height}
          onchange={(e) => {
            const checked = (e.currentTarget as HTMLInputElement).checked;
            studio.setFormFieldDraft(tabId, field.name, checked ? onVal : 'Off', checked);
          }}
        />
      {:else if field.kind === 'Dropdown' || field.kind === 'ListBox'}
        <select
          class="form-control"
          aria-label={field.name}
          disabled={field.read_only}
          value={draft.value}
          style:left={pos.left}
          style:top={pos.top}
          style:width={pos.width}
          style:height={pos.height}
          onchange={(e) => {
            const value = (e.currentTarget as HTMLSelectElement).value;
            studio.setFormFieldDraft(tabId, field.name, value, false);
          }}
        >
          {#if draft.value && !field.options.includes(draft.value)}
            <option value={draft.value}>{draft.value}</option>
          {/if}
          {#each field.options as opt (opt)}
            <option value={opt}>{opt}</option>
          {/each}
        </select>
      {:else}
        <input
          class="form-control"
          type="text"
          aria-label={field.name}
          disabled={field.read_only}
          value={draft.value}
          style:left={pos.left}
          style:top={pos.top}
          style:width={pos.width}
          style:height={pos.height}
          oninput={(e) => {
            const value = (e.currentTarget as HTMLInputElement).value;
            studio.setFormFieldDraft(tabId, field.name, value, false);
          }}
        />
      {/if}
    {/each}
  </div>
{/if}

<style>
  .form-overlay { position: absolute; inset: 0; z-index: 5; pointer-events: none; }
  .form-control, .form-check {
    position: absolute; pointer-events: auto;
    border: 1px solid var(--border-control); border-radius: 3px;
    background-color: color-mix(in srgb, var(--accent-soft) 55%, var(--bg-paper));
    color: var(--ink); font-family: var(--font-sans); font-size: 12px;
  }
  .form-control { padding: 0 5px; min-height: 24px; }
  .form-control:disabled, .form-check:disabled { opacity: 0.65; cursor: not-allowed; }
  .form-check {
    margin: 0; cursor: pointer; min-width: 24px; min-height: 24px;
    transform: translate(-50%, -50%);
    appearance: none; -webkit-appearance: none;
    background: transparent; border: none; padding: 0;
    display: inline-grid; place-items: center;
  }
  .form-check::before {
    content: ''; width: 14px; height: 14px; box-sizing: border-box;
    border: 1.5px solid var(--border-control); border-radius: 3px;
    background-color: color-mix(in srgb, var(--accent-soft) 55%, var(--bg-paper));
  }
  .form-check[type='radio']::before { border-radius: 999px; }
  .form-check:checked::before {
    border-color: var(--accent); background-color: var(--accent);
    box-shadow: inset 0 0 0 2.5px var(--bg-paper);
  }
</style>
