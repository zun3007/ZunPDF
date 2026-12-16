import { invoke } from '@tauri-apps/api/core';
import {
  previewCloseDocument,
  previewOpenDocument,
  previewPrintCount,
  previewRenderPageBitmap,
  previewSearch,
  previewTextSpans,
  previewToggleLayer,
} from './preview_mock';
import type {
  OcgLayer,
  OpenDocumentPayload,
  PdfRect,
  PrintOptions,
  PrinterInfo,
  RecoveryDraft,
  SearchMatch,
  TextSpan,
} from './types';

export const IS_TAURI_BRIDGE =
  typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
const previewDocIds = new Set<number>();

export function isPreviewDoc(docId: number): boolean {
  return previewDocIds.has(docId);
}

export interface DecodedRgbaBitmap {
  bitmap: ImageBitmap;
  width: number;
  height: number;
}

export type BinaryIpcPayload = ArrayBuffer | ArrayBufferView | number[];

function normalizeBinaryBuffer(raw: BinaryIpcPayload): ArrayBuffer {
  if (raw instanceof ArrayBuffer) return raw;
  if (ArrayBuffer.isView(raw)) {
    const copy = new Uint8Array(raw.byteLength);
    copy.set(new Uint8Array(raw.buffer, raw.byteOffset, raw.byteLength));
    return copy.buffer;
  }
  if (Array.isArray(raw)) {
    return Uint8Array.from(raw).buffer;
  }
  throw new Error('Unsupported binary IPC payload type');
}

/** Decode 12-byte LE `(width, height, stride)` + raw RGBA into an offscreen `ImageBitmap`. */
export async function decodeRgbaIpcPacket(raw: BinaryIpcPayload): Promise<DecodedRgbaBitmap> {
  const buffer = normalizeBinaryBuffer(raw);
  if (buffer.byteLength < 12) {
    throw new Error('Invalid RGBA packet shorter than 12-byte header');
  }
  const view = new DataView(buffer);
  const width = view.getUint32(0, true);
  const height = view.getUint32(4, true);
  const stride = view.getUint32(8, true);
  const rowBytes = width * 4;
  const expected = stride * height;
  if (width === 0 || height === 0 || stride < rowBytes || buffer.byteLength - 12 !== expected) {
    throw new Error(`Invalid RGBA buffer dimensions ${width}x${height} stride=${stride}`);
  }
  let rgba: Uint8ClampedArray<ArrayBuffer>;
  if (stride === rowBytes) {
    rgba = new Uint8ClampedArray(buffer, 12, expected);
  } else {
    const tight = new Uint8ClampedArray(rowBytes * height);
    const src = new Uint8Array(buffer, 12, expected);
    for (let row = 0; row < height; row += 1) {
      const start = row * stride;
      tight.set(src.subarray(start, start + rowBytes), row * rowBytes);
    }
    rgba = tight;
  }
  const imageData = new ImageData(rgba, width, height);
  const bitmap = await createImageBitmap(imageData);
  return { bitmap, width, height };
}

export async function openDocument(path: string, password?: string): Promise<OpenDocumentPayload> {
  if (IS_TAURI_BRIDGE && !path.startsWith('preview://')) {
    return invoke<OpenDocumentPayload>('open_document', { path, password: password ?? null });
  }
  const opened = previewOpenDocument(path);
  previewDocIds.add(opened.doc_id);
  return opened;
}

export async function closeDocument(docId: number): Promise<void> {
  if (IS_TAURI_BRIDGE && !previewDocIds.has(docId)) {
    await invoke('close_document', { docId });
    return;
  }
  previewDocIds.delete(docId);
  previewCloseDocument(docId);
}

export async function renderPageBitmap(
  docId: number,
  pageIndex: number,
  dpi: number,
  priority = 2,
): Promise<DecodedRgbaBitmap> {
  if (IS_TAURI_BRIDGE && !previewDocIds.has(docId)) {
    const raw = await invoke<BinaryIpcPayload>('render_page_rgba', {
      docId,
      pageIndex,
      dpi,
      priority,
    });
    return decodeRgbaIpcPacket(raw);
  }
  return previewRenderPageBitmap(docId, pageIndex, dpi);
}

export async function cancelStaleRenders(
  docId: number,
  minPage: number,
  maxPage: number,
): Promise<void> {
  if (IS_TAURI_BRIDGE && !previewDocIds.has(docId)) {
    await invoke('cancel_stale_renders_cmd', { docId, minPage, maxPage }).catch(() => undefined);
  }
}

export async function saveRecoveryDraft(draft: RecoveryDraft): Promise<void> {
  if (IS_TAURI_BRIDGE) {
    await invoke('save_recovery_draft', { draft }).catch(() => undefined);
    return;
  }
  try {
    localStorage.setItem('zunpdf-recovery-draft', JSON.stringify(draft));
  } catch {
    // Ignore browser quota limits.
  }
}

export async function loadRecoveryDraft(): Promise<RecoveryDraft | null> {
  if (IS_TAURI_BRIDGE) {
    return invoke<RecoveryDraft | null>('load_recovery_draft').catch(() => null);
  }
  try {
    const raw = localStorage.getItem('zunpdf-recovery-draft');
    return raw ? (JSON.parse(raw) as RecoveryDraft) : null;
  } catch {
    return null;
  }
}

export async function extractTextSpans(docId: number, pageIndex: number): Promise<TextSpan[]> {
  if (IS_TAURI_BRIDGE && !previewDocIds.has(docId)) {
    return invoke<TextSpan[]>('extract_text_spans', { docId, pageIndex });
  }
  return previewTextSpans(docId, pageIndex);
}

export async function extractTableTsv(
  docId: number,
  pageIndex: number,
  rect?: PdfRect,
): Promise<string> {
  if (IS_TAURI_BRIDGE && !previewDocIds.has(docId)) {
    return invoke<string>('extract_table_tsv', { docId, pageIndex, rect: rect ?? null });
  }
  return [
    'STT\tHạng mục công việc\tSố lượng\tThành tiền (VNĐ)',
    '1\tGiấy in A4 Double A 80gsm\t20 thùng\t14.500.000',
    '2\tBảo trì hệ thống PCCC tầng 3\t1 gói\t8.200.000',
    '3\tMực in laser chính hãng\t6 hộp\t4.800.000',
  ].join('\n');
}

export async function searchDocument(
  docId: number,
  query: string,
  matchCase = false,
): Promise<SearchMatch[]> {
  if (IS_TAURI_BRIDGE && !previewDocIds.has(docId)) {
    return invoke<SearchMatch[]>('search_document', { docId, query, matchCase });
  }
  return previewSearch(docId, query);
}

export async function toggleOcgLayer(
  docId: number,
  objNum: number,
  objGen: number,
  visible: boolean,
): Promise<OcgLayer[]> {
  if (IS_TAURI_BRIDGE && !previewDocIds.has(docId)) {
    return invoke<OcgLayer[]>('toggle_ocg_layer', { docId, objNum, objGen, visible });
  }
  return previewToggleLayer(docId, objNum, objGen, visible);
}

export async function listPrinters(): Promise<PrinterInfo[]> {
  if (IS_TAURI_BRIDGE) {
    return invoke<PrinterInfo[]>('list_printers');
  }
  return [
    { name: 'Microsoft Print to PDF', is_default: true, status: 'ready' },
    { name: 'Canon LBP2900 — Phòng Kế toán', is_default: false, status: 'ready' },
  ];
}

export async function printDocument(docId: number, options: PrintOptions): Promise<number> {
  if (IS_TAURI_BRIDGE && !previewDocIds.has(docId)) {
    return invoke<number>('print_document', { docId, options });
  }
  return previewPrintCount(options);
}

export async function openDefaultAppsSettings(): Promise<void> {
  if (IS_TAURI_BRIDGE) {
    await invoke('open_default_apps_settings');
  }
}

export async function getInitialFiles(): Promise<string[]> {
  if (IS_TAURI_BRIDGE) {
    return invoke<string[]>('get_initial_files');
  }
  return [];
}

export async function pickPdfFilesDialog(): Promise<string[]> {
  if (IS_TAURI_BRIDGE) {
    const { open } = await import('@tauri-apps/plugin-dialog');
    const selected = await open({
      multiple: true,
      filters: [{ name: 'PDF Documents', extensions: ['pdf'] }],
    });
    if (!selected) return [];
    return Array.isArray(selected) ? selected : [selected];
  }
  return ['preview://contract-2026.pdf'];
}

export async function getTrayWarmPreference(): Promise<boolean> {
  if (IS_TAURI_BRIDGE) {
    return invoke<boolean>('get_tray_preference');
  }
  return true;
}

export async function setTrayWarmPreference(enabled: boolean): Promise<void> {
  if (IS_TAURI_BRIDGE) {
    await invoke('set_tray_preference', { enabled });
  }
}

export async function mergeDocuments(inputs: string[], output: string): Promise<void> {
  if (!IS_TAURI_BRIDGE || inputs.some((p) => p.startsWith('preview://')) || output.startsWith('preview://')) {
    return;
  }
  await invoke('merge_documents', { inputs, output });
}

export async function mergeDocumentsInteractive(): Promise<string | null> {
  if (!IS_TAURI_BRIDGE) return null;
  const { open, save } = await import('@tauri-apps/plugin-dialog');
  const selected = await open({
    multiple: true,
    filters: [{ name: 'PDF Documents', extensions: ['pdf'] }],
  });
  if (!selected) return null;
  const inputs = Array.isArray(selected) ? selected : [selected];
  if (inputs.length < 2) return null;
  const outPath = await save({
    defaultPath: 'merged.pdf',
    filters: [{ name: 'PDF Documents', extensions: ['pdf'] }],
  });
  if (!outPath) return null;
  await invoke('merge_documents', { inputs, output: outPath });
  return outPath;
}

export async function splitFirstPageInteractive(inputPath: string): Promise<string | null> {
  if (!IS_TAURI_BRIDGE) return null;
  const { save } = await import('@tauri-apps/plugin-dialog');
  const outPath = await save({
    defaultPath: 'extracted-page-1.pdf',
    filters: [{ name: 'PDF Documents', extensions: ['pdf'] }],
  });
  if (!outPath) return null;
  await invoke<number>('split_document', {
    input: inputPath,
    password: null,
    pageRanges: '1',
    output: outPath,
  });
  return outPath;
}

export async function minimizeWindow(): Promise<void> {
  if (IS_TAURI_BRIDGE) {
    const { getCurrentWindow } = await import('@tauri-apps/api/window');
    await getCurrentWindow().minimize();
  }
}

export async function toggleMaximizeWindow(): Promise<void> {
  if (IS_TAURI_BRIDGE) {
    const { getCurrentWindow } = await import('@tauri-apps/api/window');
    await getCurrentWindow().toggleMaximize();
  }
}

let windowCloseGuard: (() => Promise<boolean> | boolean) | null = null;

export function setWindowCloseGuard(fn: (() => Promise<boolean> | boolean) | null): void {
  windowCloseGuard = fn;
}

export async function closeMainWindow(): Promise<void> {
  if (windowCloseGuard && !(await windowCloseGuard())) return;
  if (IS_TAURI_BRIDGE) {
    const { getCurrentWindow } = await import('@tauri-apps/api/window');
    await getCurrentWindow().close();
  }
}
