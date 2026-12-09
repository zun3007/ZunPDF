import { invoke } from '@tauri-apps/api/core';
import { IS_TAURI_BRIDGE } from './ipc';
import type {
  AddonId,
  AddonStatus,
  AiChatRequest,
  AiChatResponse,
  AiPrivacyPreview,
  AiProviderConfig,
  AvailableCertificate,
  DigitalSignRequest,
  DigitalSignResult,
  OcrDocumentReport,
  OcrOptions,
  OfficeExportFormat,
  OfficeExportReport,
  SignatureVerificationReport,
} from './types';

export async function pickCertificateFileDialog(): Promise<string | null> {
  if (!IS_TAURI_BRIDGE) return 'preview://company-cert-2026.pfx';
  const { open } = await import('@tauri-apps/plugin-dialog');
  const picked = await open({
    multiple: false,
    filters: [{ name: 'Certificate (.pfx, .p12)', extensions: ['pfx', 'p12'] }],
  });
  return typeof picked === 'string' ? picked : null;
}

export async function pickSaveOfficeDialog(
  defaultName: string,
  format: OfficeExportFormat,
): Promise<string | null> {
  const ext = format === 'Docx' ? 'docx' : 'xlsx';
  if (!IS_TAURI_BRIDGE) return `preview://${defaultName}.${ext}`;
  const { save } = await import('@tauri-apps/plugin-dialog');
  return save({
    defaultPath: `${defaultName}.${ext}`,
    filters: [
      {
        name: format === 'Docx' ? 'Word Document' : 'Excel Workbook',
        extensions: [ext],
      },
    ],
  });
}

export async function verifyPdfSignatures(path: string): Promise<SignatureVerificationReport> {
  if (IS_TAURI_BRIDGE && !path.startsWith('preview://')) {
    return invoke<SignatureVerificationReport>('verify_signatures_cmd', { path });
  }
  return {
    total_signatures: 1,
    all_cryptographic_valid: true,
    has_legacy_sha1: false,
    has_tampered: false,
    entries: [
      {
        field_name: 'ChuKy_GiamDoc',
        signer_name: 'Nguyễn Minh Quân (ZunKo Corp)',
        issuer_name: 'VNPT Certification Authority',
        signing_time: '2026-12-01T09:30:00Z',
        algorithm: 'RSA SHA-256',
        covers_whole_document: true,
        integrity_valid: true,
        is_timestamp_only: false,
        is_usage_rights_only: false,
        legacy_sha1_warning: false,
        summary_note: 'Chữ ký toàn vẹn',
      },
    ],
  };
}

export async function listSigningCerts(
  explicitPkcs11Module: string | null = null,
): Promise<AvailableCertificate[]> {
  if (IS_TAURI_BRIDGE) {
    return invoke<AvailableCertificate[]>('list_signing_certs_cmd', { explicitPkcs11Module });
  }
  return [
    {
      source: 'WindowsStore',
      id: 'DEMO_THUMBPRINT_2026',
      common_name: 'CÔNG TY CỔ PHẦN ZUNKO',
      issuer: 'VNPT-CA',
      valid_to: '2028-12-31',
      serial_hex: '4A92F8C1',
      provider_hint: 'USB Token (Windows Store)',
      module_path: null,
      slot_id: null,
    },
  ];
}

export async function signPdfDigital(
  input: string,
  output: string,
  request: DigitalSignRequest,
): Promise<DigitalSignResult> {
  if (IS_TAURI_BRIDGE && !input.startsWith('preview://')) {
    return invoke<DigitalSignResult>('sign_pdf_digital_cmd', { input, output, request });
  }
  return {
    output_path: output,
    signer_name: request.cert_path_or_id || 'Chứng thư số',
    output_size_mb: 1.42,
    has_timestamp: Boolean(request.tsa_url),
  };
}

export async function detectScannedPages(
  path: string,
  password: string | null = null,
): Promise<number[]> {
  if (IS_TAURI_BRIDGE && !path.startsWith('preview://')) {
    return invoke<number[]>('detect_scanned_pages_cmd', { path, password });
  }
  return path.includes('pharmedic') ? [0, 1, 2] : [];
}

export async function runOcrDocument(
  input: string,
  options: OcrOptions,
  output: string,
  password: string | null = null,
): Promise<OcrDocumentReport> {
  if (IS_TAURI_BRIDGE && !input.startsWith('preview://')) {
    return invoke<OcrDocumentReport>('ocr_document_cmd', {
      input,
      password,
      options,
      output,
    });
  }
  return {
    output_path: output,
    pages_processed: 3,
    pages_tiled: input.includes('pharmedic') ? 3 : 0,
    total_blocks: 42,
    total_chars: 1840,
    elapsed_ms: 420,
    engine_mode: 'PP-OCRv5 Local',
    pages: [],
  };
}

export async function listAddons(): Promise<AddonStatus[]> {
  if (IS_TAURI_BRIDGE) {
    return invoke<AddonStatus[]>('list_addons_cmd');
  }
  return [
    {
      id: 'OcrVietnamesePack',
      installed: false,
      size_mb: 0,
      install_dir: '%LOCALAPPDATA%/ZunPDF/addons/ocr',
      missing_files: ['onnxruntime.dll', 'det.onnx', 'rec_vi.onnx', 'dict_vi.txt'],
      active_note: 'Gói tải rời (~22 MB) — chỉ tải khi bạn cần nhận dạng chữ trên bản scan',
    },
    {
      id: 'InteractiveFormsV8',
      installed: false,
      size_mb: 0,
      install_dir: '%LOCALAPPDATA%/ZunPDF/addons/pdfium-v8',
      missing_files: ['pdfium.dll'],
      active_note: 'Gói tải rời (~12.7 MB) — mở rộng hỗ trợ biểu mẫu động',
    },
  ];
}

export async function installAddon(id: AddonId, manifestUrl: string): Promise<AddonStatus> {
  if (IS_TAURI_BRIDGE) {
    return invoke<AddonStatus>('install_addon_cmd', { id, manifestUrl });
  }
  return {
    id,
    installed: true,
    size_mb: id === 'OcrVietnamesePack' ? 21.8 : 12.71,
    install_dir: '%LOCALAPPDATA%/ZunPDF/addons',
    missing_files: [],
    active_note: 'Đã cài đặt và kiểm tra toàn vẹn.',
  };
}

export async function exportOfficeDocument(
  docId: number,
  format: OfficeExportFormat,
  output: string,
): Promise<OfficeExportReport> {
  if (IS_TAURI_BRIDGE) {
    return invoke<OfficeExportReport>('export_office_cmd', { docId, format, output });
  }
  return {
    format,
    output_path: output,
    page_or_sheet_count: 4,
    output_size_mb: 0.08,
  };
}

export async function previewAiPrivacy(
  text: string,
  customTerms: string[],
): Promise<AiPrivacyPreview> {
  if (IS_TAURI_BRIDGE) {
    return invoke<AiPrivacyPreview>('ai_preview_pii_cmd', { text, customTerms });
  }
  return {
    masked_text: text,
    total_redactions: 0,
    original_chars: text.length,
    counts: [],
  };
}

export async function listAiProviderModels(config: AiProviderConfig): Promise<string[]> {
  if (IS_TAURI_BRIDGE) {
    return invoke<string[]>('ai_list_models_cmd', { config });
  }
  return [];
}

export async function executeAiChat(
  config: AiProviderConfig,
  request: AiChatRequest,
): Promise<AiChatResponse> {
  if (IS_TAURI_BRIDGE) {
    return invoke<AiChatResponse>('ai_run_chat_cmd', { config, request });
  }
  return {
    reply_text: 'Chế độ xem trước web không kết nối mạng ra ngoài.',
    model_used: config.model || 'preview',
    pii_redactions_applied: 0,
    latency_ms: 12,
  };
}

export async function checkForAppUpdate(): Promise<{
  available: boolean;
  version?: string;
  body?: string;
}> {
  if (!IS_TAURI_BRIDGE) {
    return { available: false };
  }
  const { check } = await import('@tauri-apps/plugin-updater');
  const update = await check();
  if (!update) return { available: false };
  return { available: true, version: update.version, body: update.body ?? undefined };
}

export async function installAppUpdate(): Promise<boolean> {
  if (!IS_TAURI_BRIDGE) {
    return false;
  }
  const { check } = await import('@tauri-apps/plugin-updater');
  const update = await check();
  if (!update) return false;
  await update.downloadAndInstall();
  return true;
}
