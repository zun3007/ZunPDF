//! `zunpdf` command-line entrypoint dispatching subcommands to `ZunPDF` Core & `PDFium`.

mod commands;
mod commands_office;
mod commands_phase3;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand, ValueEnum};
use zunpdf_core::{
    AiProviderKind, CertificateSourceKind, CompressPreset, DigitalSignRequest, OcrOptions,
    PageNumberOptions, PageNumberPosition, PrintNUp, PrintOptions, PrintPageSubset, PrintScaleMode,
    ProtectOptions, StampPlacement, WatermarkOptions, ZunError,
};

#[derive(Parser)]
#[command(
    name = "zunpdf",
    version,
    about = "ZunPDF high-speed office PDF toolkit & renderer"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Clone, Copy, ValueEnum)]
enum ScaleArg {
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
enum NUpArg {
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
enum PresetArg {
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
enum PageNumPosArg {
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
enum AiProviderArg {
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

#[derive(Subcommand)]
enum Commands {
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
        json: bool,
    },
    /// Extract document bookmarks / TOC
    Toc {
        file: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Inspect CAD / map OCG layers
    Layers {
        file: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Extract spatial table text as tab-separated TSV for Excel
    TableTsv {
        file: PathBuf,
        #[arg(long, default_value_t = 1)]
        page: u32,
    },
    /// Losslessly merge multiple PDFs into one output PDF
    Merge {
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        #[arg(short, long)]
        out: PathBuf,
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
        #[arg(long)]
        dry_run: bool,
    },
    /// Micro-benchmark file open + page-1 render latency
    Bench {
        file: PathBuf,
        #[arg(long, default_value_t = 150.0)]
        dpi: f32,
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
        #[arg(long, default_value = "")]
        cert_id: String,
        #[arg(long, default_value = "")]
        reason: String,
        #[arg(long, default_value = "")]
        location: String,
        #[arg(long)]
        tsa_url: Option<String>,
        #[arg(long)]
        json: bool,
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
    /// Check local status of optional OCR and Interactive Forms add-ons
    Addons {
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

fn dispatch(cli: Cli) -> zunpdf_core::ZunResult<()> {
    match cli.command {
        Commands::Info {
            file,
            password,
            json,
        } => commands::run_info(&file, password.as_deref(), json),
        Commands::Render {
            file,
            pages,
            dpi,
            out,
            password,
        } => commands::run_render(&file, password, &pages, dpi, &out),
        Commands::Text {
            file,
            page,
            password,
        } => commands::run_text(&file, password, page),
        Commands::Search {
            file,
            query,
            match_case,
            limit,
            json,
        } => commands::run_search(&file, &query, match_case, limit, json),
        Commands::Toc { file, json } => commands::run_toc(&file, json),
        Commands::Layers { file, json } => commands::run_layers(&file, json),
        Commands::TableTsv { file, page } => commands::run_table_tsv(&file, page),
        Commands::Merge { inputs, out } => commands::run_merge(inputs, &out),
        Commands::Split {
            file,
            pages,
            out,
            password,
        } => commands::run_split(file, password, pages, &out),
        Commands::Print {
            file,
            list_printers,
            printer,
            pages,
            copies,
            grayscale,
            booklet,
            scale,
            n_up,
            dry_run,
        } => commands::run_print(
            file,
            list_printers,
            PrintOptions {
                printer_name: printer,
                page_ranges: pages,
                subset: PrintPageSubset::All,
                copies,
                auto_rotate: true,
                grayscale,
                scale: scale.into(),
                n_up: n_up.into(),
                booklet,
            },
            dry_run,
        ),
        Commands::Bench { file, dpi, json } => commands::run_bench(&file, dpi, json),
        other => dispatch_office(other),
    }
}

fn dispatch_office(cmd: Commands) -> zunpdf_core::ZunResult<()> {
    match cmd {
        Commands::Compress {
            file,
            preset,
            strip_metadata,
            out,
            password,
            json,
        } => {
            commands_office::run_compress(file, password, preset.into(), strip_metadata, &out, json)
        }
        Commands::Redact {
            file,
            rects,
            label,
            out,
            password,
            json,
        } => commands_office::run_redact(file, password, &rects, label.as_deref(), &out, json),
        Commands::Organize {
            file,
            spec,
            out,
            password,
        } => commands_office::run_organize(file, password, &spec, &out),
        Commands::ImagesToPdf { images, out } => commands_office::run_images_to_pdf(images, &out),
        other => dispatch_office_tools(other),
    }
}

fn dispatch_office_tools(cmd: Commands) -> zunpdf_core::ZunResult<()> {
    match cmd {
        Commands::Watermark {
            file,
            text,
            opacity,
            font_size,
            angle,
            pages,
            out,
            password,
        } => commands_office::run_watermark(
            file,
            password,
            WatermarkOptions {
                text,
                opacity,
                font_size,
                angle_deg: angle,
                color_rgb: [15, 110, 110],
                page_ranges: pages,
            },
            &out,
        ),
        Commands::PageNumbers {
            file,
            prefix,
            start,
            pad,
            position,
            pages,
            out,
            password,
        } => commands_office::run_page_numbers(
            file,
            password,
            PageNumberOptions {
                prefix,
                start_number: start,
                pad_digits: pad,
                position: position.into(),
                font_size: 10.5,
                page_ranges: pages,
            },
            &out,
        ),
        Commands::Stamp {
            file,
            image,
            page,
            rect,
            remove_white,
            opacity,
            out,
            password,
        } => {
            if page == 0 {
                return Err(ZunError::InvalidArgument("--page must be >= 1".to_string()));
            }
            let parsed_rect = commands_office::parse_rect_csv(&rect)?;
            commands_office::run_stamp(
                file,
                password,
                &image,
                StampPlacement {
                    page_index: page - 1,
                    rect: parsed_rect,
                    remove_white_bg: remove_white,
                    white_threshold: 235,
                    opacity,
                },
                &out,
            )
        }
        other => dispatch_office_security_compare(other),
    }
}

fn dispatch_office_security_compare(cmd: Commands) -> zunpdf_core::ZunResult<()> {
    match cmd {
        Commands::Protect {
            file,
            user_pw,
            owner_pw,
            no_print,
            no_copy,
            no_modify,
            out,
            password,
        } => commands_office::run_protect(
            &file,
            password.as_deref(),
            &ProtectOptions {
                user_password: user_pw,
                owner_password: owner_pw.unwrap_or_default(),
                allow_print: !no_print,
                allow_copy: !no_copy,
                allow_modify: !no_modify,
            },
            &out,
        ),
        Commands::Unlock {
            file,
            password,
            out,
        } => commands_office::run_unlock(&file, &password, &out),
        Commands::Compare {
            left,
            right,
            diff_dir,
            json,
        } => commands_office::run_compare(left, right, diff_dir, json),
        other => dispatch_phase3(other),
    }
}

fn dispatch_phase3(cmd: Commands) -> zunpdf_core::ZunResult<()> {
    match cmd {
        Commands::VerifySig { file, json } => commands_phase3::run_verify_sig(&file, json),
        Commands::Sign {
            file,
            out,
            pfx,
            password,
            windows_thumbprint,
            pkcs11_dll,
            cert_id,
            reason,
            location,
            tsa_url,
            json,
        } => {
            let (source, cert_path_or_id) = if let Some(p) = pfx {
                (
                    CertificateSourceKind::Pkcs12File,
                    p.to_string_lossy().into_owned(),
                )
            } else if let Some(tp) = windows_thumbprint {
                (CertificateSourceKind::WindowsStore, tp)
            } else if pkcs11_dll.is_some() || !cert_id.trim().is_empty() {
                (CertificateSourceKind::Pkcs11Token, cert_id)
            } else {
                return Err(ZunError::InvalidArgument(
                    "Supply --pfx, --windows-thumbprint, or --pkcs11-dll".to_string(),
                ));
            };
            commands_phase3::run_sign(
                &file,
                &out,
                &DigitalSignRequest {
                    source,
                    cert_path_or_id,
                    pin_or_password: password,
                    module_path: pkcs11_dll,
                    slot_id: None,
                    reason,
                    location,
                    tsa_url,
                    visible_page_index: None,
                    visible_rect: None,
                },
                json,
            )
        }
        Commands::Ocr {
            file,
            out,
            lang,
            pages,
            password,
            no_rotate,
            no_deskew,
            json,
        } => commands_phase3::run_ocr(
            &file,
            password.as_deref(),
            &OcrOptions {
                language: lang,
                auto_rotate: !no_rotate,
                deskew: !no_deskew,
                page_ranges: pages,
                render_dpi: 240.0,
            },
            &out,
            json,
        ),
        other => dispatch_phase3_tools(other),
    }
}

fn dispatch_phase3_tools(cmd: Commands) -> zunpdf_core::ZunResult<()> {
    match cmd {
        Commands::ExportDocx {
            file,
            out,
            password,
            json,
        } => commands_phase3::run_export_docx(&file, password.as_deref(), &out, json),
        Commands::ExportXlsx {
            file,
            out,
            password,
            json,
        } => commands_phase3::run_export_xlsx(file, password, &out, json),
        Commands::Addons { json } => commands_phase3::run_addons_status(json),
        Commands::Ai {
            file,
            prompt,
            provider,
            model,
            base_url,
            api_key_env,
            openapi_spec,
            password,
            no_mask_pii,
            dry_run,
            json,
        } => commands_phase3::run_ai_prompt(
            &file,
            password.as_deref(),
            prompt,
            provider.into(),
            model,
            base_url,
            api_key_env.as_deref(),
            openapi_spec.as_deref(),
            !no_mask_pii,
            dry_run,
            json,
        ),
        _ => Ok(()),
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match dispatch(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("zunpdf error: {err}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_print_and_split_cli_arguments() {
        let parsed = Cli::try_parse_from([
            "zunpdf",
            "print",
            "doc.pdf",
            "--pages",
            "1-4",
            "--scale",
            "poster-a3",
            "--n-up",
            "2",
            "--grayscale",
            "--booklet",
            "--dry-run",
        ])
        .expect("parse print args");
        assert!(matches!(
            parsed.command,
            Commands::Print {
                grayscale: true,
                booklet: true,
                dry_run: true,
                ..
            }
        ));

        let split = Cli::try_parse_from([
            "zunpdf", "split", "in.pdf", "--pages", "1,3", "--out", "out.pdf",
        ])
        .expect("parse split args");
        assert!(matches!(split.command, Commands::Split { .. }));

        let comp = Cli::try_parse_from([
            "zunpdf", "compress", "cad.pdf", "--preset", "email", "--out", "min.pdf", "--json",
        ])
        .expect("parse compress");
        assert!(matches!(
            comp.command,
            Commands::Compress { json: true, .. }
        ));

        let red = Cli::try_parse_from([
            "zunpdf",
            "redact",
            "doc.pdf",
            "--rect",
            "1:10,20,100,80",
            "--out",
            "red.pdf",
        ])
        .expect("parse redact");
        assert!(matches!(red.command, Commands::Redact { .. }));

        let prot = Cli::try_parse_from([
            "zunpdf",
            "protect",
            "a.pdf",
            "--user-pw",
            "pw",
            "--no-copy",
            "--out",
            "b.pdf",
        ])
        .expect("parse protect");
        assert!(matches!(
            prot.command,
            Commands::Protect { no_copy: true, .. }
        ));
    }
}
