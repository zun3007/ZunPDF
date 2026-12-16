import { invoke } from '@tauri-apps/api/core';
import { IS_TAURI_BRIDGE, isPreviewDoc } from './ipc';
import { previewStageMutation } from './preview_mock';
import type {
  AddonStatus,
  AnnotationMutationRequest,
  CompressOptions,
  EditMutationPayload,
  ExtractedAttachmentPayload,
  OcrCacheStats,
  PageAnnotationItem,
  PageNumberOptions,
  ProtectOptions,
  RedactionRegion,
  WalRecoveryEntry,
  WatermarkOptions,
} from './types';

function useTauriDoc(docId: number): boolean {
  return IS_TAURI_BRIDGE && !isPreviewDoc(docId);
}

const PREVIEW_FONTS = [
  'Arial',
  'Calibri',
  'Cambria',
  'Consolas',
  'Courier New',
  'Georgia',
  'Segoe UI',
  'Tahoma',
  'Times New Roman',
  'Verdana',
];

export async function stageWatermark(
  docId: number,
  options: WatermarkOptions,
): Promise<EditMutationPayload> {
  if (useTauriDoc(docId)) {
    return invoke<EditMutationPayload>('stage_watermark_cmd', { docId, options });
  }
  return previewStageMutation(docId);
}

export async function stagePageNumbers(
  docId: number,
  options: PageNumberOptions,
): Promise<EditMutationPayload> {
  if (useTauriDoc(docId)) {
    return invoke<EditMutationPayload>('stage_page_numbers_cmd', { docId, options });
  }
  return previewStageMutation(docId);
}

export async function stageRedactions(
  docId: number,
  regions: RedactionRegion[],
): Promise<EditMutationPayload> {
  if (useTauriDoc(docId)) {
    return invoke<EditMutationPayload>('stage_redactions_cmd', { docId, regions });
  }
  return previewStageMutation(docId);
}

export async function stageCompress(
  docId: number,
  options: CompressOptions,
): Promise<EditMutationPayload> {
  if (useTauriDoc(docId)) {
    return invoke<EditMutationPayload>('stage_compress_cmd', { docId, options });
  }
  return previewStageMutation(docId);
}

export async function stageProtectPdf(
  docId: number,
  options: ProtectOptions,
): Promise<EditMutationPayload> {
  if (useTauriDoc(docId)) {
    return invoke<EditMutationPayload>('stage_protect_pdf_cmd', { docId, options });
  }
  return previewStageMutation(docId);
}

export async function stageUnlockPdf(docId: number): Promise<EditMutationPayload> {
  if (useTauriDoc(docId)) {
    return invoke<EditMutationPayload>('stage_unlock_pdf_cmd', { docId });
  }
  return previewStageMutation(docId);
}

export async function stageDeskewPage(
  docId: number,
  pageIndex: number,
  skewDeg: number | null = null,
): Promise<EditMutationPayload> {
  if (useTauriDoc(docId)) {
    return invoke<EditMutationPayload>('stage_deskew_page_cmd', { docId, pageIndex, skewDeg });
  }
  return previewStageMutation(docId);
}

export async function listPageAnnotations(
  docId: number,
  pageIndex: number,
): Promise<PageAnnotationItem[]> {
  if (useTauriDoc(docId)) {
    return invoke<PageAnnotationItem[]>('list_page_annotations_cmd', { docId, pageIndex });
  }
  return [];
}

export async function mutateAnnotation(
  docId: number,
  request: AnnotationMutationRequest,
): Promise<EditMutationPayload> {
  if (useTauriDoc(docId)) {
    return invoke<EditMutationPayload>('mutate_annotation_cmd', { docId, request });
  }
  return previewStageMutation(docId);
}

export async function extractAttachment(params: {
  docId?: number | null;
  path?: string | null;
  password?: string | null;
  index?: number | null;
  name?: string | null;
  outputPath?: string | null;
}): Promise<ExtractedAttachmentPayload> {
  const { docId = null, path = null, password = null, index = null, name = null, outputPath = null } = params;
  if (IS_TAURI_BRIDGE && (docId === null || !isPreviewDoc(docId)) && !path?.startsWith('preview://')) {
    return invoke<ExtractedAttachmentPayload>('extract_attachment_cmd', {
      docId,
      path,
      password,
      index,
      name,
      outputPath,
    });
  }
  const attName = name || 'invoice.xml';
  return {
    name: attName,
    mimeType: attName.toLowerCase().endsWith('.xml') ? 'application/xml' : 'application/octet-stream',
    sizeBytes: 512,
    savedPath: outputPath,
    bytesBase64: outputPath ? null : btoa('<?xml version="1.0" encoding="UTF-8"?><Invoice/>'),
  };
}

export async function listSystemFonts(): Promise<string[]> {
  if (IS_TAURI_BRIDGE) {
    return invoke<string[]>('list_system_fonts_cmd');
  }
  return PREVIEW_FONTS;
}

export async function renderPreviewPng(
  docId: number,
  pageIndex: number,
  dpi: number | null = null,
): Promise<Uint8Array> {
  if (useTauriDoc(docId)) {
    const raw = await invoke<ArrayBuffer | Uint8Array | number[]>('render_preview_png_cmd', {
      docId,
      pageIndex,
      dpi,
    });
    if (raw instanceof Uint8Array) return raw;
    if (raw instanceof ArrayBuffer) return new Uint8Array(raw);
    return Uint8Array.from(raw);
  }
  return new Uint8Array();
}

export async function renderPagePreviewDataUrl(
  docId: number,
  pageIndex: number,
  dpi: number | null = null,
): Promise<string> {
  if (useTauriDoc(docId)) {
    return invoke<string>('render_page_preview_data_url_cmd', { docId, pageIndex, dpi });
  }
  return '';
}

export async function syncDocWal(docId: number): Promise<string> {
  if (useTauriDoc(docId)) {
    return invoke<string>('sync_doc_wal_cmd', { docId });
  }
  return '';
}

export async function restoreDocWal(docId: number): Promise<EditMutationPayload | null> {
  if (useTauriDoc(docId)) {
    return invoke<EditMutationPayload | null>('restore_doc_wal_cmd', { docId });
  }
  return null;
}

export async function discardDocWal(
  docId: number | null = null,
  path: string | null = null,
): Promise<void> {
  if (IS_TAURI_BRIDGE && (docId === null || !isPreviewDoc(docId))) {
    await invoke('discard_doc_wal_cmd', { docId, path });
  }
}

export async function listWalRecoveries(
  candidatePaths: string[] | null = null,
): Promise<WalRecoveryEntry[]> {
  if (IS_TAURI_BRIDGE) {
    return invoke<WalRecoveryEntry[]>('list_wal_recoveries_cmd', { candidatePaths });
  }
  return [];
}

export async function isDefaultPdfHandler(): Promise<boolean> {
  if (IS_TAURI_BRIDGE) {
    return invoke<boolean>('is_default_pdf_handler_cmd');
  }
  return true;
}

export async function openDefaultPdfPicker(): Promise<void> {
  if (IS_TAURI_BRIDGE) {
    await invoke('open_default_pdf_picker_cmd');
  }
}

export async function scheduleLiveAutoOcr(
  docId: number,
  currentPage: number,
  force = false,
): Promise<void> {
  if (useTauriDoc(docId)) {
    await invoke('schedule_live_auto_ocr_cmd', { docId, currentPage, force });
  }
}

export async function reprioritizeOcr(docId: number, currentPage: number): Promise<void> {
  if (useTauriDoc(docId)) {
    await invoke('reprioritize_ocr_cmd', { docId, currentPage });
  }
}

export async function cancelDocOcr(docId: number): Promise<void> {
  if (useTauriDoc(docId)) {
    await invoke('cancel_doc_ocr_cmd', { docId });
  }
}

export async function ensureOcrPack(): Promise<AddonStatus> {
  if (IS_TAURI_BRIDGE) {
    return invoke<AddonStatus>('ensure_ocr_pack_cmd');
  }
  return {
    id: 'OcrVietnamesePack',
    installed: true,
    size_mb: 57.4,
    install_dir: '%LOCALAPPDATA%/ZunPDF/addons/ocr',
    missing_files: [],
    active_note: 'Sẵn sàng nhận dạng văn bản tiếng Việt.',
  };
}

export async function getOcrCacheStats(): Promise<OcrCacheStats> {
  if (IS_TAURI_BRIDGE) {
    return invoke<OcrCacheStats>('get_ocr_cache_stats_cmd');
  }
  return {
    entryCount: 0,
    totalBytes: 0,
    totalMb: 0,
    maxMb: 128,
    cacheDir: '%LOCALAPPDATA%/ZunPDF/ocr-cache',
  };
}

export async function clearOcrCache(): Promise<void> {
  if (IS_TAURI_BRIDGE) {
    await invoke('clear_ocr_cache_cmd');
  }
}

export function sanitizeExternalUrl(rawUrl: string | null | undefined): string | null {
  if (!rawUrl) return null;
  const cleaned = rawUrl.replace(/[\u0000-\u001f\u007f]/g, '').trim();
  if (!/^(https?:\/\/|mailto:)/i.test(cleaned)) return null;
  return cleaned;
}

export async function openExternalSafeUrl(rawUrl: string): Promise<boolean> {
  const safe = sanitizeExternalUrl(rawUrl);
  if (!safe) return false;
  if (IS_TAURI_BRIDGE) {
    const { openUrl } = await import('@tauri-apps/plugin-opener');
    await openUrl(safe);
    return true;
  }
  window.open(safe, '_blank', 'noopener,noreferrer');
  return true;
}
