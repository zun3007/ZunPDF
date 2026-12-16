import { invoke } from '@tauri-apps/api/core';
import { IS_TAURI_BRIDGE, isPreviewDoc } from './ipc';
import {
  previewApplyInlineTextEdit,
  previewInspectEditableBlocks,
  previewListDocFormFields,
  previewPageLinks,
  previewRedoDocument,
  previewSaveDocument,
  previewSearchV2,
  previewStageMutation,
  previewUndoDocument,
} from './preview_mock';
import type {
  AnnotationSpec,
  DocMutationStatus,
  EditMutationPayload,
  EditableTextBlock,
  FormFieldInfo,
  FormFieldUpdate,
  FormFillReport,
  PageOpSpec,
  PdfLinkRegion,
  SearchDocumentResponse,
  TextEditCommit,
} from './types';

function useTauriDoc(docId: number): boolean {
  return IS_TAURI_BRIDGE && !isPreviewDoc(docId);
}

export async function searchDocumentV2(
  docId: number,
  query: string,
  matchCase = false,
  matchDiacritics = true,
): Promise<SearchDocumentResponse> {
  if (useTauriDoc(docId)) {
    return invoke<SearchDocumentResponse>('search_document_v2', {
      docId,
      query,
      matchCase,
      matchDiacritics,
    });
  }
  return previewSearchV2(docId, query, matchCase, matchDiacritics);
}

export async function extractPageLinks(
  docId: number,
  pageIndex: number,
): Promise<PdfLinkRegion[]> {
  if (useTauriDoc(docId)) {
    return invoke<PdfLinkRegion[]>('extract_page_links_cmd', { docId, pageIndex });
  }
  return previewPageLinks(docId, pageIndex);
}

export async function inspectEditableBlocks(
  docId: number,
  pageIndex: number,
): Promise<EditableTextBlock[]> {
  if (useTauriDoc(docId)) {
    return invoke<EditableTextBlock[]>('inspect_editable_blocks_cmd', { docId, pageIndex });
  }
  return previewInspectEditableBlocks(docId, pageIndex);
}

export async function ocrPageEditableBlocks(
  docId: number,
  pageIndex: number,
): Promise<EditableTextBlock[]> {
  if (useTauriDoc(docId)) {
    return invoke<EditableTextBlock[]>('ocr_page_editable_blocks_cmd', { docId, pageIndex });
  }
  return previewInspectEditableBlocks(docId, pageIndex);
}

export async function applyInlineTextEdit(
  docId: number,
  commit: TextEditCommit,
): Promise<EditMutationPayload> {
  if (useTauriDoc(docId)) {
    return invoke<EditMutationPayload>('apply_inline_text_edit_cmd', { docId, commit });
  }
  return previewApplyInlineTextEdit(docId, commit);
}

export async function stageAnnotations(
  docId: number,
  specs: AnnotationSpec[],
): Promise<EditMutationPayload> {
  if (useTauriDoc(docId)) {
    return invoke<EditMutationPayload>('stage_annotations_cmd', { docId, specs });
  }
  return previewStageMutation(docId);
}

export async function stageStampBytes(
  docId: number,
  pageIndex: number,
  stampPng: Uint8Array,
  rectPt: [number, number, number, number],
  totalRotationDeg?: number,
): Promise<EditMutationPayload> {
  if (useTauriDoc(docId)) {
    return invoke<EditMutationPayload>('stage_stamp_bytes_cmd', {
      docId,
      pageIndex,
      stampPng: Array.from(stampPng),
      rectPt,
      totalRotationDeg: totalRotationDeg ?? null,
    });
  }
  return previewStageMutation(docId);
}

export async function stageFormFields(
  docId: number,
  updates: FormFieldUpdate[],
  flatten = false,
): Promise<EditMutationPayload> {
  if (useTauriDoc(docId)) {
    return invoke<EditMutationPayload>('stage_form_fields_cmd', {
      docId,
      updates,
      flatten,
    });
  }
  return previewStageMutation(docId);
}

export async function stageOrganize(
  docId: number,
  ops: PageOpSpec[],
): Promise<EditMutationPayload> {
  if (useTauriDoc(docId)) {
    return invoke<EditMutationPayload>('stage_organize_cmd', { docId, ops });
  }
  return previewStageMutation(docId);
}

export async function exportStagedOrganize(
  docId: number,
  ops: PageOpSpec[],
  outputPath: string,
): Promise<number> {
  if (useTauriDoc(docId)) {
    return invoke<number>('export_staged_organize_cmd', { docId, ops, outputPath });
  }
  return ops.length;
}

export async function exportStagedForms(
  docId: number,
  updates: FormFieldUpdate[],
  flatten: boolean,
  outputPath: string,
): Promise<FormFillReport> {
  if (useTauriDoc(docId)) {
    return invoke<FormFillReport>('export_staged_forms_cmd', {
      docId,
      updates,
      flatten,
      outputPath,
    });
  }
  return { output_path: outputPath, fields_updated: updates.length, flattened: flatten };
}

export async function listDocFormFields(docId: number): Promise<FormFieldInfo[]> {
  if (useTauriDoc(docId)) {
    return invoke<FormFieldInfo[]>('list_doc_form_fields_cmd', { docId });
  }
  return previewListDocFormFields(docId);
}

export async function undoDocument(docId: number): Promise<EditMutationPayload> {
  if (useTauriDoc(docId)) {
    return invoke<EditMutationPayload>('undo_document_cmd', { docId });
  }
  return previewUndoDocument(docId);
}

export async function redoDocument(docId: number): Promise<EditMutationPayload> {
  if (useTauriDoc(docId)) {
    return invoke<EditMutationPayload>('redo_document_cmd', { docId });
  }
  return previewRedoDocument(docId);
}

export async function saveDocument(
  docId: number,
  outputPath: string | null = null,
): Promise<DocMutationStatus> {
  if (useTauriDoc(docId)) {
    return invoke<DocMutationStatus>('save_document_cmd', {
      docId,
      outputPath,
    });
  }
  return previewSaveDocument(docId);
}

export async function detectScannedPages(
  path: string,
  password: string | null = null,
  docId?: number,
): Promise<number[]> {
  if (IS_TAURI_BRIDGE && !path.startsWith('preview://') && (docId === undefined || !isPreviewDoc(docId))) {
    return invoke<number[]>('detect_scanned_pages_cmd', {
      path,
      password,
      docId: docId ?? null,
    });
  }
  return path.includes('pharmedic') ? [0, 1, 2] : [];
}
