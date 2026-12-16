import type {
  DocMutationStatus,
  DocumentTabState,
  EditBackdropKind,
  EditMutationPayload,
  EditableTextBlock,
  FormFieldInfo,
  FormFieldUpdate,
  OpenDocumentPayload,
  PdfRect,
  RecentFileEntry,
  RecoveryDraft,
  RecoveryTabSnapshot,
  SearchDocumentResponse,
  TextEditCommit,
  ThemeMode,
} from './types';

export function readStored<T extends string>(key: string, fallback: T): T {
  if (typeof window === 'undefined') return fallback;
  try {
    return (localStorage.getItem(key) as T) || fallback;
  } catch {
    return fallback;
  }
}

export function writeStored(key: string, value: string): void {
  if (typeof window === 'undefined') return;
  try {
    localStorage.setItem(key, value);
  } catch {
    // Ignore browser storage quota restrictions cleanly.
  }
}

export function readStoredJsonList<T>(key: string, limit: number): T[] {
  if (typeof window === 'undefined') return [];
  try {
    const raw = localStorage.getItem(key);
    if (!raw) return [];
    const parsed = JSON.parse(raw) as T[];
    return Array.isArray(parsed) ? parsed.slice(0, limit) : [];
  } catch {
    return [];
  }
}

export function writeStoredJson(key: string, value: unknown): void {
  if (typeof window === 'undefined') return;
  try {
    localStorage.setItem(key, JSON.stringify(value));
  } catch {
    // Ignore storage limits.
  }
}

export function prependRecentFile(
  list: RecentFileEntry[],
  entry: RecentFileEntry,
): RecentFileEntry[] {
  return [entry, ...list.filter((r) => r.path !== entry.path)].slice(0, 8);
}

export interface FormFieldDraft {
  value: string;
  checked: boolean;
}

export type FormFieldDraftMap = Record<string, FormFieldDraft>;
export type TabRecordMap<T> = Record<string, T>;

export function basenameFromPath(path: string): string {
  const parts = path.split(/[\\/]/);
  return parts[parts.length - 1] || path;
}

export function createDocumentTabState(
  payload: OpenDocumentPayload,
  password?: string,
): DocumentTabState {
  const anyStripSliced = payload.metrics.some((m) => m.is_strip_sliced);
  return {
    tabId: `doc-${payload.doc_id}`,
    docId: payload.doc_id,
    path: payload.path,
    title: payload.title,
    pageCount: payload.page_count,
    metrics: payload.metrics,
    toc: payload.toc,
    layers: payload.layers,
    isEncrypted: payload.encryption.is_encrypted,
    anyStripSliced,
    fileSizeMb: payload.file_size_mb,
    currentPage: 0,
    zoom: 1,
    viewMode: 'fit-width',
    viewRotation: 0,
    splitPageIndex: null,
    searchQuery: '',
    searchMatchCase: false,
    searchResults: [],
    activeSearchMatchIndex: 0,
    scrollTarget: null,
    versionBump: 0,
    password: password ?? null,
    pendingRedactions: [],
    signaturesCount: payload.signatures.length,
    attachments: payload.attachments ?? [],
    isDirty: false,
    canUndo: false,
    canRedo: false,
    savedScrollTop: 0,
    savedScrollLeft: 0,
    searchMatchDiacritics: true,
    searchTruncated: false,
    searchTotalDocChars: 0,
    searchUnicodeErrorRatio: 0,
    searchHasLegacyEncoding: false,
  };
}

export function applySearchResponseToTab(
  tab: DocumentTabState,
  res: SearchDocumentResponse | null,
): void {
  tab.searchResults = res ? res.matches : [];
  tab.searchTruncated = res ? res.truncated : false;
  tab.searchTotalDocChars = res ? res.total_doc_chars : 0;
  tab.searchUnicodeErrorRatio = res ? res.unicode_map_error_ratio : 0;
  tab.searchHasLegacyEncoding = res ? res.has_legacy_encoding : false;
  tab.activeSearchMatchIndex = 0;
}

export function applyRecoveryEntryToTab(
  tab: DocumentTabState,
  entry: RecoveryTabSnapshot,
): void {
  tab.zoom = Math.max(0.25, Math.min(4.0, entry.zoom || 1));
  tab.viewRotation = ([0, 90, 180, 270].includes(entry.rotation) ? entry.rotation : 0) as 0 | 90 | 180 | 270;
}

export function applyReloadedDocumentToTab(
  tab: DocumentTabState,
  payload: OpenDocumentPayload,
  effectivePw: string | null | undefined,
): void {
  tab.docId = payload.doc_id;
  tab.title = payload.title;
  tab.pageCount = payload.page_count;
  tab.metrics = payload.metrics;
  tab.toc = payload.toc;
  tab.layers = payload.layers;
  tab.isEncrypted = payload.encryption.is_encrypted;
  tab.anyStripSliced = payload.metrics.some((m) => m.is_strip_sliced);
  tab.fileSizeMb = payload.file_size_mb;
  tab.password = payload.encryption.is_encrypted ? (effectivePw ?? null) : null;
  tab.currentPage = Math.max(0, Math.min(tab.currentPage, Math.max(0, payload.page_count - 1)));
  tab.splitPageIndex =
    tab.splitPageIndex !== null && tab.splitPageIndex < payload.page_count
      ? tab.splitPageIndex
      : null;
  tab.signaturesCount = payload.signatures.length;
  tab.attachments = payload.attachments ?? [];
  tab.isDirty = false;
  tab.canUndo = false;
  tab.canRedo = false;
  tab.versionBump += 1;
}

export function applyMutationPayloadToTab(
  tab: DocumentTabState,
  payload: EditMutationPayload,
): void {
  tab.isDirty = payload.status.is_dirty;
  tab.canUndo = payload.status.can_undo;
  tab.canRedo = payload.status.can_redo;
  tab.pageCount = payload.status.page_count;
  tab.metrics = payload.metrics;
  tab.anyStripSliced = payload.metrics.some((m) => m.is_strip_sliced);
  tab.currentPage = Math.max(0, Math.min(tab.currentPage, Math.max(0, payload.status.page_count - 1)));
  tab.splitPageIndex =
    tab.splitPageIndex !== null && tab.splitPageIndex < payload.status.page_count
      ? tab.splitPageIndex
      : null;
  tab.searchResults = [];
  tab.activeSearchMatchIndex = 0;
  tab.searchTruncated = false;
  tab.searchTotalDocChars = 0;
  tab.searchUnicodeErrorRatio = 0;
  tab.searchHasLegacyEncoding = false;
  tab.versionBump += 1;
}

export function applySaveStatusToTab(
  tab: DocumentTabState,
  status: DocMutationStatus,
  newPath?: string,
): void {
  tab.isDirty = status.is_dirty;
  tab.canUndo = status.can_undo;
  tab.canRedo = status.can_redo;
  tab.pageCount = status.page_count;
  if (newPath) {
    tab.path = newPath;
    tab.title = basenameFromPath(newPath);
  }
}

export function omitTabRecord<T>(record: TabRecordMap<T>, tabId: string): TabRecordMap<T> {
  if (!(tabId in record)) return record;
  const next = { ...record };
  delete next[tabId];
  return next;
}

export function buildFormUpdatesFromDraft(
  draftMap: FormFieldDraftMap | undefined,
): FormFieldUpdate[] {
  if (!draftMap) return [];
  return Object.entries(draftMap).map(([name, entry]) => ({
    name,
    value: entry.value,
    checked: entry.checked,
  }));
}

export function mergeFormFieldsIntoDraft(
  existing: FormFieldDraftMap | undefined,
  fields: FormFieldInfo[],
): FormFieldDraftMap {
  const next: FormFieldDraftMap = existing ? { ...existing } : {};
  for (const field of fields) {
    if (existing && field.name in existing) {
      continue;
    }
    if (field.kind === 'Radio') {
      if (!(field.name in next) || field.checked) {
        next[field.name] = {
          value: field.checked ? field.value : '',
          checked: field.checked,
        };
      }
      continue;
    }
    if (!(field.name in next)) {
      next[field.name] = { value: field.value, checked: field.checked };
    }
  }
  return next;
}

export function buildRecoveryDraftPayload(
  tabs: DocumentTabState[],
  activePath: string | null,
  theme: ThemeMode,
): RecoveryDraft {
  return {
    tabs: tabs
      .filter((t) => !t.path.startsWith('preview://'))
      .map((t) => ({
        path: t.path,
        title: t.title,
        page_index: t.currentPage,
        zoom: t.zoom,
        rotation: t.viewRotation,
      })),
    active_path: activePath,
    theme,
  };
}

export function rgbTupleToHex(rgb: [number, number, number]): string {
  return (
    '#' +
    rgb.map((c) => Math.max(0, Math.min(255, c)).toString(16).padStart(2, '0')).join('')
  );
}

export function hexToRgbTuple(hex: string): [number, number, number] {
  const clean = hex.replace('#', '');
  if (clean.length !== 6) return [24, 24, 28];
  const r = Number.parseInt(clean.slice(0, 2), 16);
  const g = Number.parseInt(clean.slice(2, 4), 16);
  const b = Number.parseInt(clean.slice(4, 6), 16);
  return [
    Number.isFinite(r) ? r : 24,
    Number.isFinite(g) ? g : 24,
    Number.isFinite(b) ? b : 28,
  ];
}

export function makeManualEditBlock(
  pageIndex: number,
  rect: PdfRect,
  pageBox: PdfRect,
  backdrop: EditBackdropKind = 'VectorDigital',
): EditableTextBlock {
  const span = Math.max(10, rect.top - rect.bottom);
  const fontPt = Math.max(8, Math.min(36, Math.round(span * 0.72)));
  return {
    block_id: `manual-${pageIndex}-${Date.now()}`,
    page_index: pageIndex,
    rect,
    max_right_pt: Math.max(rect.right, pageBox.right - 16),
    max_bottom_pt: Math.min(rect.bottom, pageBox.bottom + 16),
    text: '',
    font_family: 'Arial',
    font_size_pt: fontPt,
    line_height_pt: fontPt * 1.2,
    is_bold: false,
    is_italic: false,
    is_serif: false,
    is_monospace: false,
    text_color_rgb: [24, 24, 28],
    sampled_bg_rgb: [255, 255, 255],
    angle_deg: 0,
    backdrop,
    source_object_indices: [],
  };
}

export function findOverlappingEditBlock(
  blocks: EditableTextBlock[],
  target: PdfRect,
): EditableTextBlock | null {
  let best: EditableTextBlock | null = null;
  let bestArea = 0;
  for (const blk of blocks) {
    const ix0 = Math.max(target.left, blk.rect.left);
    const iy0 = Math.max(target.bottom, blk.rect.bottom);
    const ix1 = Math.min(target.right, blk.rect.right);
    const iy1 = Math.min(target.top, blk.rect.top);
    if (ix1 > ix0 && iy1 > iy0) {
      const area = (ix1 - ix0) * (iy1 - iy0);
      if (area > bestArea) {
        bestArea = area;
        best = blk;
      }
    }
  }
  return best;
}

export function buildTextEditCommit(
  blk: EditableTextBlock,
  newText: string,
  fontFamily: string,
  fontSizePt: number,
  isBold: boolean,
  isItalic: boolean,
  colorHex: string,
  textAlign: 'left' | 'center' | 'right' = 'left',
): TextEditCommit {
  const lower = fontFamily.toLowerCase();
  let origRect = blk.rect;
  if (textAlign !== 'left' && blk.source_object_indices.length === 0 && !blk.text && newText.trim()) {
    const firstLine = newText.split('\n').reduce((a, b) => (b.length > a.length ? b : a), '');
    const estWidth = Math.min(
      Math.max(12, blk.max_right_pt - blk.rect.left),
      Math.max(12, firstLine.length * fontSizePt * 0.52),
    );
    const boxRight = Math.max(blk.rect.right, blk.max_right_pt);
    const avail = Math.max(0, boxRight - blk.rect.left - estWidth);
    const offset = textAlign === 'center' ? avail * 0.5 : avail;
    origRect = { ...blk.rect, left: blk.rect.left + offset };
  }
  return {
    page_index: blk.page_index,
    orig_rect: origRect,
    max_right_pt: blk.max_right_pt,
    max_bottom_pt: blk.max_bottom_pt,
    new_text: newText,
    font_family: fontFamily,
    font_size_pt: fontSizePt,
    is_bold: isBold,
    is_italic: isItalic,
    is_serif: lower.includes('times') || lower.includes('serif'),
    is_monospace: lower.includes('courier') || lower.includes('mono'),
    text_color_rgb: hexToRgbTuple(colorHex),
    angle_deg: blk.angle_deg ?? 0,
    preserve_sampled_ink:
      blk.backdrop !== 'VectorDigital' &&
      colorHex.toLowerCase() === rgbTupleToHex(blk.text_color_rgb).toLowerCase(),
    backdrop: blk.backdrop,
    source_object_indices: blk.source_object_indices,
  };
}

export function buildQuickAnnotationSpec(
  kind: 'Highlight' | 'Underline' | 'StickyNote',
  pageIdx: number,
  mediaBox: PdfRect,
  colorRgb: [number, number, number],
  author: string,
  contents: string,
  r?: PdfRect,
) {
  const rect: [number, number, number, number] = r
    ? [r.left, r.bottom, r.right, r.top]
    : [mediaBox.left + 72, mediaBox.top - 140, mediaBox.left + 260, mediaBox.top - 120];
  return {
    page_index: pageIdx,
    kind,
    rect,
    color_rgb: kind === 'StickyNote' ? ([245, 158, 11] as [number, number, number]) : colorRgb,
    opacity: kind === 'Highlight' ? 0.42 : 1.0,
    contents: contents.slice(0, 220),
    author,
  };
}
