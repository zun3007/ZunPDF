//! Office print sheet composition (`Grayscale`, `N-up`, `Booklet`, `Poster A3 -> 2xA4`) & spool dispatch.

use image::{Rgba, RgbaImage, imageops};
use pdfium_render::prelude::*;
use zunpdf_core::{
    PrintNUp, PrintOptions, PrintScaleMode, PrinterInfo, RgbaFrame, SafetyPolicy, ZunError,
    ZunResult, order_booklet_pages, parse_page_ranges,
};

use crate::render::render_page_rgba;

#[cfg(target_os = "windows")]
use crate::print_win32;

fn apply_grayscale(frame: &mut RgbaFrame) {
    for px in frame.pixels.chunks_exact_mut(4) {
        let lum = (u16::from(px[0]) * 77 + u16::from(px[1]) * 150 + u16::from(px[2]) * 29) >> 8;
        let gray = lum as u8;
        px[0] = gray;
        px[1] = gray;
        px[2] = gray;
    }
}

fn split_frame_poster_a3_to_2a4(frame: &RgbaFrame) -> Vec<RgbaFrame> {
    let Some(src) = RgbaImage::from_raw(frame.width, frame.height, frame.pixels.clone()) else {
        return vec![frame.clone()];
    };
    let w = frame.width.max(2);
    let h = frame.height.max(2);
    if w >= h {
        let bleed = ((w as f32) * 0.04).round() as u32;
        let half_w = w / 2;
        let left_w = (half_w + bleed).min(w);
        let right_x = half_w.saturating_sub(bleed);
        let right_w = w - right_x;
        let left = imageops::crop_imm(&src, 0, 0, left_w, h).to_image();
        let right = imageops::crop_imm(&src, right_x, 0, right_w, h).to_image();
        vec![frame_from_image(left), frame_from_image(right)]
    } else {
        let bleed = ((h as f32) * 0.04).round() as u32;
        let half_h = h / 2;
        let top_h = (half_h + bleed).min(h);
        let bot_y = half_h.saturating_sub(bleed);
        let bot_h = h - bot_y;
        let top = imageops::crop_imm(&src, 0, 0, w, top_h).to_image();
        let bottom = imageops::crop_imm(&src, 0, bot_y, w, bot_h).to_image();
        vec![frame_from_image(top), frame_from_image(bottom)]
    }
}

fn frame_from_image(img: RgbaImage) -> RgbaFrame {
    let width = img.width();
    let height = img.height();
    RgbaFrame {
        width,
        height,
        stride: width * 4,
        pixels: img.into_raw(),
    }
}

fn compose_nup_sheet(
    chunk: &[Option<RgbaFrame>],
    cols: u32,
    rows: u32,
    sheet_w: u32,
    sheet_h: u32,
) -> RgbaFrame {
    let mut canvas = RgbaImage::from_pixel(sheet_w, sheet_h, Rgba([255, 255, 255, 255]));
    let cell_w = sheet_w / cols;
    let cell_h = sheet_h / rows;
    let pad = 24;

    for (slot_idx, maybe_frame) in chunk.iter().enumerate() {
        let Some(frame) = maybe_frame else {
            continue;
        };
        let Some(src) = RgbaImage::from_raw(frame.width, frame.height, frame.pixels.clone()) else {
            continue;
        };
        let max_w = cell_w.saturating_sub(pad * 2).max(16);
        let max_h = cell_h.saturating_sub(pad * 2).max(16);
        let scale = f64::min(
            f64::from(max_w) / f64::from(frame.width.max(1)),
            f64::from(max_h) / f64::from(frame.height.max(1)),
        );
        let dst_w = ((f64::from(frame.width) * scale).round() as u32).max(1);
        let dst_h = ((f64::from(frame.height) * scale).round() as u32).max(1);
        let resized = imageops::resize(&src, dst_w, dst_h, imageops::FilterType::Triangle);

        let col = (slot_idx as u32) % cols;
        let row = (slot_idx as u32) / cols;
        let origin_x = col * cell_w + (cell_w.saturating_sub(dst_w)) / 2;
        let origin_y = row * cell_h + (cell_h.saturating_sub(dst_h)) / 2;
        imageops::overlay(
            &mut canvas,
            &resized,
            i64::from(origin_x),
            i64::from(origin_y),
        );
    }

    frame_from_image(canvas)
}

fn sanitize_print_dpi(dpi: f32) -> f32 {
    if dpi.is_finite() {
        dpi.clamp(36.0, 600.0)
    } else {
        150.0
    }
}

fn compose_nup_sheets(
    mut pages: Vec<Option<RgbaFrame>>,
    n_up: PrintNUp,
    dpi: f32,
) -> Vec<RgbaFrame> {
    let dpi = sanitize_print_dpi(dpi);
    let a4_w = ((8.27 * dpi).round() as u32).max(200);
    let a4_h = ((11.69 * dpi).round() as u32).max(280);
    let (per_sheet, cols, rows, sheet_w, sheet_h) = match n_up {
        PrintNUp::One => {
            return pages
                .into_iter()
                .map(|maybe| {
                    maybe.unwrap_or_else(|| RgbaFrame {
                        width: a4_w,
                        height: a4_h,
                        stride: a4_w * 4,
                        pixels: vec![255; (a4_w as usize) * (a4_h as usize) * 4],
                    })
                })
                .collect();
        }
        // 2-up / saddle-stitch booklet uses landscape sheet (2 columns side-by-side)
        PrintNUp::Two => (2, 2, 1, a4_h, a4_w),
        PrintNUp::Four => (4, 2, 2, a4_w, a4_h),
    };

    let mut out = Vec::with_capacity(pages.len().div_ceil(per_sheet));
    while !pages.is_empty() {
        let split_at = per_sheet.min(pages.len());
        let chunk: Vec<Option<RgbaFrame>> = pages.drain(..split_at).collect();
        out.push(compose_nup_sheet(&chunk, cols, rows, sheet_w, sheet_h));
    }
    out
}

fn normalize_single_sheet(frame: RgbaFrame, opts: &PrintOptions, dpi: f32) -> RgbaFrame {
    let dpi = sanitize_print_dpi(dpi);
    let (fw, fh, fstride) = (frame.width, frame.height, frame.stride);
    let Some(mut src) = RgbaImage::from_raw(fw, fh, frame.pixels) else {
        return RgbaFrame {
            width: fw,
            height: fh,
            stride: fstride,
            pixels: vec![255; (fstride as usize).saturating_mul(fh as usize)],
        };
    };
    if opts.auto_rotate && src.width() > src.height() && opts.n_up == PrintNUp::One && !opts.booklet
    {
        src = imageops::rotate90(&src);
    }

    let a4_w = ((8.27 * dpi).round() as u32).max(200);
    let a4_h = ((11.69 * dpi).round() as u32).max(280);
    match opts.scale {
        PrintScaleMode::Actual => {
            let mut sheet = RgbaImage::from_pixel(a4_w, a4_h, Rgba([255, 255, 255, 255]));
            let copy_w = src.width().min(a4_w);
            let copy_h = src.height().min(a4_h);
            let cropped = imageops::crop_imm(&src, 0, 0, copy_w, copy_h).to_image();
            let ox = i64::from(a4_w.saturating_sub(copy_w) / 2);
            let oy = i64::from(a4_h.saturating_sub(copy_h) / 2);
            imageops::overlay(&mut sheet, &cropped, ox, oy);
            frame_from_image(sheet)
        }
        PrintScaleMode::ShrinkToA4 => {
            let mut sheet = RgbaImage::from_pixel(a4_w, a4_h, Rgba([255, 255, 255, 255]));
            let margin = (a4_w / 28).max(8);
            let max_w = a4_w.saturating_sub(margin * 2).max(16);
            let max_h = a4_h.saturating_sub(margin * 2).max(16);
            let scale = f64::min(
                1.0,
                f64::min(
                    f64::from(max_w) / f64::from(src.width().max(1)),
                    f64::from(max_h) / f64::from(src.height().max(1)),
                ),
            );
            let dst_w = ((f64::from(src.width()) * scale).round() as u32).max(1);
            let dst_h = ((f64::from(src.height()) * scale).round() as u32).max(1);
            let placed = if scale < 0.999 {
                imageops::resize(&src, dst_w, dst_h, imageops::FilterType::Triangle)
            } else {
                src
            };
            let ox = i64::from(a4_w.saturating_sub(placed.width()) / 2);
            let oy = i64::from(a4_h.saturating_sub(placed.height()) / 2);
            imageops::overlay(&mut sheet, &placed, ox, oy);
            frame_from_image(sheet)
        }
        PrintScaleMode::FitToPage | PrintScaleMode::PosterA3To2A4 => frame_from_image(src),
    }
}

#[derive(Clone, Copy)]
struct NupSheetGeometry {
    n_up: PrintNUp,
    per_sheet: usize,
    cols: u32,
    rows: u32,
    sheet_w: u32,
    sheet_h: u32,
    a4_w: u32,
    a4_h: u32,
}

fn nup_sheet_geometry(n_up: PrintNUp, dpi: f32) -> NupSheetGeometry {
    let dpi = sanitize_print_dpi(dpi);
    let a4_w = ((8.27 * dpi).round() as u32).max(200);
    let a4_h = ((11.69 * dpi).round() as u32).max(280);
    let (per_sheet, cols, rows, sheet_w, sheet_h) = match n_up {
        PrintNUp::One => (1, 1, 1, a4_w, a4_h),
        // 2-up / saddle-stitch booklet uses landscape sheet (2 columns side-by-side)
        PrintNUp::Two => (2, 2, 1, a4_h, a4_w),
        PrintNUp::Four => (4, 2, 2, a4_w, a4_h),
    };
    NupSheetGeometry {
        n_up,
        per_sheet,
        cols,
        rows,
        sheet_w,
        sheet_h,
        a4_w,
        a4_h,
    }
}

fn take_next_sheet(buf: &mut Vec<Option<RgbaFrame>>, geo: NupSheetGeometry) -> RgbaFrame {
    let split_at = geo.per_sheet.min(buf.len());
    let chunk: Vec<Option<RgbaFrame>> = buf.drain(..split_at).collect();
    if geo.n_up == PrintNUp::One {
        return chunk
            .into_iter()
            .next()
            .flatten()
            .unwrap_or_else(|| RgbaFrame {
                width: geo.a4_w,
                height: geo.a4_h,
                stride: geo.a4_w * 4,
                pixels: vec![255; (geo.a4_w as usize) * (geo.a4_h as usize) * 4],
            });
    }
    compose_nup_sheet(&chunk, geo.cols, geo.rows, geo.sheet_w, geo.sheet_h)
}

fn render_ordered_slot(
    doc: &PdfDocument<'_>,
    maybe_idx: Option<u32>,
    opts: &PrintOptions,
    dpi: f32,
    policy: &SafetyPolicy,
    out: &mut Vec<Option<RgbaFrame>>,
) -> ZunResult<()> {
    let Some(page_idx) = maybe_idx else {
        out.push(None);
        return Ok(());
    };
    let idx_i32 = i32::try_from(page_idx)
        .map_err(|_| ZunError::InvalidArgument(format!("Page index overflow: {page_idx}")))?;
    let page = doc
        .pages()
        .get(idx_i32)
        .map_err(|err| ZunError::PdfOpen(format!("Page load failed: {err}")))?;
    let mut frame = render_page_rgba(&page, dpi, policy)?;
    if opts.grayscale {
        apply_grayscale(&mut frame);
    }
    if opts.scale == PrintScaleMode::PosterA3To2A4 && !opts.booklet {
        for tile in split_frame_poster_a3_to_2a4(&frame) {
            out.push(Some(tile));
        }
    } else {
        out.push(Some(normalize_single_sheet(frame, opts, dpi)));
    }
    Ok(())
}

/// Render selected pages into physical print sheets honoring grayscale, auto-rotate, booklet, poster A3, and N-up.
pub fn prepare_print_frames(
    doc: &PdfDocument<'_>,
    opts: &PrintOptions,
    dpi: f32,
    policy: &SafetyPolicy,
) -> ZunResult<Vec<RgbaFrame>> {
    let total_pages = doc.pages().len().max(0) as u32;
    let selected = parse_page_ranges(&opts.page_ranges, total_pages, opts.subset)?;
    let ordered: Vec<Option<u32>> = if opts.booklet {
        order_booklet_pages(&selected)
    } else {
        selected.into_iter().map(Some).collect()
    };

    let mut rendered: Vec<Option<RgbaFrame>> = Vec::new();
    for maybe_idx in ordered {
        render_ordered_slot(doc, maybe_idx, opts, dpi, policy, &mut rendered)?;
    }

    let eff_nup = if opts.booklet && opts.n_up == PrintNUp::One {
        PrintNUp::Two
    } else {
        opts.n_up
    };
    Ok(compose_nup_sheets(rendered, eff_nup, dpi))
}

/// Stream-render and spool sheets in O(1) physical sheet memory (`1..4` source pages live at once).
pub fn print_document_streaming(
    doc: &PdfDocument<'_>,
    doc_title: &str,
    opts: &PrintOptions,
    dpi: f32,
    policy: &SafetyPolicy,
    dry_run: bool,
) -> ZunResult<u32> {
    let total_pages = doc.pages().len().max(0) as u32;
    let selected = parse_page_ranges(&opts.page_ranges, total_pages, opts.subset)?;
    let ordered: Vec<Option<u32>> = if opts.booklet {
        order_booklet_pages(&selected)
    } else {
        selected.into_iter().map(Some).collect()
    };
    if ordered.is_empty() {
        return Err(ZunError::InvalidArgument(
            "No rendered sheets to print".to_string(),
        ));
    }

    let eff_nup = if opts.booklet && opts.n_up == PrintNUp::One {
        PrintNUp::Two
    } else {
        opts.n_up
    };
    let geo = nup_sheet_geometry(eff_nup, dpi);
    let slot_count: usize = ordered
        .iter()
        .map(|slot| {
            if slot.is_some() && opts.scale == PrintScaleMode::PosterA3To2A4 && !opts.booklet {
                2
            } else {
                1
            }
        })
        .sum();
    let expected_sheets = u32::try_from(slot_count.div_ceil(geo.per_sheet)).unwrap_or(u32::MAX);
    if dry_run {
        return Ok(expected_sheets);
    }

    #[cfg(target_os = "windows")]
    {
        const MAX_COPY_CACHE_SHEETS: u32 = 8;
        const MAX_COPY_CACHE_BYTES: usize = 256 * 1024 * 1024;
        let spooler =
            print_win32::Win32PrintSpooler::start(opts.printer_name.as_deref(), doc_title)?;
        let copy_count = opts.copies.clamp(1, 999);
        let sheet_bytes = (geo.sheet_w as usize)
            .saturating_mul(geo.sheet_h as usize)
            .saturating_mul(4);
        let cache_copies = copy_count > 1
            && expected_sheets <= MAX_COPY_CACHE_SHEETS
            && (expected_sheets as usize).saturating_mul(sheet_bytes) <= MAX_COPY_CACHE_BYTES;

        if cache_copies {
            let mut cached_sheets = Vec::with_capacity(expected_sheets as usize);
            let mut buf: Vec<Option<RgbaFrame>> = Vec::with_capacity(geo.per_sheet + 1);
            for &maybe_idx in &ordered {
                render_ordered_slot(doc, maybe_idx, opts, dpi, policy, &mut buf)?;
                while buf.len() >= geo.per_sheet {
                    let prepared = spooler.prepare_sheet(&take_next_sheet(&mut buf, geo))?;
                    spooler.write_prepared_sheet(&prepared)?;
                    cached_sheets.push(prepared);
                }
            }
            while !buf.is_empty() {
                let prepared = spooler.prepare_sheet(&take_next_sheet(&mut buf, geo))?;
                spooler.write_prepared_sheet(&prepared)?;
                cached_sheets.push(prepared);
            }
            for _ in 1..copy_count {
                for prepared in &cached_sheets {
                    spooler.write_prepared_sheet(prepared)?;
                }
            }
        } else {
            for _ in 0..copy_count {
                let mut buf: Vec<Option<RgbaFrame>> = Vec::with_capacity(geo.per_sheet + 1);
                for &maybe_idx in &ordered {
                    render_ordered_slot(doc, maybe_idx, opts, dpi, policy, &mut buf)?;
                    while buf.len() >= geo.per_sheet {
                        spooler.write_sheet(&take_next_sheet(&mut buf, geo))?;
                    }
                }
                while !buf.is_empty() {
                    spooler.write_sheet(&take_next_sheet(&mut buf, geo))?;
                }
            }
        }
        Ok(expected_sheets)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (doc_title, geo);
        Err(ZunError::InvalidArgument(
            "Native OS GDI printing is currently implemented on Windows".to_string(),
        ))
    }
}

/// Enumerate local and network OS printers.
pub fn list_system_printers() -> ZunResult<Vec<PrinterInfo>> {
    #[cfg(target_os = "windows")]
    {
        print_win32::list_printers()
    }
    #[cfg(not(target_os = "windows"))]
    {
        Ok(Vec::new())
    }
}

/// Send prepared RGBA sheets to the selected OS printer (or return sheet count in `dry_run`).
pub fn dispatch_print_job(
    printer_name: Option<&str>,
    doc_title: &str,
    frames: &[RgbaFrame],
    copies: u16,
    dry_run: bool,
) -> ZunResult<u32> {
    let sheet_count = u32::try_from(frames.len()).unwrap_or(u32::MAX);
    if dry_run {
        return Ok(sheet_count);
    }
    #[cfg(target_os = "windows")]
    {
        print_win32::print_frames_gdi(printer_name, doc_title, frames, copies)?;
        Ok(sheet_count)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (printer_name, doc_title, copies);
        Err(ZunError::InvalidArgument(
            "Native OS GDI printing is currently implemented on Windows".to_string(),
        ))
    }
}
