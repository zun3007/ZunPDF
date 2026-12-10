//! Subcommand handlers for `zunpdf-cli` keeping `CC <= 14` per function.

use std::path::{Path, PathBuf};
use std::time::Instant;

use serde::Serialize;
use zunpdf_core::{
    PageMetrics, PrintOptions, PrintPageSubset, RenderPriority, SafetyPolicy, ZunError, ZunResult,
    parse_page_ranges,
};
use zunpdf_render_pdfium::{PdfiumActor, list_system_printers};
use zunpdf_struct::inspect_structure;

#[derive(Serialize)]
struct InfoReport {
    file: String,
    size_mb: f64,
    page_count: u32,
    effective_version: String,
    is_encrypted: bool,
    toc_count: usize,
    layers_count: usize,
    signatures_count: usize,
    attachments_count: usize,
    any_strip_sliced: bool,
    open_ms: f64,
    pages: Vec<PageMetrics>,
}

fn spawn_actor() -> ZunResult<PdfiumActor> {
    PdfiumActor::spawn(SafetyPolicy::default(), None)
}

fn print_json<T: Serialize + ?Sized>(value: &T) -> ZunResult<()> {
    let text = serde_json::to_string_pretty(value)
        .map_err(|err| ZunError::InvalidArgument(format!("JSON encode failed: {err}")))?;
    println!("{text}");
    Ok(())
}

#[derive(Serialize)]
struct BenchOut {
    page_count: u32,
    dpi: f32,
    width: u32,
    height: u32,
    open_ms: f64,
    render_p1_ms: f64,
}

/// Inspect file geometry, version, encryption, OCG layers, signatures, and strip slicing.
pub fn run_info(file: &Path, password: Option<&str>, json: bool) -> ZunResult<()> {
    let t0 = Instant::now();
    let actor = spawn_actor()?;
    let opened = actor.open_path(file.to_path_buf(), password.map(str::to_string))?;
    let pages = actor.all_page_metrics(opened.doc_id)?;
    let toc = actor.extract_toc(opened.doc_id)?;
    let open_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let _ = actor.close_doc(opened.doc_id);

    let struct_info = match password {
        Some(p) => inspect_structure(file, &[p])?,
        None => inspect_structure(file, &[])?,
    };
    let size_mb = std::fs::metadata(file).map_or(0.0, |m| m.len() as f64 / (1024.0 * 1024.0));
    let any_strip_sliced = pages.iter().any(|p| p.is_strip_sliced);

    let report = InfoReport {
        file: file.display().to_string(),
        size_mb,
        page_count: opened.page_count,
        effective_version: struct_info.effective_version,
        is_encrypted: struct_info.encryption.is_encrypted,
        toc_count: toc.len(),
        layers_count: struct_info.ocg_layers.len(),
        signatures_count: struct_info.signatures.len(),
        attachments_count: struct_info.attachments.len(),
        any_strip_sliced,
        open_ms,
        pages,
    };

    if json {
        return print_json(&report);
    }
    println!(
        "{} | {:.2} MB | {} pages | PDF {} | open {:.1} ms | strip_sliced={} | layers={} | sigs={}",
        report.file,
        report.size_mb,
        report.page_count,
        report.effective_version,
        report.open_ms,
        report.any_strip_sliced,
        report.layers_count,
        report.signatures_count,
    );
    Ok(())
}

/// Render selected pages (1-based ranges) to PNG files in `out_dir`.
pub fn run_render(
    file: &Path,
    password: Option<String>,
    pages_spec: &str,
    dpi: f32,
    out_dir: &Path,
) -> ZunResult<()> {
    let actor = spawn_actor()?;
    let opened = actor.open_path(file.to_path_buf(), password)?;
    let indices = parse_page_ranges(pages_spec, opened.page_count, PrintPageSubset::All)?;
    let stem = file
        .file_stem()
        .map_or_else(|| "page".to_string(), |s| s.to_string_lossy().into_owned());
    for page_index in &indices {
        let out_file = out_dir.join(format!("{stem}_p{:04}.png", page_index + 1));
        actor.export_page_png(opened.doc_id, *page_index, dpi, out_file)?;
    }
    let _ = actor.close_doc(opened.doc_id);
    println!(
        "Rendered {} page(s) to {}",
        indices.len(),
        out_dir.display()
    );
    Ok(())
}

/// Extract Unicode text from a 1-based page number (or all pages when `page == 0`).
pub fn run_text(file: &Path, password: Option<String>, page: u32) -> ZunResult<()> {
    let actor = spawn_actor()?;
    let opened = actor.open_path(file.to_path_buf(), password)?;
    if page == 0 {
        for idx in 0..opened.page_count {
            let txt = actor.extract_text(opened.doc_id, idx)?;
            println!("=== Page {} ===\n{txt}", idx + 1);
        }
    } else if page <= opened.page_count {
        let txt = actor.extract_text(opened.doc_id, page - 1)?;
        println!("{txt}");
    } else {
        return Err(ZunError::InvalidArgument(format!(
            "Page {page} out of bounds (1..={})",
            opened.page_count
        )));
    }
    let _ = actor.close_doc(opened.doc_id);
    Ok(())
}

/// Search Unicode text across the entire PDF.
pub fn run_search(
    file: &Path,
    password: Option<String>,
    query: &str,
    match_case: bool,
    limit: usize,
    json: bool,
) -> ZunResult<()> {
    let actor = spawn_actor()?;
    let opened = actor.open_path(file.to_path_buf(), password)?;
    let matches = actor.search_document(opened.doc_id, query.to_string(), match_case, limit)?;
    let _ = actor.close_doc(opened.doc_id);
    if json {
        return print_json(&matches);
    }
    for m in &matches {
        println!("p.{}: {}", m.page_index + 1, m.snippet);
    }
    println!("{} match(es)", matches.len());
    Ok(())
}

/// Extract document table of contents (cycle-guarded).
pub fn run_toc(file: &Path, password: Option<String>, json: bool) -> ZunResult<()> {
    let actor = spawn_actor()?;
    let opened = actor.open_path(file.to_path_buf(), password)?;
    let toc = actor.extract_toc(opened.doc_id)?;
    let _ = actor.close_doc(opened.doc_id);
    if json {
        return print_json(&toc);
    }
    for entry in toc {
        let indent = "  ".repeat(usize::from(entry.level));
        let page_str = entry
            .page_index
            .map_or_else(|| "-".to_string(), |p| format!("p.{}", p + 1));
        println!("{indent}- {} ({page_str})", entry.title);
    }
    Ok(())
}

/// Inspect CAD/map Optional Content Group layers.
pub fn run_layers(file: &Path, password: Option<&str>, json: bool) -> ZunResult<()> {
    let report = match password {
        Some(p) => inspect_structure(file, &[p])?,
        None => inspect_structure(file, &[])?,
    };
    if json {
        return print_json(&report.ocg_layers);
    }
    for layer in &report.ocg_layers {
        println!(
            "[{}] {} ({}:{})",
            if layer.visible { "ON " } else { "OFF" },
            layer.name,
            layer.object_id.0,
            layer.object_id.1
        );
    }
    Ok(())
}

/// Extract spatial table text as TSV ready to paste into Excel/Sheets.
pub fn run_table_tsv(file: &Path, password: Option<String>, page: u32) -> ZunResult<()> {
    let actor = spawn_actor()?;
    let opened = actor.open_path(file.to_path_buf(), password)?;
    if page == 0 || page > opened.page_count {
        return Err(ZunError::InvalidArgument(format!(
            "Page {page} out of bounds (1..={})",
            opened.page_count
        )));
    }
    let tsv = actor.extract_table_tsv(opened.doc_id, page - 1, None)?;
    let _ = actor.close_doc(opened.doc_id);
    println!("{tsv}");
    Ok(())
}

struct TempFilesGuard(Vec<PathBuf>);

impl Drop for TempFilesGuard {
    fn drop(&mut self) {
        for path in self.0.drain(..) {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Merge multiple PDFs losslessly via `PDFium` `FPDF_ImportPages`.
pub fn run_merge(inputs: Vec<PathBuf>, password: Option<&str>, output: &Path) -> ZunResult<()> {
    let mut unlocked_temps = TempFilesGuard(Vec::new());
    let merge_paths: Vec<PathBuf> = if let Some(pw) = password.filter(|s| !s.is_empty()) {
        let mut resolved = Vec::with_capacity(inputs.len());
        for (idx, p) in inputs.iter().enumerate() {
            let enc = inspect_structure(p, &[pw]).is_ok_and(|r| r.encryption.is_encrypted);
            if enc {
                let tmp = std::env::temp_dir().join(format!(
                    "zunpdf_merge_{}_{}_{}.pdf",
                    std::process::id(),
                    zunpdf_core::next_temp_seq(),
                    idx
                ));
                unlocked_temps.0.push(tmp.clone());
                zunpdf_struct::decrypt_pdf_file(p, pw, &tmp)?;
                resolved.push(tmp);
            } else {
                resolved.push(p.clone());
            }
        }
        resolved
    } else {
        inputs
    };

    let actor = spawn_actor()?;
    actor.merge_files(merge_paths, output.to_path_buf())?;
    drop(unlocked_temps);
    println!("Merged into {}", output.display());
    Ok(())
}

/// Extract 1-based page ranges losslessly into a new PDF file.
pub fn run_split(
    input: PathBuf,
    password: Option<String>,
    pages: String,
    output: &Path,
) -> ZunResult<()> {
    let actor = spawn_actor()?;
    let count = actor.split_file(input, password, pages, output.to_path_buf())?;
    println!("Extracted {count} page(s) to {}", output.display());
    Ok(())
}

/// List OS printers or print/dry-run sheets using Windows GDI.
pub fn run_print(
    file: Option<PathBuf>,
    password: Option<String>,
    list_printers_only: bool,
    opts: PrintOptions,
    dry_run: bool,
) -> ZunResult<()> {
    if list_printers_only {
        let printers = list_system_printers()?;
        return print_json(&printers);
    }
    let target = file.ok_or_else(|| {
        ZunError::InvalidArgument("Input PDF file required unless --list-printers is set".into())
    })?;
    let copies = opts.copies;
    let actor = spawn_actor()?;
    let opened = actor.open_path(target, password)?;
    let sheets = actor.print_document(opened.doc_id, opts, 300.0, dry_run)?;
    let _ = actor.close_doc(opened.doc_id);
    println!(
        "{} {sheets} sheet(s) ({copies} copy/copies)",
        if dry_run {
            "Dry-run prepared"
        } else {
            "Spooled"
        }
    );
    Ok(())
}

/// Quick open + page-1 render micro-benchmark.
pub fn run_bench(file: &Path, password: Option<String>, dpi: f32, json: bool) -> ZunResult<()> {
    let t_open = Instant::now();
    let actor = spawn_actor()?;
    let opened = actor.open_path(file.to_path_buf(), password)?;
    let open_ms = t_open.elapsed().as_secs_f64() * 1000.0;

    let t_render = Instant::now();
    let frame = actor.render_page(opened.doc_id, 0, dpi, RenderPriority::VisibleViewport, None)?;
    let render_ms = t_render.elapsed().as_secs_f64() * 1000.0;
    let _ = actor.close_doc(opened.doc_id);

    let out = BenchOut {
        page_count: opened.page_count,
        dpi,
        width: frame.width,
        height: frame.height,
        open_ms,
        render_p1_ms: render_ms,
    };
    if json {
        return print_json(&out);
    }
    println!(
        "{}p @ {dpi} DPI ({}x{}): open={open_ms:.1} ms render_p1={render_ms:.1} ms",
        out.page_count, out.width, out.height
    );
    Ok(())
}
