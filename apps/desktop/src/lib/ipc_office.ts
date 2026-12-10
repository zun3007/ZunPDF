import { invoke } from '@tauri-apps/api/core';
import { IS_TAURI_BRIDGE, decodeRgbaIpcPacket, type DecodedRgbaBitmap } from './ipc';
import type {
  AnnotationReceipt,
  AnnotationSpec,
  CompareReport,
  CompressOptions,
  CompressReport,
  FormFieldInfo,
  FormFieldUpdate,
  FormFillReport,
  PageNumberOptions,
  PageOpSpec,
  ProtectOptions,
  RedactionReceipt,
  RedactionRegion,
  StampPlacement,
  WatermarkOptions,
} from './types';

export async function pickSavePdfDialog(defaultName: string): Promise<string | null> {
  if (!IS_TAURI_BRIDGE) return `preview://${defaultName}`;
  const { save } = await import('@tauri-apps/plugin-dialog');
  return save({
    defaultPath: defaultName,
    filters: [{ name: 'PDF Documents', extensions: ['pdf'] }],
  });
}

export async function pickImageFilesDialog(multiple = true): Promise<string[]> {
  if (!IS_TAURI_BRIDGE) return ['preview://stamp-seal.png'];
  try {
    const { open } = await import('@tauri-apps/plugin-dialog');
    const picked = await open({
      multiple,
      filters: [{ name: 'Images', extensions: ['png', 'jpg', 'jpeg', 'bmp', 'webp'] }],
    });
    if (!picked) return [];
    return Array.isArray(picked) ? picked : [picked];
  } catch {
    return [];
  }
}

export async function compressDocument(
  input: string,
  options: CompressOptions,
  output: string,
  password: string | null = null,
): Promise<CompressReport> {
  if (IS_TAURI_BRIDGE && !input.startsWith('preview://')) {
    return invoke<CompressReport>('compress_document', {
      input,
      password,
      options,
      output,
    });
  }
  const orig = input.includes('pharmedic') ? 36.53 : 2.84;
  const factor =
    options.preset === 'EmailSmallest' ? 0.19 : options.preset === 'Balanced' ? 0.25 : 0.42;
  const compressed = Number((orig * factor).toFixed(2));
  return {
    original_mb: orig,
    compressed_mb: compressed,
    reduction_pct: Number((((orig - compressed) / orig) * 100).toFixed(1)),
    pages_total: input.includes('pharmedic') ? 27 : 4,
    pages_stitched_indexed: input.includes('pharmedic') ? 27 : 0,
    pages_jpeg_recompressed: 0,
    duplicate_streams_removed: 4,
    min_patch_ssim: 0.96,
    preserved_vector_text: !input.includes('pharmedic'),
  };
}

export async function redactDocument(
  input: string,
  regions: RedactionRegion[],
  output: string,
  password: string | null = null,
): Promise<RedactionReceipt> {
  if (IS_TAURI_BRIDGE && !input.startsWith('preview://')) {
    return invoke<RedactionReceipt>('redact_document', {
      input,
      password,
      regions,
      output,
    });
  }
  const pages = new Set(regions.map((r) => r.page_index)).size;
  return {
    output_path: output,
    sha256_hex: 'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855',
    pages_redacted: pages,
    regions_applied: regions.length,
    verified_zero_text: true,
    verified_zero_pixel_leak: true,
    metadata_scrubbed: true,
  };
}

export async function organizeDocument(
  input: string,
  ops: PageOpSpec[],
  output: string,
  password: string | null = null,
): Promise<number> {
  if (IS_TAURI_BRIDGE && !input.startsWith('preview://')) {
    return invoke<number>('organize_document', { input, password, ops, output });
  }
  return ops.length;
}

export async function imagesToPdf(images: string[], output: string): Promise<number> {
  if (IS_TAURI_BRIDGE) {
    return invoke<number>('images_to_pdf_cmd', { images, output });
  }
  return images.length;
}

export async function imagesToTempPdf(images: string[]): Promise<string> {
  if (IS_TAURI_BRIDGE) {
    return invoke<string>('images_to_temp_pdf_cmd', { images });
  }
  return 'preview://inserted-images.pdf';
}

export async function cleanupTempPdf(path: string): Promise<void> {
  if (IS_TAURI_BRIDGE && !path.startsWith('preview://')) {
    await invoke('cleanup_temp_pdf_cmd', { path });
  }
}

export async function applyWatermark(
  input: string,
  options: WatermarkOptions,
  output: string,
  password: string | null = null,
): Promise<number> {
  if (IS_TAURI_BRIDGE && !input.startsWith('preview://')) {
    return invoke<number>('apply_watermark_cmd', { input, password, options, output });
  }
  return 4;
}

export async function applyPageNumbers(
  input: string,
  options: PageNumberOptions,
  output: string,
  password: string | null = null,
): Promise<number> {
  if (IS_TAURI_BRIDGE && !input.startsWith('preview://')) {
    return invoke<number>('apply_page_numbers_cmd', { input, password, options, output });
  }
  return 4;
}

export async function applyStampBytes(
  input: string,
  stampPngBytes: Uint8Array,
  placement: StampPlacement,
  output: string,
  password: string | null = null,
): Promise<void> {
  if (IS_TAURI_BRIDGE && !input.startsWith('preview://')) {
    await invoke('apply_stamp_bytes_cmd', {
      input,
      password,
      stampPngBytes: Array.from(stampPngBytes),
      placement,
      output,
    });
  }
}

export async function protectDocument(
  input: string,
  options: ProtectOptions,
  output: string,
  existingPassword: string | null = null,
): Promise<void> {
  if (IS_TAURI_BRIDGE && !input.startsWith('preview://')) {
    await invoke('protect_document', {
      input,
      existingPassword,
      options,
      output,
    });
  }
}

export async function unlockDocument(
  input: string,
  password: string,
  output: string,
): Promise<void> {
  if (IS_TAURI_BRIDGE && !input.startsWith('preview://')) {
    await invoke('unlock_document', { input, password, output });
  }
}

export async function compareDocuments(
  leftPath: string,
  rightPath: string,
  leftPassword: string | null = null,
  rightPassword: string | null = null,
): Promise<CompareReport> {
  if (
    IS_TAURI_BRIDGE &&
    !leftPath.startsWith('preview://') &&
    !rightPath.startsWith('preview://')
  ) {
    return invoke<CompareReport>('compare_documents_cmd', {
      leftPath,
      leftPassword,
      rightPath,
      rightPassword,
    });
  }
  return {
    left_pages: 4,
    right_pages: 4,
    changed_pages: 2,
    pages: [
      {
        page_index: 0,
        has_text_diff: true,
        visual_diff_pct: 4.8,
        added_lines: ['Điều 2.3 — Thanh toán trong vòng 07 ngày làm việc'],
        removed_lines: ['Điều 2.3 — Thanh toán trong vòng 15 ngày làm việc'],
      },
      { page_index: 1, has_text_diff: false, visual_diff_pct: 0.0, added_lines: [], removed_lines: [] },
      {
        page_index: 2,
        has_text_diff: true,
        visual_diff_pct: 3.1,
        added_lines: ['Đơn giá mực laser: 4.800.000 VNĐ'],
        removed_lines: ['Đơn giá mực laser: 4.200.000 VNĐ'],
      },
      { page_index: 3, has_text_diff: false, visual_diff_pct: 0.0, added_lines: [], removed_lines: [] },
    ],
  };
}

export async function renderCompareDiffBitmap(
  leftPath: string,
  rightPath: string,
  pageIndex: number,
  leftPassword: string | null = null,
  rightPassword: string | null = null,
): Promise<DecodedRgbaBitmap> {
  if (
    IS_TAURI_BRIDGE &&
    !leftPath.startsWith('preview://') &&
    !rightPath.startsWith('preview://')
  ) {
    const buf = await invoke<ArrayBuffer>('render_compare_diff_rgba', {
      leftPath,
      leftPassword,
      rightPath,
      rightPassword,
      pageIndex,
    });
    return decodeRgbaIpcPacket(buf);
  }
  const canvas = document.createElement('canvas');
  canvas.width = 794;
  canvas.height = 1123;
  const ctx = canvas.getContext('2d');
  if (ctx) {
    ctx.fillStyle = '#f8fafc';
    ctx.fillRect(0, 0, canvas.width, canvas.height);
    ctx.fillStyle = '#64748b';
    ctx.fillRect(60, 80, 674, 24);
    ctx.fillStyle = 'rgba(204, 48, 36, 0.85)';
    ctx.fillRect(60, 210 + pageIndex * 40, 460, 26);
    ctx.fillRect(60, 340, 320, 22);
  }
  const bitmap = await createImageBitmap(canvas);
  return { bitmap, width: canvas.width, height: canvas.height };
}

/** Clean paper-white background pixels directly in browser canvas so red seals stay crisp live. */
export async function cleanImageWhiteBackgroundDataUrl(
  fileOrDataUrl: File | string,
  removeWhiteBg: boolean,
  threshold = 235,
): Promise<{ dataUrl: string; width: number; height: number }> {
  const srcUrl =
    typeof fileOrDataUrl === 'string' ? fileOrDataUrl : await readFileAsDataUrl(fileOrDataUrl);
  const img = await loadHtmlImage(srcUrl);
  const canvas = document.createElement('canvas');
  canvas.width = img.naturalWidth || 240;
  canvas.height = img.naturalHeight || 120;
  const ctx = canvas.getContext('2d');
  if (!ctx) {
    return { dataUrl: srcUrl, width: canvas.width, height: canvas.height };
  }
  ctx.drawImage(img, 0, 0);
  if (removeWhiteBg) {
    const imgData = ctx.getImageData(0, 0, canvas.width, canvas.height);
    const d = imgData.data;
    const softBand = Math.max(80, threshold - 28);
    for (let i = 0; i < d.length; i += 4) {
      const r = d[i];
      const g = d[i + 1];
      const b = d[i + 2];
      const chroma = Math.max(r, g, b) - Math.min(r, g, b);
      const luma = (299 * r + 587 * g + 114 * b) / 1000;
      if (chroma < 28 && luma >= threshold) {
        d[i + 3] = 0;
      } else if (chroma < 28 && luma > softBand) {
        d[i + 3] = Math.round(d[i + 3] * ((threshold - luma) / Math.max(1, threshold - softBand)));
      }
    }
    ctx.putImageData(imgData, 0, 0);
  }
  return {
    dataUrl: canvas.toDataURL('image/png'),
    width: canvas.width,
    height: canvas.height,
  };
}

export function dataUrlToPngBytes(dataUrl: string): Promise<Uint8Array> {
  const comma = dataUrl.indexOf(',');
  if (comma < 0) {
    return Promise.reject(new Error('Invalid PNG data URL'));
  }
  const binary = atob(dataUrl.slice(comma + 1));
  const out = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i += 1) {
    out[i] = binary.charCodeAt(i);
  }
  return Promise.resolve(out);
}

function readFileAsDataUrl(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = () => reject(reader.error ?? new Error('Read failed'));
    reader.readAsDataURL(file);
  });
}

function loadHtmlImage(src: string): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const img = new Image();
    img.onload = () => resolve(img);
    img.onerror = () => reject(new Error('Failed to load stamp image'));
    img.src = src;
  });
}

export async function applyAnnotations(
  input: string,
  specs: AnnotationSpec[],
  output: string,
  password: string | null = null,
): Promise<AnnotationReceipt> {
  if (IS_TAURI_BRIDGE && !input.startsWith('preview://')) {
    return invoke<AnnotationReceipt>('apply_annotations_cmd', {
      input,
      password,
      specs,
      output,
    });
  }
  return {
    output_path: output,
    annotations_added: specs.length,
    pages_annotated: new Set(specs.map((s) => s.page_index)).size,
  };
}

export async function listFormFields(
  input: string,
  password: string | null = null,
): Promise<FormFieldInfo[]> {
  if (IS_TAURI_BRIDGE && !input.startsWith('preview://')) {
    return invoke<FormFieldInfo[]>('list_form_fields_cmd', { input, password });
  }
  return [
    {
      name: 'DaiDienBenA',
      kind: 'Text',
      page_index: 0,
      rect: [120, 420, 380, 442],
      value: 'Nguyễn Văn An',
      options: [],
      checked: false,
      read_only: false,
    },
    {
      name: 'DaNghiemThu',
      kind: 'Checkbox',
      page_index: 0,
      rect: [120, 380, 136, 396],
      value: 'Yes',
      options: [],
      checked: true,
      read_only: false,
    },
  ];
}

export async function fillFormFields(
  input: string,
  updates: FormFieldUpdate[],
  flatten: boolean,
  output: string,
  password: string | null = null,
): Promise<FormFillReport> {
  if (IS_TAURI_BRIDGE && !input.startsWith('preview://')) {
    return invoke<FormFillReport>('fill_form_fields_cmd', {
      input,
      password,
      updates,
      flatten,
      output,
    });
  }
  return { output_path: output, fields_updated: updates.length, flattened: flatten };
}
