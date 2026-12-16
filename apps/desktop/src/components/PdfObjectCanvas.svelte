<script lang="ts">
  import { Check, Pencil, RotateCw, Trash2, X } from 'lucide-svelte';
  import { i18n } from '../i18n/index.svelte';
  import {
    annotationBackgroundCss,
    computeUpdatedPdfRectTuple,
    rotateDataUrlPngBytes,
    tupleToPdfRect,
    type ResizeCorner,
  } from '../lib/object_canvas_math';
  import { studio } from '../lib/store.svelte';
  import type { AnnotationKind, PageAnnotationItem, PageMetrics, PlacedStampObject } from '../lib/types';
  import { effectiveBox, nativeRotationDeg, projectPdfRectToNormalized } from '../lib/viewport_math';

  interface Props {
    docId: number;
    tabId: string;
    pageIndex: number;
    metric: PageMetrics;
    viewRotation: number;
    versionBump: number;
  }

  type CanvasObj =
    | { uid: string; source: 'persisted'; item: PageAnnotationItem }
    | { uid: string; source: 'pending'; item: PageAnnotationItem }
    | { uid: string; source: 'stamp'; item: PlacedStampObject };

  let { docId, tabId, pageIndex, metric, viewRotation, versionBump }: Props = $props();
  let persisted = $state<PageAnnotationItem[]>([]);
  let optimisticRects = $state<Record<string, [number, number, number, number]>>({});
  let canvasEl = $state<HTMLDivElement | null>(null);
  let noteAreaEl = $state<HTMLTextAreaElement | null>(null);
  let editingUid = $state<string | null>(null);
  let editingText = $state('');
  let dragState = $state<{
    uid: string;
    source: CanvasObj['source'];
    mode: 'move' | ResizeCorner;
    startX: number;
    startY: number;
    origRect: [number, number, number, number];
    liveRect: [number, number, number, number];
    moved: boolean;
  } | null>(null);

  const box = $derived(effectiveBox(metric));
  const totalRot = $derived((nativeRotationDeg(metric.rotation) + viewRotation) % 360);
  const textPassThrough = $derived(
    studio.activeLens === 'read' ||
      studio.activeLens === 'edit' ||
      (studio.activeLens === 'annotate' &&
        (studio.annotateMode === 'Highlight' || studio.annotateMode === 'Underline')),
  );

  $effect(() => {
    void versionBump;
    let canceled = false;
    void studio.loadPageAnnotations(docId, versionBump, pageIndex).then((items) => {
      if (!canceled) persisted = items;
    });
    return () => {
      canceled = true;
    };
  });

  const objects = $derived.by<CanvasObj[]>(() => {
    const out: CanvasObj[] = persisted.map((item) => ({ uid: `p:${item.id}`, source: 'persisted', item }));
    for (const ann of studio.pendingAnnotations) {
      if (ann.page_index === pageIndex) {
        out.push({ uid: ann.uid, source: 'pending', item: { id: ann.uid, ...ann } });
      }
    }
    for (const st of studio.placedStamps) {
      if (st.page_index === pageIndex) {
        out.push({ uid: st.uid, source: 'stamp', item: st });
      }
    }
    return out;
  });

  function rectPct(obj: CanvasObj) {
    const rawRect =
      dragState?.uid === obj.uid
        ? dragState.liveRect
        : (optimisticRects[obj.uid] ?? obj.item.rect);
    const n = projectPdfRectToNormalized(tupleToPdfRect(rawRect), box, totalRot);
    const left = Math.max(0, Math.min(1, n.left));
    const top = Math.max(0, Math.min(1, n.top));
    const right = Math.max(left, Math.min(1, n.right));
    const bottom = Math.max(top, Math.min(1, n.bottom));
    return {
      left: left * 100,
      top: top * 100,
      width: Math.max(1.8, (right - left) * 100),
      height: Math.max(1.6, (bottom - top) * 100),
    };
  }

  function startDrag(e: PointerEvent, obj: CanvasObj, mode: 'move' | ResizeCorner): void {
    if (e.button !== 0 || editingUid === obj.uid) return;
    e.stopPropagation();
    studio.selectedObjectUid = obj.uid;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    dragState = {
      uid: obj.uid,
      source: obj.source,
      mode,
      startX: e.clientX,
      startY: e.clientY,
      origRect: [...obj.item.rect] as [number, number, number, number],
      liveRect: [...obj.item.rect] as [number, number, number, number],
      moved: false,
    };
  }

  function moveDrag(e: PointerEvent): void {
    if (!dragState || !canvasEl) return;
    const r = canvasEl.getBoundingClientRect();
    const dxNorm = (e.clientX - dragState.startX) / Math.max(1, r.width);
    const dyNorm = (e.clientY - dragState.startY) / Math.max(1, r.height);
    const moved = dragState.moved || Math.hypot(e.clientX - dragState.startX, e.clientY - dragState.startY) >= 3;
    if (!moved) return;
    const target = objects.find((o) => o.uid === dragState?.uid);
    const minSpan = target && target.source !== 'stamp' && target.item.kind === 'FreeText' ? 0.045 : 0.025;
    const nextRect = computeUpdatedPdfRectTuple(
      dragState.origRect,
      box,
      totalRot,
      dragState.mode,
      dxNorm,
      dyNorm,
      dragState.source === 'stamp' && !e.shiftKey,
      minSpan,
    );
    dragState = { ...dragState, liveRect: nextRect, moved: true };
  }

  async function endDrag(): Promise<void> {
    if (!dragState) return;
    const done = dragState;
    dragState = null;
    if (!done.moved) return;
    const target = objects.find((o) => o.uid === done.uid);
    if (!target) return;
    if (target.source === 'stamp') {
      studio.updatePlacedStamp(target.uid, done.liveRect);
      return;
    }
    if (target.source === 'pending') {
      studio.updatePendingAnnotation(target.uid, { rect: done.liveRect });
      return;
    }
    optimisticRects = { ...optimisticRects, [target.uid]: done.liveRect };
    try {
      await studio.mutateTabAnnotation({
        action: 'Update',
        page_index: pageIndex,
        annotation_id: target.item.id,
        spec: {
          page_index: pageIndex,
          kind: target.item.kind,
          rect: done.liveRect,
          color_rgb: target.item.color_rgb,
          opacity: target.item.opacity,
          contents: target.item.contents,
          author: target.item.author,
        },
      });
    } finally {
      const next = { ...optimisticRects };
      delete next[target.uid];
      optimisticRects = next;
    }
  }

  async function deleteObject(obj: CanvasObj): Promise<void> {
    if (obj.source === 'stamp') {
      studio.removePlacedStamp(obj.uid);
      return;
    }
    if (obj.source === 'pending') {
      studio.removePendingAnnotation(obj.uid);
      return;
    }
    await studio.mutateTabAnnotation({
      action: 'Delete',
      page_index: pageIndex,
      annotation_id: obj.item.id,
    });
  }

  async function commitStampObject(obj: Extract<CanvasObj, { source: 'stamp' }>): Promise<void> {
    try {
      const pngBytes = await rotateDataUrlPngBytes(obj.item.stamp.dataUrl, obj.item.rotationDeg);
      const ok = await studio.stageTabStamp(pageIndex, pngBytes, obj.item.rect, totalRot);
      if (ok) studio.removePlacedStamp(obj.uid);
    } catch (err) {
      studio.showToast(String(err));
    }
  }

  function openNoteEditor(obj: Exclude<CanvasObj, { source: 'stamp' }>): void {
    editingUid = obj.uid;
    editingText = obj.item.contents;
    queueMicrotask(() => noteAreaEl?.focus());
  }

  async function saveNoteEditor(obj: Exclude<CanvasObj, { source: 'stamp' }>): Promise<void> {
    const nextText = editingText.trim();
    editingUid = null;
    if (obj.source === 'pending') {
      studio.updatePendingAnnotation(obj.uid, { contents: nextText });
      return;
    }
    await studio.mutateTabAnnotation({
      action: 'Update',
      page_index: pageIndex,
      annotation_id: obj.item.id,
      spec: {
        page_index: pageIndex,
        kind: obj.item.kind,
        rect: obj.item.rect,
        color_rgb: obj.item.color_rgb,
        opacity: obj.item.opacity,
        contents: nextText,
        author: obj.item.author,
      },
    });
  }

  function handleObjectKeydown(e: KeyboardEvent, obj: CanvasObj): void {
    if (editingUid === obj.uid) return;
    if (e.key === 'Delete' || e.key === 'Backspace') {
      e.preventDefault();
      void deleteObject(obj);
    } else if (e.key === 'Escape') {
      studio.selectedObjectUid = null;
    }
  }

  function kindClass(kind: AnnotationKind): string {
    if (kind === 'Underline') return 'kind-underline';
    if (kind === 'Strikethrough') return 'kind-strike';
    if (kind === 'Rectangle') return 'kind-rect';
    if (kind === 'StickyNote' || kind === 'FreeText') return 'kind-note';
    return 'kind-highlight';
  }
</script>

{#if objects.length > 0}
  <div
    class="object-canvas"
    data-tab={tabId}
    bind:this={canvasEl}
    role="group"
    aria-label={i18n.msg.annotatePersistedTitle}
    onpointermove={moveDrag}
    onpointerup={() => void endDrag()}
    onpointercancel={() => (dragState = null)}
  >
    {#each objects as obj (obj.uid)}
      {@const pct = rectPct(obj)}
      {@const selected = studio.selectedObjectUid === obj.uid}
      {#if obj.source === 'stamp'}
        {@const quarterTurn = obj.item.rotationDeg === 90 || obj.item.rotationDeg === 270}
        <div
          class="obj-box stamp-box"
          class:selected
          style:left={`${pct.left}%`}
          style:top={`${pct.top}%`}
          style:width={`${pct.width}%`}
          style:height={`${pct.height}%`}
        >
          <button
            type="button"
            class="obj-hit"
            aria-label={obj.item.stamp.label}
            onpointerdown={(e) => startDrag(e, obj, 'move')}
            onkeydown={(e) => handleObjectKeydown(e, obj)}
          ></button>
          <img
            src={obj.item.stamp.dataUrl}
            alt={obj.item.stamp.label}
            class="stamp-img"
            class:quarter-turn={quarterTurn}
            style:transform={quarterTurn ? `translate(-50%, -50%) rotate(${obj.item.rotationDeg}deg)` : `rotate(${obj.item.rotationDeg}deg)`}
          />
          {#if selected}
            <div class="obj-actions" role="toolbar" tabindex="-1" aria-label={obj.item.stamp.label} onpointerdown={(e) => e.stopPropagation()}>
              <button type="button" class="act-btn" aria-label={i18n.msg.stampRotate90} title={i18n.msg.stampRotate90} onclick={() => studio.rotatePlacedStamp(obj.uid, 90)}>
                <RotateCw size={12} />
              </button>
              <button type="button" class="act-btn ok" aria-label={i18n.msg.stampStageDraftBtn} title={i18n.msg.stampStageDraftBtn} onclick={() => void commitStampObject(obj)}>
                <Check size={12} />
              </button>
              <button type="button" class="act-btn del" aria-label={i18n.msg.objectDelete} title={i18n.msg.objectDelete} onclick={() => void deleteObject(obj)}>
                <Trash2 size={12} />
              </button>
            </div>
            {#each ['nw', 'ne', 'sw', 'se'] as corner (corner)}
              <button type="button" class={`resize-handle ${corner}`} aria-label={i18n.msg.objectMoveHint} onpointerdown={(e) => startDrag(e, obj, corner as ResizeCorner)}></button>
            {/each}
          {/if}
        </div>
      {:else}
        {@const rgb = obj.item.color_rgb}
        {@const canEditNote = obj.item.kind === 'StickyNote' || obj.item.kind === 'FreeText'}
        {@const canResize = obj.item.kind !== 'StickyNote'}
        {@const passThrough = studio.activeLens === 'edit' || (textPassThrough && (obj.item.kind === 'Highlight' || obj.item.kind === 'Underline'))}
        <div
          class={`obj-box ${kindClass(obj.item.kind)}`}
          class:selected={selected && !passThrough}
          class:pass-through={passThrough}
          style:left={`${pct.left}%`}
          style:top={`${pct.top}%`}
          style:width={`${pct.width}%`}
          style:height={`${pct.height}%`}
          style:border-color={`rgb(${rgb[0]}, ${rgb[1]}, ${rgb[2]})`}
          style:background={annotationBackgroundCss(obj.item.kind, rgb)}
        >
          <button
            type="button"
            class="obj-hit"
            tabindex={passThrough ? -1 : 0}
            aria-label={obj.item.contents || obj.item.kind}
            onpointerdown={(e) => startDrag(e, obj, 'move')}
            ondblclick={() => canEditNote && openNoteEditor(obj)}
            onkeydown={(e) => handleObjectKeydown(e, obj)}
          ></button>
          {#if obj.item.kind === 'Strikethrough'}
            <span class="strike-line" style:background-color={`rgb(${rgb[0]}, ${rgb[1]}, ${rgb[2]})`}></span>
          {/if}
          {#if canEditNote && editingUid !== obj.uid && obj.item.contents}
            <span class="note-preview">{obj.item.contents}</span>
          {/if}
          {#if editingUid === obj.uid}
            <div class="note-editor" role="group" aria-label={i18n.msg.objectEditNote} onpointerdown={(e) => e.stopPropagation()}>
              <textarea
                bind:this={noteAreaEl}
                class="note-area"
                rows="2"
                aria-label={i18n.msg.annotateTextPlaceholder}
                bind:value={editingText}
                onkeydown={(e) => {
                  if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') { e.preventDefault(); void saveNoteEditor(obj); }
                  else if (e.key === 'Escape') { e.preventDefault(); editingUid = null; }
                }}
              ></textarea>
              <div class="note-editor-btns">
                <button type="button" class="act-btn ok" aria-label={i18n.msg.objectSaveNote} onclick={() => void saveNoteEditor(obj)}><Check size={12} /></button>
                <button type="button" class="act-btn" aria-label={i18n.msg.cancel} onclick={() => (editingUid = null)}><X size={12} /></button>
              </div>
            </div>
          {:else if selected && !passThrough}
            <div class="obj-actions" role="toolbar" tabindex="-1" aria-label={i18n.msg.objectEditNote} onpointerdown={(e) => e.stopPropagation()}>
              {#if canEditNote}
                <button type="button" class="act-btn" aria-label={i18n.msg.objectEditNote} title={i18n.msg.objectEditNote} onclick={() => openNoteEditor(obj)}><Pencil size={12} /></button>
              {/if}
              <button type="button" class="act-btn del" aria-label={i18n.msg.objectDelete} title={i18n.msg.objectDelete} onclick={() => void deleteObject(obj)}><Trash2 size={12} /></button>
            </div>
            {#if canResize}
              {#each ['nw', 'ne', 'sw', 'se'] as corner (corner)}
                <button type="button" class={`resize-handle ${corner}`} aria-label={i18n.msg.objectMoveHint} onpointerdown={(e) => startDrag(e, obj, corner as ResizeCorner)}></button>
              {/each}
            {/if}
          {/if}
        </div>
      {/if}
    {/each}
  </div>
{/if}

<style>
  .object-canvas { position: absolute; inset: 0; z-index: 7; pointer-events: none; }
  .obj-box { position: absolute; pointer-events: auto; border-radius: 2px; box-sizing: border-box; }
  .obj-box.pass-through, .obj-box.pass-through .obj-hit { pointer-events: none; }
  .obj-hit { position: absolute; inset: 0; width: 100%; height: 100%; padding: 0; border: none; background: transparent; cursor: move; }
  .obj-box.selected { outline: 1.5px solid var(--accent); outline-offset: 1px; z-index: 8; }
  .kind-underline { border-bottom-width: 2.5px; border-bottom-style: solid; }
  .kind-rect { border-width: 2px; border-style: solid; }
  .kind-note { border-width: 1.5px; border-style: solid; padding: 2px 4px; color: #161a1e !important; background-color: #fef9c3 !important; font-size: 10.5px; font-weight: 500; }
  .strike-line { position: absolute; left: 0; right: 0; top: 50%; height: 2px; transform: translateY(-50%); pointer-events: none; }
  .note-preview { display: -webkit-box; line-clamp: 3; -webkit-line-clamp: 3; -webkit-box-orient: vertical; overflow: hidden; }
  .stamp-box { container-type: size; }
  .stamp-img { width: 100%; height: 100%; object-fit: contain; pointer-events: none; display: block; }
  .stamp-img.quarter-turn { position: absolute; left: 50%; top: 50%; width: 100cqh; height: 100cqw; }
  .obj-actions { position: absolute; top: -30px; right: 0; display: flex; gap: 4px; padding: 2px; border-radius: 6px; border: 1px solid var(--border); background: var(--bg-chrome); box-shadow: var(--shadow-paper); z-index: 10; }
  .act-btn { width: 24px; height: 24px; border: none; border-radius: 4px; background: var(--bg-desk); color: var(--ink); display: inline-flex; align-items: center; justify-content: center; cursor: pointer; }
  .act-btn.ok { background: var(--accent); color: var(--accent-ink); }
  .act-btn.del { color: var(--danger); }
  .resize-handle { position: absolute; width: 12px; height: 12px; padding: 0; border-radius: 3px; border: 1.5px solid var(--accent); background: #ffffff; z-index: 9; }
  .resize-handle::after { content: ''; position: absolute; inset: -6px; }
  .resize-handle.nw { top: -6px; left: -6px; cursor: nwse-resize; }
  .resize-handle.ne { top: -6px; right: -6px; cursor: nesw-resize; }
  .resize-handle.sw { bottom: -6px; left: -6px; cursor: nesw-resize; }
  .resize-handle.se { bottom: -6px; right: -6px; cursor: nwse-resize; }
  .note-editor { position: relative; z-index: 12; background: var(--bg-chrome); border: 1px solid var(--accent); border-radius: 6px; padding: 4px; min-width: 150px; box-shadow: var(--shadow-float); }
  .note-area { width: 100%; border: 1px solid var(--border-control); border-radius: 4px; padding: 3px 5px; font-size: 11px; background: var(--bg-paper); color: var(--ink); resize: vertical; }
  .note-editor-btns { display: flex; justify-content: flex-end; gap: 4px; margin-top: 3px; }
</style>
