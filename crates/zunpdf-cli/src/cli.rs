//! Clap CLI argument and subcommand definitions for `zunpdf`.

use std::path::PathBuf;

use clap::{Parser, Subcommand, ValueEnum};
use zunpdf_core::{
    AiProviderKind, AnnotationKind, CompressPreset, PageNumberPosition, PrintDuplexMode, PrintNUp,
    PrintScaleMode,
};

#[derive(Parser)]
#[command(
    name = "zunpdf",
    version,
    about = "ZunPDF high-speed office PDF toolkit & renderer"
)]
pub(crate) struct Cli {
    #[command(subcommand)]
    pub(crate) command: Commands,
}

#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum ScaleArg {
    Actual,
    Fit,
    ShrinkA4,
    PosterA3,
}

impl From<ScaleArg> for PrintScaleMode {
    fn from(value: ScaleArg) -> Self {
        match value {
            ScaleArg::Actual => Self::Actual,
            ScaleArg::Fit => Self::FitToPage,
            ScaleArg::ShrinkA4 => Self::ShrinkToA4,
            ScaleArg::PosterA3 => Self::PosterA3To2A4,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum NUpArg {
    #[value(name = "1")]
    One,
    #[value(name = "2")]
    Two,
    #[value(name = "4")]
    Four,
}

impl From<NUpArg> for PrintNUp {
    fn from(value: NUpArg) -> Self {
        match value {
            NUpArg::One => Self::One,
            NUpArg::Two => Self::Two,
            NUpArg::Four => Self::Four,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum DuplexArg {
    Simplex,
    LongEdge,
    ShortEdge,
}

impl From<DuplexArg> for PrintDuplexMode {
    fn from(value: DuplexArg) -> Self {
        match value {
            DuplexArg::Simplex => Self::Simplex,
            DuplexArg::LongEdge => Self::LongEdge,
            DuplexArg::ShortEdge => Self::ShortEdge,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum PresetArg {
    Email,
    Balanced,
    Print,
}

impl From<PresetArg> for CompressPreset {
    fn from(value: PresetArg) -> Self {
        match value {
            PresetArg::Email => Self::EmailSmallest,
            PresetArg::Balanced => Self::Balanced,
            PresetArg::Print => Self::PrintQuality,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum PageNumPosArg {
    BottomCenter,
    BottomRight,
    TopRight,
}

impl From<PageNumPosArg> for PageNumberPosition {
    fn from(value: PageNumPosArg) -> Self {
        match value {
            PageNumPosArg::BottomCenter => Self::BottomCenter,
            PageNumPosArg::BottomRight => Self::BottomRight,
            PageNumPosArg::TopRight => Self::TopRight,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum AiProviderArg {
    Openai,
    Anthropic,
    Gemini,
    Deepseek,
    Groq,
    Ollama,
    Openrouter,
    CustomOpenapi,
}

impl From<AiProviderArg> for AiProviderKind {
    fn from(value: AiProviderArg) -> Self {
        match value {
            AiProviderArg::Openai => Self::OpenAi,
            AiProviderArg::Anthropic => Self::Anthropic,
            AiProviderArg::Gemini => Self::Gemini,
            AiProviderArg::Deepseek => Self::DeepSeek,
            AiProviderArg::Groq => Self::Groq,
            AiProviderArg::Ollama => Self::Ollama,
            AiProviderArg::Openrouter => Self::OpenRouter,
            AiProviderArg::CustomOpenapi => Self::CustomOpenApi,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum AnnotateKindArg {
    Highlight,
    Underline,
    Note,
    FreeText,
}

impl From<AnnotateKindArg> for AnnotationKind {
    fn from(value: AnnotateKindArg) -> Self {
        match value {
            AnnotateKindArg::Highlight => Self::Highlight,
            AnnotateKindArg::Underline => Self::Underline,
            AnnotateKindArg::Note => Self::StickyNote,
            AnnotateKindArg::FreeText => Self::FreeText,
        }
    }
}

#[derive(Subcommand)]
pub(crate) enum FormsSubcommand {
    /// List interactive `AcroForm` fields in a PDF
    List {
        file: PathBuf,
        #[arg(long)]
        password: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Fill interactive `AcroForm` fields (`--set Name=Value` or `--set Checkbox=true`)
    Fill {
        file: PathBuf,
        #[arg(long = "set")]
        fields: Vec<String>,
        #[arg(long)]
        flatten: bool,
        #[arg(short, long)]
        out: PathBuf,
        #[arg(long)]
        password: Option<String>,
        #[arg(long)]
        json: bool,
    },
}

#[derive(Clone, Copy, ValueEnum)]
pub(crate) enum AddonArg {
    OcrVi,
}

#[derive(Subcommand)]
pub(crate) enum Commands {
    /// Inspect page boxes, version, encryption, OCG layers, attachments, and strip slicing
    Info {
        file: PathBuf,
        #[arg(long)]
        password: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Render selected pages (e.g. "1-3,5") to PNG files
    Render {
        file: PathBuf,
        #[arg(long, default_value = "1")]
        pages: String,
        #[arg(long, default_value_t = 150.0)]
        dpi: f32,
        #[arg(long, default_value = ".")]
        out: PathBuf,
        #[arg(long)]
        password: Option<String>,
    },
    /// Extract Unicode text from a 1-based page (0 = all pages)
    Text {
        file: PathBuf,
        #[arg(long, default_value_t = 1)]
        page: u32,
        #[arg(long)]
        password: Option<String>,
    },
    /// Search Unicode text across the document
    Search {
        file: PathBuf,
        query: String,
        #[arg(long)]
        match_case: bool,
        #[arg(long, default_value_t = 100)]
        limit: usize,
        #[arg(long)]
        password: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Extract document bookmarks / TOC
    Toc {
        file: PathBuf,
        #[arg(long)]
        password: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Inspect CAD / map OCG layers
    Layers {
        file: PathBuf,
        #[arg(long)]
        password: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Extract spatial table text as tab-separated TSV for Excel
    TableTsv {
        file: PathBuf,
        #[arg(long, default_value_t = 1)]
        page: u32,
        #[arg(long)]
        password: Option<String>,
    },
    /// Losslessly merge multiple PDFs into one output PDF
    Merge {
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        #[arg(short, long)]
        out: PathBuf,
        #[arg(long)]
        password: Option<String>,
    },
    /// Losslessly extract 1-based page ranges into a new PDF
    Split {
        file: PathBuf,
        #[arg(long)]
        pages: String,
        #[arg(short, long)]
        out: PathBuf,
        #[arg(long)]
        password: Option<String>,
    },
    /// List printers or print sheets via Windows GDI
    Print {
        file: Option<PathBuf>,
        #[arg(long)]
        list_printers: bool,
        #[arg(long)]
        printer: Option<String>,
        #[arg(long, default_value = "")]
        pages: String,
        #[arg(long, default_value_t = 1)]
        copies: u16,
        #[arg(long)]
        grayscale: bool,
        #[arg(long)]
        booklet: bool,
        #[arg(long, value_enum, default_value_t = ScaleArg::Fit)]
        scale: ScaleArg,
        #[arg(long, value_enum, default_value_t = NUpArg::One)]
        n_up: NUpArg,
        #[arg(long, value_enum, default_value_t = DuplexArg::Simplex)]
        duplex: DuplexArg,
        #[arg(long)]
        password: Option<String>,
        #[arg(long)]
        dry_run: bool,
    },
    /// Micro-benchmark file open + page-1 render latency
    Bench {
        file: PathBuf,
        #[arg(long, default_value_t = 150.0)]
        dpi: f32,
        #[arg(long)]
        password: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Safely compress CAD/scanned/text PDF with SSIM verification
    Compress {
        file: PathBuf,
        #[arg(long, value_enum, default_value_t = PresetArg::Balanced)]
        preset: PresetArg,
        #[arg(long)]
        strip_metadata: bool,
        #[arg(short, long)]
        out: PathBuf,
        #[arg(long)]
        password: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Permanently redact text/images inside `<page_1based>:<l,b,r,t>` rectangles
    Redact {
        file: PathBuf,
        #[arg(long = "rect", required = true)]
        rects: Vec<String>,
        #[arg(long)]
        label: Option<String>,
        #[arg(short, long)]
        out: PathBuf,
        #[arg(long)]
        password: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Reorder, rotate, or delete pages using `"<page_1based>:<rotate_deg>,..."`
    Organize {
        file: PathBuf,
        #[arg(long)]
        spec: String,
        #[arg(short, long)]
        out: PathBuf,
        #[arg(long)]
        password: Option<String>,
    },
    /// Convert PNG/JPG/WEBP images into a single PDF
    ImagesToPdf {
        #[arg(required = true)]
        images: Vec<PathBuf>,
        #[arg(short, long)]
        out: PathBuf,
    },
    /// Stamp a translucent watermark onto selected pages
    Watermark {
        file: PathBuf,
        #[arg(long)]
        text: String,
        #[arg(long, default_value_t = 0.25)]
        opacity: f32,
        #[arg(long, default_value_t = 48.0)]
        font_size: f32,
        #[arg(long, default_value_t = 38.0)]
        angle: f32,
        #[arg(long, default_value = "")]
        pages: String,
        #[arg(short, long)]
        out: PathBuf,
        #[arg(long)]
        password: Option<String>,
    },
    /// Add sequential Bates or page numbers
    PageNumbers {
        file: PathBuf,
        #[arg(long, default_value = "Trang ")]
        prefix: String,
        #[arg(long, default_value_t = 1)]
        start: u32,
        #[arg(long, default_value_t = 1)]
        pad: u8,
        #[arg(long, value_enum, default_value_t = PageNumPosArg::BottomCenter)]
        position: PageNumPosArg,
        #[arg(long, default_value = "")]
        pages: String,
        #[arg(short, long)]
        out: PathBuf,
        #[arg(long)]
        password: Option<String>,
    },
    /// Place a visual signature or red seal image (optionally removing white paper bg)
    Stamp {
        file: PathBuf,
        #[arg(long)]
        image: PathBuf,
        #[arg(long, default_value_t = 1)]
        page: u32,
        #[arg(long)]
        rect: String,
        #[arg(long)]
        remove_white: bool,
        #[arg(long, default_value_t = 1.0)]
        opacity: f32,
        #[arg(short, long)]
        out: PathBuf,
        #[arg(long)]
        password: Option<String>,
    },
    /// Lock PDF with AES-256 PDF 2.0 encryption
    Protect {
        file: PathBuf,
        #[arg(long)]
        user_pw: String,
        #[arg(long)]
        owner_pw: Option<String>,
        #[arg(long)]
        no_print: bool,
        #[arg(long)]
        no_copy: bool,
        #[arg(long)]
        no_modify: bool,
        #[arg(short, long)]
        out: PathBuf,
        #[arg(long)]
        password: Option<String>,
    },
    /// Decrypt a password-protected PDF
    Unlock {
        file: PathBuf,
        #[arg(long)]
        password: String,
        #[arg(short, long)]
        out: PathBuf,
    },
    /// Compare two PDFs for text and visual differences
    Compare {
        left: PathBuf,
        right: PathBuf,
        #[arg(long)]
        left_password: Option<String>,
        #[arg(long)]
        right_password: Option<String>,
        #[arg(long)]
        password: Option<String>,
        #[arg(long)]
        diff_dir: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Verify digital signatures (`PAdES` / `DocTimestamp` / Legacy SHA-1 / UR3)
    VerifySig {
        file: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// List Windows Certificate Store and PKCS#11 USB Token signing certificates
    ListCerts {
        #[arg(long)]
        pkcs11_dll: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Digitally sign a PDF via `.pfx`/`.p12`, Windows Certificate Store, or PKCS#11 USB Token
    Sign {
        file: PathBuf,
        #[arg(short, long)]
        out: PathBuf,
        #[arg(long)]
        pfx: Option<PathBuf>,
        #[arg(long, default_value = "")]
        password: String,
        #[arg(long)]
        windows_thumbprint: Option<String>,
        #[arg(long)]
        pkcs11_dll: Option<String>,
        #[arg(long)]
        slot_id: Option<u64>,
        #[arg(long, default_value = "")]
        cert_id: String,
        #[arg(long, default_value = "")]
        reason: String,
        #[arg(long, default_value = "")]
        location: String,
        #[arg(long)]
        tsa_url: Option<String>,
        #[arg(long)]
        visible_page: Option<u32>,
        #[arg(long)]
        visible_rect: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Detect scanned / stripped-image pages requiring OCR
    DetectScanned {
        file: PathBuf,
        #[arg(long)]
        password: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Add native ISO 32000-1 non-destructive annotations (`highlight`, `underline`, `note`, `free-text`)
    Annotate {
        file: PathBuf,
        #[arg(long, value_enum)]
        kind: AnnotateKindArg,
        #[arg(long, default_value_t = 1)]
        page: u32,
        #[arg(long)]
        rect: String,
        #[arg(long, default_value = "")]
        text: String,
        #[arg(long, default_value = "ZunPDF")]
        author: String,
        #[arg(long, default_value = "#FACC15")]
        color: String,
        #[arg(short, long)]
        out: PathBuf,
        #[arg(long)]
        password: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Inspect or fill interactive `AcroForm` fields
    Forms {
        #[command(subcommand)]
        action: FormsSubcommand,
    },
    /// Run local Vietnamese/English OCR and embed searchable invisible text layer
    Ocr {
        file: PathBuf,
        #[arg(short, long)]
        out: PathBuf,
        #[arg(long, default_value = "vi+en")]
        lang: String,
        #[arg(long, default_value = "")]
        pages: String,
        #[arg(long)]
        password: Option<String>,
        #[arg(long)]
        no_rotate: bool,
        #[arg(long)]
        no_deskew: bool,
        #[arg(long)]
        json: bool,
    },
    /// Export extracted Unicode text pages to Word `.docx`
    ExportDocx {
        file: PathBuf,
        #[arg(short, long)]
        out: PathBuf,
        #[arg(long)]
        password: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Export extracted spatial tables to Excel `.xlsx`
    ExportXlsx {
        file: PathBuf,
        #[arg(short, long)]
        out: PathBuf,
        #[arg(long)]
        password: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Check or install the optional Vietnamese OCR add-on
    Addons {
        #[arg(long, value_enum)]
        install: Option<AddonArg>,
        #[arg(long)]
        manifest_url: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Opt-in multi-provider AI document query with Vietnamese PII masking
    Ai {
        file: PathBuf,
        #[arg(long)]
        prompt: String,
        #[arg(long, value_enum, default_value_t = AiProviderArg::Openai)]
        provider: AiProviderArg,
        #[arg(long, default_value = "")]
        model: String,
        #[arg(long)]
        base_url: Option<String>,
        #[arg(long)]
        api_key_env: Option<String>,
        #[arg(long)]
        openapi_spec: Option<PathBuf>,
        #[arg(long)]
        password: Option<String>,
        #[arg(long)]
        no_mask_pii: bool,
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        json: bool,
    },
}
