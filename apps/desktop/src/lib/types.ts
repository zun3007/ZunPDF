export type ThemeMode = 'light' | 'sepia' | 'dark';
export type ViewMode = 'fit-width' | 'fit-page' | 'two-page' | 'actual';
export type OfficeLens = 'read' | 'edit' | 'annotate' | 'organize' | 'sign';
export type SideRailTab = 'thumbs' | 'toc' | 'search' | 'layers' | 'attachments';
export type PrintScaleMode = 'Actual' | 'FitToPage' | 'ShrinkToA4' | 'PosterA3To2A4';
export type PrintNUp = 'One' | 'Two' | 'Four';
export type PrintPageSubset = 'All' | 'Odd' | 'Even';
export type PrintDuplexMode = 'Simplex' | 'LongEdge' | 'ShortEdge';

export interface PdfRect {
  left: number;
  bottom: number;
  right: number;
  top: number;
}

export interface PageMetrics {
  page_index: number;
  media_box: PdfRect;
  crop_box: PdfRect;
  rotation: 'Deg0' | 'Deg90' | 'Deg180' | 'Deg270';
  user_unit: number;
  union_img_coverage: number;
  is_strip_sliced: boolean;
}

export interface TocEntry {
  title: string;
  level: number;
  page_index: number | null;
}

export interface OcgLayer {
  object_id: [number, number];
  name: string;
  visible: boolean;
  locked: boolean;
}

export interface EncryptionInfo {
  is_encrypted: boolean;
  version: number | null;
  revision: number | null;
  has_eff_filter: boolean;
  unlocked_with_empty_password: boolean;
}

export interface AttachmentInfo {
  name: string;
  source: string;
  size_bytes: number | null;
}

export interface OpenDocumentPayload {
  doc_id: number;
  title: string;
  path: string;
  page_count: number;
  metrics: PageMetrics[];
  toc: TocEntry[];
  layers: OcgLayer[];
  encryption: EncryptionInfo;
  signatures: Array<Record<string, unknown>>;
  attachments: AttachmentInfo[];
  file_size_mb: number;
}

export interface TextSpan {
  text: string;
  rect: PdfRect;
  font_size_pt: number;
  angle_deg: number;
  char_boxes?: PdfRect[];
  block_id?: number;
  column_id?: number;
  table_id?: number | null;
  cell_row?: number | null;
  cell_col?: number | null;
  cell_rect?: PdfRect | null;
}

export interface SearchMatch {
  page_index: number;
  snippet: string;
  rects: PdfRect[];
}

export interface SearchDocumentResponse {
  matches: SearchMatch[];
  truncated: boolean;
  total_doc_chars: number;
  unicode_map_error_ratio: number;
  has_legacy_encoding: boolean;
}

export interface PdfLinkRegion {
  rect: PdfRect;
  dest_page: number | null;
  uri: string | null;
}

export type EditBackdropKind = 'VectorDigital' | 'PreOcredScan' | 'RawScan';

export interface EditableTextBlock {
  block_id: string;
  page_index: number;
  rect: PdfRect;
  max_right_pt: number;
  max_bottom_pt: number;
  text: string;
  font_family: string;
  font_size_pt: number;
  line_height_pt: number;
  is_bold: boolean;
  is_italic: boolean;
  is_serif: boolean;
  is_monospace: boolean;
  text_color_rgb: [number, number, number];
  sampled_bg_rgb: [number, number, number];
  angle_deg: number;
  backdrop: EditBackdropKind;
  source_object_indices: number[];
}

export interface TextEditCommit {
  page_index: number;
  orig_rect: PdfRect;
  max_right_pt: number;
  max_bottom_pt: number;
  new_text: string;
  font_family: string | null;
  font_size_pt: number;
  is_bold: boolean;
  is_italic: boolean;
  is_serif: boolean;
  is_monospace: boolean;
  text_color_rgb: [number, number, number];
  angle_deg: number;
  preserve_sampled_ink: boolean;
  text_align?: 'left' | 'center' | 'right';
  backdrop: EditBackdropKind;
  source_object_indices: number[];
}

export interface DocMutationStatus {
  is_dirty: boolean;
  can_undo: boolean;
  can_redo: boolean;
  page_count: number;
}

export interface EditMutationPayload {
  status: DocMutationStatus;
  metrics: PageMetrics[];
}

export interface PrinterInfo {
  name: string;
  is_default: boolean;
  status: string;
}

export interface PrintOptions {
  printer_name: string | null;
  page_ranges: string;
  subset: PrintPageSubset;
  copies: number;
  auto_rotate: boolean;
  grayscale: boolean;
  scale: PrintScaleMode;
  n_up: PrintNUp;
  booklet: boolean;
  duplex?: PrintDuplexMode;
}

export interface RecentFileEntry {
  path: string;
  title: string;
  file_size_mb: number;
  opened_at: number;
}

export interface ScrollTarget {
  pageIndex: number;
  rect?: PdfRect;
  seq: number;
}

export interface DocumentTabState {
  tabId: string;
  docId: number;
  path: string;
  title: string;
  pageCount: number;
  metrics: PageMetrics[];
  toc: TocEntry[];
  layers: OcgLayer[];
  isEncrypted: boolean;
  anyStripSliced: boolean;
  fileSizeMb: number;
  currentPage: number;
  zoom: number;
  viewMode: ViewMode;
  viewRotation: 0 | 90 | 180 | 270;
  splitPageIndex: number | null;
  searchQuery: string;
  searchMatchCase: boolean;
  searchResults: SearchMatch[];
  activeSearchMatchIndex: number;
  scrollTarget: ScrollTarget | null;
  versionBump: number;
  password: string | null;
  pendingRedactions: QueuedRedaction[];
  signaturesCount: number;
  attachments: AttachmentInfo[];
  isDirty: boolean;
  canUndo: boolean;
  canRedo: boolean;
  savedScrollTop: number;
  savedScrollLeft: number;
  searchMatchDiacritics: boolean;
  searchTruncated: boolean;
  searchTotalDocChars: number;
  searchUnicodeErrorRatio: number;
  searchHasLegacyEncoding: boolean;
}

export interface QueuedRedaction extends RedactionRegion {
  uid: string;
}

export type CompressPreset = 'EmailSmallest' | 'Balanced' | 'PrintQuality';

export interface CompressOptions {
  preset: CompressPreset;
  strip_metadata: boolean;
  min_ssim: number;
}

export interface CompressReport {
  original_mb: number;
  compressed_mb: number;
  reduction_pct: number;
  pages_total: number;
  pages_stitched_indexed: number;
  pages_jpeg_recompressed: number;
  duplicate_streams_removed: number;
  min_patch_ssim: number;
  preserved_vector_text: boolean;
}

export interface RedactionRegion {
  page_index: number;
  rect: PdfRect;
  label: string | null;
  fill_rgb: [number, number, number];
}

export interface RedactionReceipt {
  output_path: string;
  sha256_hex: string;
  pages_redacted: number;
  regions_applied: number;
  verified_zero_text: boolean;
  verified_zero_pixel_leak: boolean;
  metadata_scrubbed: boolean;
}

export interface PageOpSpec {
  source_path: string | null;
  source_page_index: number;
  rotate_delta: number;
}

export interface WatermarkOptions {
  text: string;
  opacity: number;
  font_size: number;
  angle_deg: number;
  color_rgb: [number, number, number];
  page_ranges: string;
}

export type PageNumberPosition = 'BottomCenter' | 'BottomRight' | 'TopRight';

export interface PageNumberOptions {
  prefix: string;
  start_number: number;
  pad_digits: number;
  position: PageNumberPosition;
  font_size: number;
  page_ranges: string;
}

export interface StampPlacement {
  page_index: number;
  rect: PdfRect;
  remove_white_bg: boolean;
  white_threshold: number;
  opacity: number;
}

export interface SavedStamp {
  id: string;
  kind: 'signature' | 'seal';
  label: string;
  dataUrl: string;
  removeWhiteBg: boolean;
  widthPt: number;
  heightPt: number;
}

export interface ProtectOptions {
  user_password: string;
  owner_password: string;
  allow_print: boolean;
  allow_copy: boolean;
  allow_modify: boolean;
}

export interface PageDiffSummary {
  page_index: number;
  has_text_diff: boolean;
  visual_diff_pct: number;
  added_lines: string[];
  removed_lines: string[];
}

export interface CompareReport {
  left_pages: number;
  right_pages: number;
  changed_pages: number;
  pages: PageDiffSummary[];
}

export type DocumentToolTab = 'watermark' | 'numbers' | 'security' | 'images' | 'export';

export type CertificateSourceKind = 'Pkcs12File' | 'WindowsStore' | 'Pkcs11Token';
export type SignatureTrustLevel =
  | 'VerifiedTrusted'
  | 'ValidSignatureUntrustedCa'
  | 'TamperedOrPartial'
  | 'Unknown';

export interface VerifiedSignatureEntry {
  field_name: string;
  class?: unknown;
  signer_name: string;
  issuer_name: string;
  signing_time: string | null;
  algorithm: string;
  covers_whole_document: boolean;
  integrity_valid: boolean;
  is_timestamp_only: boolean;
  is_usage_rights_only: boolean;
  legacy_sha1_warning: boolean;
  summary_note: string;
  trust_level?: SignatureTrustLevel;
  chain_subjects?: string[];
  has_tsa_timestamp?: boolean;
}

export interface SignatureVerificationReport {
  total_signatures: number;
  all_cryptographic_valid: boolean;
  has_legacy_sha1: boolean;
  has_tampered: boolean;
  entries: VerifiedSignatureEntry[];
}

export interface AvailableCertificate {
  source: CertificateSourceKind;
  id: string;
  common_name: string;
  issuer: string;
  valid_to: string;
  serial_hex: string;
  provider_hint: string;
  module_path: string | null;
  slot_id: number | null;
}

export interface DigitalSignRequest {
  source: CertificateSourceKind;
  cert_path_or_id: string;
  pin_or_password: string;
  module_path: string | null;
  slot_id: number | null;
  reason?: string | null;
  location?: string | null;
  tsa_url: string | null;
  visible_page_index: number | null;
  visible_rect: [number, number, number, number] | null;
  stamp_png_bytes?: number[] | null;
}

export interface DigitalSignResult {
  output_path: string;
  signer_name: string;
  output_size_mb: number;
  has_timestamp: boolean;
}

export type AddonId = 'OcrVietnamesePack';

export interface AddonStatus {
  id: AddonId;
  installed: boolean;
  size_mb: number;
  install_dir: string;
  missing_files: string[];
  active_note: string;
}

export interface OcrOptions {
  language: string;
  auto_rotate: boolean;
  deskew: boolean;
  page_ranges: string;
  render_dpi: number;
}

export interface PageOrientationHint {
  page_index: number;
  suggested_rotate_deg: number;
  confidence: number;
  skew_deg: number;
}

export interface TableLineSegments {
  horizontal: PdfRect[];
  vertical: PdfRect[];
}

export interface OcrPageReport {
  page_index: number;
  needs_ocr: boolean;
  detected_orientation_deg: number;
  detected_skew_deg: number;
  tile_count: number;
  block_count: number;
  text_preview: string;
  table_lines?: TableLineSegments | null;
  orientation_hint?: PageOrientationHint | null;
}

export interface OcrAddonProgressEvent {
  downloadedBytes: number;
  totalBytes: number;
  percent: number;
  phase: string;
  error: string | null;
}

export interface OcrPageReadyEvent {
  docId: number;
  pageIndex: number;
  orientationHint: PageOrientationHint | null;
  blockCount: number;
  tableCount: number;
}

export interface OcrCacheStats {
  entryCount: number;
  totalBytes: number;
  totalMb: number;
  maxMb: number;
  cacheDir: string;
}

export interface WalRecoveryEntry {
  originalPath: string;
  walPath: string;
  walSizeMb: number;
  modifiedEpochMs: number;
}

export interface ExtractedAttachmentPayload {
  name: string;
  mimeType: string;
  sizeBytes: number;
  savedPath: string | null;
  bytesBase64: string | null;
}

export interface OcrDocumentReport {
  output_path: string;
  pages_processed: number;
  pages_tiled: number;
  total_blocks: number;
  total_chars: number;
  elapsed_ms: number;
  engine_mode: string;
  pages: OcrPageReport[];
}

export type OfficeExportFormat = 'Docx' | 'Xlsx';

export interface OfficeExportReport {
  format: OfficeExportFormat;
  output_path: string;
  page_or_sheet_count: number;
  output_size_mb: number;
}

export type AiProviderKind =
  | 'OpenAi'
  | 'Anthropic'
  | 'Gemini'
  | 'DeepSeek'
  | 'Groq'
  | 'Ollama'
  | 'OpenRouter'
  | 'CustomOpenApi';

export interface AiProviderConfig {
  provider: AiProviderKind;
  model: string;
  api_key: string;
  base_url: string | null;
  openapi_spec_json: string | null;
}

export interface PiiCategoryCount {
  category: string;
  count: number;
}

export interface AiPrivacyPreview {
  masked_text: string;
  total_redactions: number;
  original_chars: number;
  counts: PiiCategoryCount[];
}

export interface AiChatRequest {
  system_prompt: string;
  user_prompt: string;
  document_context: string;
  mask_pii: boolean;
  custom_redact_terms: string[];
  temperature: number | null;
}

export interface AiChatResponse {
  reply_text: string;
  model_used: string;
  pii_redactions_applied: number;
  latency_ms: number;
}

export type AnnotationKind =
  | 'Highlight'
  | 'Underline'
  | 'Strikethrough'
  | 'Rectangle'
  | 'StickyNote'
  | 'FreeText';

export interface AnnotationSpec {
  page_index: number;
  kind: AnnotationKind;
  rect: [number, number, number, number];
  color_rgb: [number, number, number];
  opacity: number;
  contents: string;
  author: string;
}

export interface PageAnnotationItem {
  id: string;
  page_index: number;
  kind: AnnotationKind;
  rect: [number, number, number, number];
  color_rgb: [number, number, number];
  opacity: number;
  contents: string;
  author: string;
}

export type AnnotationAction = 'Add' | 'Update' | 'Delete';

export interface AnnotationMutationRequest {
  action: AnnotationAction;
  page_index: number;
  annotation_id?: string | null;
  spec?: AnnotationSpec | null;
}

export interface PlacedStampObject {
  uid: string;
  page_index: number;
  rect: [number, number, number, number];
  stamp: SavedStamp;
  rotationDeg: number;
  opacity: number;
}

export interface OcrProgressState {
  phase: 'idle' | 'downloading' | 'scanning' | 'ready' | 'error';
  percent: number;
  downloadedMb: number;
  totalMb: number;
  pagesReady: number;
  totalPages: number;
  error: string | null;
}

export interface AnnotationReceipt {
  output_path: string;
  annotations_added: number;
  pages_annotated: number;
}

export type FormFieldKind = 'Text' | 'Checkbox' | 'Radio' | 'Dropdown' | 'ListBox';

export interface FormFieldInfo {
  name: string;
  kind: FormFieldKind;
  page_index: number;
  rect: [number, number, number, number];
  value: string;
  options: string[];
  checked: boolean;
  read_only: boolean;
}

export interface FormFieldUpdate {
  name: string;
  value: string;
  checked: boolean;
}

export interface FormFillReport {
  output_path: string;
  fields_updated: number;
  flattened: boolean;
}

export interface RecoveryTabSnapshot {
  path: string;
  title: string;
  page_index: number;
  zoom: number;
  rotation: number;
}

export interface RecoveryDraft {
  tabs: RecoveryTabSnapshot[];
  active_path: string | null;
  theme: string;
}

export interface AiChatTurn {
  id: string;
  role: 'user' | 'assistant';
  text: string;
  model?: string;
  piiCount?: number;
  createdAt: number;
}

export interface AiPersistedConfig {
  provider: AiProviderKind;
  model: string;
  baseUrl: string;
  customSpec: string;
  maskPii: boolean;
  customTermsRaw: string;
}

export interface UnsavedPromptState {
  tabId: string;
  mode: 'close-tab' | 'signed-save';
  closeWindowAfter?: boolean;
  quitAppAfter?: boolean;
}
