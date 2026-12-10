//! Phase 2 CLI subcommand handlers (`compress`, `redact`, `organize`, `images-to-pdf`,
//! `watermark`, `page-numbers`, `stamp`, `protect`, `unlock`, `compare`).

use std::path::{Path, PathBuf};

use serde::Serialize;
use zunpdf_core::{
    AnnotationKind, AnnotationSpec, CompressOptions, CompressPreset, FormFieldUpdate,
    PageNumberOptions, PageOpSpec, PdfRect, ProtectOptions, RedactionRegion, SafetyPolicy,
    StampPlacement, WatermarkOptions, ZunError, ZunResult,
};
use zunpdf_render_pdfium::{PdfiumActor, save_frame_png};
use zunpdf_struct::{decrypt_pdf_file, encrypt_pdf_aes256};

fn spawn_actor() -> ZunResult<PdfiumActor> {
    PdfiumActor::spawn(SafetyPolicy::default(), None)
}

fn print_json<T: Serialize + ?Sized>(value: &T) -> ZunResult<()> {
    let text = serde_json::to_string_pretty(value)
        .map_err(|err| ZunError::InvalidArgument(format!("JSON encode failed: {err}")))?;
    println!("{text}");
    Ok(())
}

/// Compress PDF (`email`, `balanced`, or `print`) and report size savings & SSIM.
pub fn run_compress(
    file: PathBuf,
    password: Option<String>,
    preset: CompressPreset,
    strip_metadata: bool,
    output: &Path,
    json: bool,
) -> ZunResult<()> {
    let actor = spawn_actor()?;
    let options = CompressOptions {
        preset,
        strip_metadata,
        min_ssim: 0.90,
    };
    let report = actor.compress_file(file, password, options, output.to_path_buf())?;
    if json {
        return print_json(&report);
    }
    println!(
        "Compressed {}: {:.2} MB -> {:.2} MB (-{:.1}%), min_ssim={:.3}",
        output.display(),
        report.original_mb,
        report.compressed_mb,
        report.reduction_pct,
        report.min_patch_ssim
    );
    Ok(())
}

/// Parse `"<page_1based>:<left>,<bottom>,<right>,<top>"` into a [`RedactionRegion`].
pub fn parse_redact_rect_spec(spec: &str, label: Option<String>) -> ZunResult<RedactionRegion> {
    let (page_part, coords_part) = spec.split_once(':').ok_or_else(|| {
        ZunError::InvalidArgument(format!("Expected '<page>:<l,b,r,t>', got '{spec}'"))
    })?;
    let page_1based: u32 = page_part.trim().parse().map_err(|_| {
        ZunError::InvalidArgument(format!("Invalid 1-based page number in '{spec}'"))
    })?;
    if page_1based == 0 {
        return Err(ZunError::InvalidArgument(
            "Page number in --rect must be >= 1".to_string(),
        ));
    }
    let rect = parse_rect_csv(coords_part)?;
    Ok(RedactionRegion {
        page_index: page_1based - 1,
        rect,
        label,
        fill_rgb: [20, 24, 30],
    })
}

/// Apply true irreversible redaction and emit verified SHA-256 receipt.
pub fn run_redact(
    file: PathBuf,
    password: Option<String>,
    rect_specs: &[String],
    label: Option<&str>,
    output: &Path,
    json: bool,
) -> ZunResult<()> {
    let mut regions = Vec::with_capacity(rect_specs.len());
    for spec in rect_specs {
        regions.push(parse_redact_rect_spec(spec, label.map(str::to_string))?);
    }
    let actor = spawn_actor()?;
    let receipt = actor.redact_file(file, password, regions, output.to_path_buf())?;
    if json {
        return print_json(&receipt);
    }
    println!(
        "Redacted {} page(s), {} box(es) -> {} (sha256={})",
        receipt.pages_redacted,
        receipt.regions_applied,
        receipt.output_path,
        &receipt.sha256_hex[..12]
    );
    Ok(())
}

/// Parse comma-separated `"<page_1based>:<rotate_deg>"` page ops (e.g. `"2:90,1:0"`).
pub fn parse_organize_spec(spec: &str) -> ZunResult<Vec<PageOpSpec>> {
    let mut ops = Vec::new();
    for part in spec.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let (p_str, r_str) = match part.split_once(':') {
            Some((p, r)) => (p.trim(), r.trim()),
            None => (part, "0"),
        };
        let p1: u32 = p_str
            .parse()
            .map_err(|_| ZunError::InvalidArgument(format!("Invalid page '{p_str}'")))?;
        if p1 == 0 {
            return Err(ZunError::InvalidArgument(
                "Organize spec page numbers are 1-based (>= 1)".to_string(),
            ));
        }
        let rot: u16 = r_str
            .parse()
            .map_err(|_| ZunError::InvalidArgument(format!("Invalid rotation '{r_str}'")))?;
        ops.push(PageOpSpec {
            source_path: None,
            source_page_index: p1 - 1,
            rotate_delta: rot,
        });
    }
    Ok(ops)
}

/// Reorder, rotate, or subset pages via declarative spec.
pub fn run_organize(
    file: PathBuf,
    password: Option<String>,
    spec: &str,
    output: &Path,
) -> ZunResult<()> {
    let ops = parse_organize_spec(spec)?;
    let actor = spawn_actor()?;
    let count = actor.organize_file(file, password, ops, output.to_path_buf())?;
    println!("Saved {count} organized page(s) to {}", output.display());
    Ok(())
}

/// Convert raster images into one PDF document.
pub fn run_images_to_pdf(images: Vec<PathBuf>, output: &Path) -> ZunResult<()> {
    let actor = spawn_actor()?;
    let count = actor.images_to_pdf(images, output.to_path_buf())?;
    println!("Created {count}-page PDF at {}", output.display());
    Ok(())
}

/// Stamp translucent watermark text onto pages.
pub fn run_watermark(
    file: PathBuf,
    password: Option<String>,
    opts: WatermarkOptions,
    output: &Path,
) -> ZunResult<()> {
    let actor = spawn_actor()?;
    let count = actor.apply_watermark_file(file, password, opts, output.to_path_buf())?;
    println!("Watermarked {count} page(s) -> {}", output.display());
    Ok(())
}

/// Add sequential Bates / page numbers.
pub fn run_page_numbers(
    file: PathBuf,
    password: Option<String>,
    opts: PageNumberOptions,
    output: &Path,
) -> ZunResult<()> {
    let actor = spawn_actor()?;
    let count = actor.apply_page_numbers_file(file, password, opts, output.to_path_buf())?;
    println!("Numbered {count} page(s) -> {}", output.display());
    Ok(())
}

/// Stamp visual signature or seal image onto a target page rect.
pub fn run_stamp(
    file: PathBuf,
    password: Option<String>,
    image_path: &Path,
    placement: StampPlacement,
    output: &Path,
) -> ZunResult<()> {
    let stamp_bytes = std::fs::read(image_path)?;
    let actor = spawn_actor()?;
    actor.apply_stamp_file(file, password, stamp_bytes, placement, output.to_path_buf())?;
    println!("Stamped -> {}", output.display());
    Ok(())
}

/// Parse `"<l,b,r,t>"` float CSV for CLI `--rect`.
pub fn parse_rect_csv(rect_csv: &str) -> ZunResult<PdfRect> {
    let vals: Vec<f32> = rect_csv
        .split(',')
        .map(|s| s.trim().parse::<f32>())
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| ZunError::InvalidArgument(format!("Invalid --rect '{rect_csv}'")))?;
    if vals.len() != 4 || vals.iter().any(|v| !v.is_finite()) {
        return Err(ZunError::InvalidArgument(
            "Expected 4 finite floats for --rect <l,b,r,t>".to_string(),
        ));
    }
    Ok(PdfRect::new(vals[0], vals[1], vals[2], vals[3]))
}

/// Encrypt a PDF using AES-256 PDF 2.0 security.
pub fn run_protect(
    file: &Path,
    existing_password: Option<&str>,
    opts: &ProtectOptions,
    output: &Path,
) -> ZunResult<()> {
    encrypt_pdf_aes256(file, existing_password, opts, output)?;
    println!("Protected with AES-256 -> {}", output.display());
    Ok(())
}

/// Remove password protection from a PDF.
pub fn run_unlock(file: &Path, password: &str, output: &Path) -> ZunResult<()> {
    decrypt_pdf_file(file, password, output)?;
    println!("Unlocked -> {}", output.display());
    Ok(())
}

/// Compare two PDFs (streaming summary when `--diff-dir` is omitted; per-page PNG diffs otherwise).
pub fn run_compare(
    left: PathBuf,
    left_password: Option<String>,
    right: PathBuf,
    right_password: Option<String>,
    diff_dir: Option<PathBuf>,
    json: bool,
) -> ZunResult<()> {
    let actor = spawn_actor()?;
    let report = if let Some(dir) = diff_dir {
        std::fs::create_dir_all(&dir)?;
        let (rep, frames) = actor.compare_files(left, right, 96.0)?;
        for (page_idx, frame) in &frames {
            let out = dir.join(format!("diff_p{:04}.png", page_idx + 1));
            save_frame_png(frame, &out)?;
        }
        rep
    } else {
        actor.compare_summary(left, left_password, right, right_password, 96.0)?
    };
    if json {
        return print_json(&report);
    }
    println!(
        "Compared {} vs {} pages: {} changed page(s)",
        report.left_pages, report.right_pages, report.changed_pages
    );
    Ok(())
}

fn parse_hex_color(raw: &str) -> ZunResult<[u8; 3]> {
    let clean = raw.trim().trim_start_matches('#');
    if clean.len() != 6 {
        return Err(ZunError::InvalidArgument(format!(
            "Invalid hex color '{raw}', expected #RRGGBB"
        )));
    }
    let r = u8::from_str_radix(&clean[0..2], 16)
        .map_err(|_| ZunError::InvalidArgument(format!("Invalid hex color '{raw}'")))?;
    let g = u8::from_str_radix(&clean[2..4], 16)
        .map_err(|_| ZunError::InvalidArgument(format!("Invalid hex color '{raw}'")))?;
    let b = u8::from_str_radix(&clean[4..6], 16)
        .map_err(|_| ZunError::InvalidArgument(format!("Invalid hex color '{raw}'")))?;
    Ok([r, g, b])
}

/// Apply a native ISO 32000-1 non-destructive annotation (`highlight`, `underline`, `note`, `free-text`).
#[allow(clippy::too_many_arguments)]
pub fn run_annotate(
    file: PathBuf,
    password: Option<String>,
    kind: AnnotationKind,
    page: u32,
    rect_csv: &str,
    contents: String,
    author: String,
    color_hex: &str,
    output: &Path,
    json: bool,
) -> ZunResult<()> {
    if page == 0 {
        return Err(ZunError::InvalidArgument("--page must be >= 1".to_string()));
    }
    let parsed_rect = parse_rect_csv(rect_csv)?;
    let color_rgb = parse_hex_color(color_hex)?;
    let opacity = if kind == AnnotationKind::Highlight {
        0.42
    } else {
        1.0
    };
    let spec = AnnotationSpec {
        page_index: page - 1,
        kind,
        rect: [
            parsed_rect.left,
            parsed_rect.bottom,
            parsed_rect.right,
            parsed_rect.top,
        ],
        color_rgb,
        opacity,
        contents,
        author,
    };
    let actor = spawn_actor()?;
    let receipt = actor.apply_annotations(file, password, vec![spec], output.to_path_buf())?;
    if json {
        return print_json(&receipt);
    }
    println!(
        "Annotated {} page(s) ({} item) -> {}",
        receipt.pages_annotated, receipt.annotations_added, receipt.output_path
    );
    Ok(())
}

/// List interactive `AcroForm` fields in `file`.
pub fn run_forms_list(file: PathBuf, password: Option<String>, json: bool) -> ZunResult<()> {
    let actor = spawn_actor()?;
    let fields = actor.list_form_fields(file, password)?;
    if json {
        return print_json(&fields);
    }
    for f in &fields {
        println!(
            "p.{} | {:?} | {} = '{}' (checked={}, read_only={})",
            f.page_index + 1,
            f.kind,
            f.name,
            f.value,
            f.checked,
            f.read_only
        );
    }
    println!("{} field(s)", fields.len());
    Ok(())
}

/// Fill interactive `AcroForm` fields from `--set Name=Value` pairs and optionally flatten pages.
pub fn run_forms_fill(
    file: PathBuf,
    password: Option<String>,
    assignments: &[String],
    flatten: bool,
    output: &Path,
    json: bool,
) -> ZunResult<()> {
    let mut updates = Vec::with_capacity(assignments.len());
    for pair in assignments {
        let (name, val) = pair.split_once('=').ok_or_else(|| {
            ZunError::InvalidArgument(format!("Expected --set Name=Value, got '{pair}'"))
        })?;
        let trimmed = val.trim();
        let checked = matches!(
            trimmed.to_ascii_lowercase().as_str(),
            "true" | "1" | "yes" | "on" | "checked"
        );
        updates.push(FormFieldUpdate {
            name: name.trim().to_string(),
            value: trimmed.to_string(),
            checked,
        });
    }
    let actor = spawn_actor()?;
    let report = actor.fill_form_fields(file, password, updates, flatten, output.to_path_buf())?;
    if json {
        return print_json(&report);
    }
    println!(
        "Updated {} field(s) (flattened={}) -> {}",
        report.fields_updated, report.flattened, report.output_path
    );
    Ok(())
}
