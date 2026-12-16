<script lang="ts">
  import { Highlighter, MessageSquarePlus, ShieldAlert, Square, Strikethrough, Trash2, Type, Underline } from 'lucide-svelte';
  import { i18n } from '../i18n/index.svelte';
  import { rovingTabs } from '../lib/a11y';
  import { applyAnnotations, pickSavePdfDialog } from '../lib/ipc_office';
  import { studio } from '../lib/store.svelte';
  import type { AnnotationKind, PageAnnotationItem } from '../lib/types';
  import { effectiveBox } from '../lib/viewport_math';
  import RedactionPanel from './RedactionPanel.svelte';

  let modeTab = $state<'notes' | 'redact'>('notes');
  let saving = $state(false);
  let pageAnnots = $state<PageAnnotationItem[]>([]);

  const doc = $derived(studio.activeDoc);

  $effect(() => {
    if (!doc || studio.activeLens !== 'annotate') { pageAnnots = []; return; }
    let canceled = false;
    void studio.loadPageAnnotations(doc.docId, doc.versionBump, doc.currentPage).then((items) => {
      if (!canceled) pageAnnots = items;
    });
    return () => { canceled = true; };
  });

  const SWATCHES: Array<{
    labelKey: 'swatchYellow' | 'swatchTeal' | 'swatchBlue' | 'swatchRed';
    rgb: [number, number, number];
    css: string;
  }> = [
    { labelKey: 'swatchYellow', rgb: [250, 204, 21], css: '#FACC15' },
    { labelKey: 'swatchTeal', rgb: [15, 118, 110], css: '#0F766E' },
    { labelKey: 'swatchBlue', rgb: [37, 99, 235], css: '#2563EB' },
    { labelKey: 'swatchRed', rgb: [220, 38, 38], css: '#DC2626' },
  ];

  $effect(() => {
    if (modeTab === 'redact') {
      studio.annotateMode = 'redact';
    } else if (studio.annotateMode === 'redact') {
      studio.annotateMode = 'Highlight';
    }
  });

  function selectTool(kind: AnnotationKind): void {
    modeTab = 'notes';
    studio.annotateMode = kind;
  }

  function colorCss(rgb: [number, number, number]): string {
    return `rgb(${rgb[0]}, ${rgb[1]}, ${rgb[2]})`;
  }

  function addCenterAnnotation(): void {
    if (!doc || studio.annotateMode === 'redact') return;
    const metric = doc.metrics[doc.currentPage];
    if (!metric) return;
    const box = effectiveBox(metric);
    const w = box.right - box.left;
    const h = box.top - box.bottom;
    const kind = studio.annotateMode;
    studio.queueAnnotation({
      page_index: doc.currentPage,
      kind,
      rect: [box.left + 0.25 * w, box.bottom + 0.46 * h, box.left + 0.75 * w, box.bottom + 0.54 * h],
      color_rgb: studio.annotateColorRgb,
      opacity: kind === 'Highlight' ? 0.42 : 1.0,
      contents: kind === 'StickyNote' || kind === 'FreeText' ? i18n.msg.annotateDefaultNoteText : '',
      author: studio.annotAuthor,
    });
  }

  async function stageAnnotationsInPlace(): Promise<void> {
    if (!doc || studio.pendingAnnotations.length === 0 || saving) return;
    const count = studio.pendingAnnotations.length;
    saving = true;
    try {
      if (await studio.stageTabAnnotations()) {
        studio.showToast(i18n.msg.annotateSavedToast.replace('{count}', String(count)));
      }
    } finally {
      saving = false;
    }
  }

  async function saveAnnotations(): Promise<void> {
    if (!doc || studio.pendingAnnotations.length === 0) return;
    const outPath = await pickSavePdfDialog(`ghichu-${doc.title}`);
    if (!outPath) return;
    saving = true;
    try {
      const payload = studio.pendingAnnotations.map(
        ({ page_index, kind, rect, color_rgb, opacity, contents, author }) => ({
          page_index,
          kind,
          rect,
          color_rgb,
          opacity,
          contents,
          author,
        }),
      );
      const receipt = await applyAnnotations(doc.path, payload, outPath, doc.password);
      studio.clearPendingAnnotations();
      studio.showToast(
        i18n.msg.annotateSavedToast.replace('{count}', String(receipt.annotations_added)),
      );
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

{#if doc && studio.activeLens === 'annotate'}
  <aside id="lens-panel-annotate" class="annot-drawer" aria-label={i18n.msg.lensAnnotate}>
    <div class="drawer-head">
      <div class="top-tabs" role="tablist" use:rovingTabs>
        <button
          type="button"
          role="tab"
          tabindex={modeTab === 'notes' ? 0 : -1}
          aria-selected={modeTab === 'notes'}
          class="tab-pill"
          class:active={modeTab === 'notes'}
          onclick={() => (modeTab = 'notes')}
        >
          <Highlighter size={14} />
          <span>{i18n.msg.annotateTabNotes}</span>
        </button>
        <button
          type="button"
          role="tab"
          tabindex={modeTab === 'redact' ? 0 : -1}
          aria-selected={modeTab === 'redact'}
          class="tab-pill danger"
          class:active={modeTab === 'redact'}
          onclick={() => (modeTab = 'redact')}
        >
          <ShieldAlert size={14} />
          <span>{i18n.msg.annotateTabRedact}</span>
        </button>
      </div>
    </div>

    {#if modeTab === 'redact'}
      <RedactionPanel embedded={true} />
    {:else}
      <div class="tool-controls">
        <div class="tool-grid" role="group" aria-label={i18n.msg.annotateTabNotes}>
          <button
            type="button"
            class="tool-chip"
            class:selected={studio.annotateMode === 'Highlight'}
            aria-pressed={studio.annotateMode === 'Highlight'}
            onclick={() => selectTool('Highlight')}
          >
            <Highlighter size={14} /> <span>{i18n.msg.annotateHighlight}</span>
          </button>
          <button
            type="button"
            class="tool-chip"
            class:selected={studio.annotateMode === 'Underline'}
            aria-pressed={studio.annotateMode === 'Underline'}
            onclick={() => selectTool('Underline')}
          >
            <Underline size={14} /> <span>{i18n.msg.annotateUnderline}</span>
          </button>
          <button
            type="button"
            class="tool-chip"
            class:selected={studio.annotateMode === 'StickyNote'}
            aria-pressed={studio.annotateMode === 'StickyNote'}
            onclick={() => selectTool('StickyNote')}
          >
            <MessageSquarePlus size={14} /> <span>{i18n.msg.annotateNote}</span>
          </button>
          <button
            type="button"
            class="tool-chip"
            class:selected={studio.annotateMode === 'FreeText'}
            aria-pressed={studio.annotateMode === 'FreeText'}
            onclick={() => selectTool('FreeText')}
          >
            <Type size={14} /> <span>{i18n.msg.annotateFreeText}</span>
          </button>
          <button
            type="button"
            class="tool-chip"
            class:selected={studio.annotateMode === 'Strikethrough'}
            aria-pressed={studio.annotateMode === 'Strikethrough'}
            onclick={() => selectTool('Strikethrough')}
          >
            <Strikethrough size={14} /> <span>{i18n.msg.annotateStrikethrough}</span>
          </button>
          <button
            type="button"
            class="tool-chip"
            class:selected={studio.annotateMode === 'Rectangle'}
            aria-pressed={studio.annotateMode === 'Rectangle'}
            onclick={() => selectTool('Rectangle')}
          >
            <Square size={14} /> <span>{i18n.msg.annotateRectangle}</span>
          </button>
        </div>

        <div class="swatch-row" aria-label={i18n.msg.annotateColorLabel}>
          <span class="swatch-title">{i18n.msg.annotateColorLabel}:</span>
          {#each SWATCHES as sw (sw.css)}
            {@const isPicked =
              studio.annotateColorRgb[0] === sw.rgb[0] &&
              studio.annotateColorRgb[1] === sw.rgb[1] &&
              studio.annotateColorRgb[2] === sw.rgb[2]}
            <button
              type="button"
              class="swatch-btn"
              class:picked={isPicked}
              style:background-color={sw.css}
              aria-label={i18n.msg[sw.labelKey]}
              aria-pressed={isPicked}
              onclick={() => (studio.annotateColorRgb = sw.rgb)}
            ></button>
          {/each}
        </div>
        <button type="button" class="center-add-btn" onclick={() => addCenterAnnotation()}>
          {i18n.msg.annotateAddCenterBtn}
        </button>
      </div>

      <div class="items-list">
        {#if studio.pendingAnnotations.length === 0 && pageAnnots.length === 0}
          <p class="empty-msg">{i18n.msg.annotateEmpty}</p>
        {:else}
          {#each studio.pendingAnnotations as item (item.uid)}
            <div class="annot-card">
              <div class="card-head">
                <button
                  type="button"
                  class="page-badge tabular-nums"
                  onclick={() => { studio.selectedObjectUid = item.uid; studio.jumpToPage(item.page_index); }}
                >
                  <span class="color-dot" style:background-color={colorCss(item.color_rgb)}></span>
                  <span>{i18n.msg.pageLabel} {item.page_index + 1}</span>
                </button>
                <button
                  type="button"
                  class="del-btn"
                  onclick={() => studio.removePendingAnnotation(item.uid)}
                  aria-label={i18n.msg.annotateRemoveItem}
                >
                  <Trash2 size={14} />
                </button>
              </div>
              <input
                type="text"
                class="note-input"
                aria-label={i18n.msg.annotateTextPlaceholder}
                placeholder={i18n.msg.annotateTextPlaceholder}
                bind:value={item.contents}
                oninput={() => studio.markDirtyAndSyncWal()}
              />
            </div>
          {/each}
          {#each pageAnnots as saved (saved.id)}
            <div class="annot-card">
              <div class="card-head">
                <button
                  type="button"
                  class="page-badge tabular-nums"
                  onclick={() => { studio.selectedObjectUid = `p:${saved.id}`; studio.jumpToPage(saved.page_index); }}
                >
                  <span class="color-dot" style:background-color={colorCss(saved.color_rgb)}></span>
                  <span>{saved.contents || saved.kind}</span>
                </button>
                <button
                  type="button"
                  class="del-btn"
                  onclick={() => void studio.mutateTabAnnotation({ action: 'Delete', page_index: saved.page_index, annotation_id: saved.id })}
                  aria-label={i18n.msg.objectDelete}
                >
                  <Trash2 size={14} />
                </button>
              </div>
            </div>
          {/each}
        {/if}
      </div>

      <div class="drawer-footer">
        <button
          type="button"
          class="btn-stage-annot"
          disabled={saving || studio.pendingAnnotations.length === 0}
          onclick={() => void stageAnnotationsInPlace()}
        >
          {i18n.msg.organizeStageInPlace}
        </button>
        <button
          type="button"
          class="btn-save-annot"
          disabled={saving || studio.pendingAnnotations.length === 0}
          onclick={() => saveAnnotations()}
        >
          {saving ? i18n.msg.annotateSaving : i18n.msg.annotateApply}
        </button>
      </div>
    {/if}
  </aside>
{/if}

<style>
  .annot-drawer {
    width: 312px;
    min-width: 280px;
    align-self: flex-start;
    max-height: 100%;
    border-left: 1px solid var(--border);
    border-bottom: 1px solid var(--border);
    border-bottom-left-radius: 12px;
    background-color: var(--bg-chrome);
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }
  .drawer-head { padding: 10px 12px; border-bottom: 1px solid var(--border); }
  .top-tabs { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; }
  .tab-pill {
    min-height: 30px; padding: 0 8px; border: 1px solid var(--border-control); border-radius: 7px;
    background: var(--bg-desk); color: var(--ink-muted); font-size: 12px; font-weight: 600;
    display: inline-flex; align-items: center; justify-content: center; gap: 6px; cursor: pointer;
  }
  .tab-pill.active { border-color: var(--accent); background: var(--accent-soft); color: var(--accent); }
  .tab-pill.danger.active { border-color: var(--danger); background: var(--danger-soft); color: var(--danger); }
  .tool-controls { padding: 10px 12px; border-bottom: 1px solid var(--border); display: flex; flex-direction: column; gap: 10px; }
  .tool-grid { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; }
  .tool-chip {
    min-height: 32px; padding: 0 8px; border: 1px solid var(--border-control); border-radius: 7px;
    background: var(--bg-desk); color: var(--ink); font-size: 12px; font-weight: 500;
    display: inline-flex; align-items: center; gap: 6px; cursor: pointer;
  }
  .tool-chip.selected { border-color: var(--accent); background: var(--accent-soft); color: var(--accent); font-weight: 600; }
  .swatch-row { display: flex; align-items: center; gap: 8px; }
  .swatch-title { font-size: 12px; color: var(--ink-muted); margin-right: auto; }
  .swatch-btn {
    width: 28px; height: 28px; min-height: 28px; border-radius: 999px;
    border: 2px solid transparent; cursor: pointer;
  }
  .swatch-btn.picked { outline: 2px solid var(--ink); outline-offset: 1px; }
  .center-add-btn {
    min-height: 30px; padding: 0 10px; border: 1px solid var(--border-control); border-radius: 7px;
    background: var(--bg-desk); color: var(--ink); font-size: 12px; font-weight: 600; cursor: pointer;
  }
  .items-list { flex: 0 1 auto; max-height: 100%; overflow-y: auto; padding: 12px; display: flex; flex-direction: column; gap: 10px; }
  .empty-msg { margin: 4px; padding: 12px; border: 1px dashed var(--border-strong); border-radius: 8px; color: var(--ink-muted); font-size: 12px; }
  .annot-card { padding: 8px 10px; border: 1px solid var(--border); border-radius: 8px; background: var(--bg-desk); display: flex; flex-direction: column; gap: 8px; }
  .card-head { display: flex; align-items: center; justify-content: space-between; }
  .page-badge {
    min-height: 28px; padding: 0 8px; border: 1px solid var(--border-control); border-radius: 999px;
    background: var(--bg-chrome); color: var(--ink); font-size: 12px; font-weight: 600;
    display: inline-flex; align-items: center; gap: 6px; cursor: pointer;
  }
  .color-dot { width: 8px; height: 8px; border-radius: 999px; }
  .del-btn {
    width: 28px; height: 28px; border: 1px solid var(--border-control); border-radius: 6px;
    background: var(--bg-chrome); color: var(--ink-muted); display: inline-flex; align-items: center; justify-content: center; cursor: pointer;
  }
  .note-input {
    width: 100%; height: 30px; padding: 0 8px; border: 1px solid var(--border-control);
    border-radius: 6px; background: var(--bg-chrome); color: var(--ink); font-size: 12px;
  }
  .drawer-footer { padding: 12px; border-top: 1px solid var(--border); display: flex; flex-direction: column; gap: 8px; }
  .btn-stage-annot {
    width: 100%; min-height: 32px; border: 1px solid var(--border-control); border-radius: 8px;
    background: var(--bg-desk); color: var(--ink); font-size: 12.5px; font-weight: 600; cursor: pointer;
  }
  .btn-stage-annot:disabled { opacity: 0.45; cursor: not-allowed; }
  .btn-save-annot {
    width: 100%; min-height: 34px; border: none; border-radius: 8px;
    background: var(--accent); color: var(--accent-ink); font-size: 12.5px; font-weight: 600; cursor: pointer;
  }
  .btn-save-annot:disabled {
    background: var(--bg-desk); color: var(--ink-muted); border: 1px solid var(--border-control); cursor: not-allowed;
  }
  @media (max-width: 720px) {
    .annot-drawer { width: 100%; min-width: 0; max-height: 45vh; border-left: none; border-top: 1px solid var(--border); }
  }
</style>
