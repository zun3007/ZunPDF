//! Inline PDF text block inspection, vector editing, and scan-inpaint mutation engine.

use std::io::Cursor;

use image::{DynamicImage, RgbaImage};
use pdfium_render::prelude::*;
use unicode_normalization::UnicodeNormalization;
use zunpdf_core::{
    EditBackdropKind, EditableTextBlock, OcrTextBlock, PdfRect, SafetyPolicy, TableLineSegments,
    TextEditCommit, ZunError, ZunResult,
};

use crate::edit_layout::{
    ParagraphCluster, WrappedLayout, angle_diff_deg, cluster_lines, cluster_paragraphs,
    compute_collision_bounds, extract_text_pieces, join_line_text, layout_wrapped_text,
    line_align_offset, line_position_for_index, line_step_vector, measure_first_line_visual_top,
    p_ctx, pt, rotated_baseline_anchor,
};
use crate::font_match::{FontMatchSpec, load_matched_vietnamese_font};
use crate::office_ops::encode_rgba_as_jpeg;
use crate::render::{inspect_page_metrics, render_page_rgba_options};
use crate::scan_inpaint::{
    composite_optical_glyphs, estimate_raster_text_style, image_px_to_pdf_point,
    inpaint_paper_patch, pdf_rect_to_image_px_box,
};
use crate::text::{to_core_rect, union_rects};
use crate::vector_rules::{clamp_bounds_against_ruling_walls, extract_page_ruling_lines};

type PdfiumColor = pdfium_render::prelude::PdfColor;

struct TextLineStyle {
    font: PdfFontToken,
    size_pt: f32,
    color: PdfiumColor,
    angle_deg: f32,
    invisible: bool,
}

struct ScanCtx<'a> {
    spec: &'a FontMatchSpec<'a>,
    layout: &'a WrappedLayout,
    anchor: (f32, f32),
    commit: &'a TextEditCommit,
    draw_rect: PdfRect,
    img_matrix: &'a PdfMatrix,
    img_dims: (u32, u32),
    draw_box_px: (u32, u32, u32, u32),
}

fn find_scan_image(
    doc: &PdfDocument<'_>,
    page: &PdfPage<'_>,
    min_area: f32,
    filter: Option<PdfRect>,
) -> Option<(usize, PdfMatrix, RgbaImage)> {
    let mut best: Option<(usize, f32, PdfMatrix, DynamicImage)> = None;
    for idx in 0..page.objects().len() {
        let Ok(obj) = page.objects().get(idx) else {
            continue;
        };
        let Some(img) = obj.as_image_object() else {
            continue;
        };
        let Ok(bounds) = obj.bounds() else { continue };
        let orect = to_core_rect(bounds.to_rect());
        let score = filter.map_or_else(
            || orect.area(),
            |fr| orect.intersect(fr).map_or(0.0, PdfRect::area),
        );
        if score <= min_area || best.as_ref().is_some_and(|(_, ba, _, _)| score <= *ba) {
            continue;
        }
        let Ok(mat) = img.matrix() else { continue };
        let Ok(dimg) = img
            .get_raw_image()
            .or_else(|_| img.get_processed_image(doc))
        else {
            continue;
        };
        best = Some((idx, score, mat, dimg));
    }
    best.map(|(idx, _, m, d)| (idx, m, d.to_rgba8()))
}

fn build_editable_block(
    idx: usize,
    page_index: u32,
    page_box: PdfRect,
    para: &ParagraphCluster,
    scan_img: Option<&(usize, PdfMatrix, RgbaImage)>,
) -> EditableTextBlock {
    let first = &para.1[0].2[0];
    let is_scan = first.is_invisible && scan_img.is_some();
    let text = para
        .1
        .iter()
        .map(|l| join_line_text(&l.2))
        .collect::<Vec<_>>()
        .join("\n");
    let line_height_pt = if para.1.len() >= 2 {
        (para.1[0].1 - para.1[1].1)
            .abs()
            .max(first.font_size_pt * 1.1)
    } else {
        first.font_size_pt * 1.22
    };
    let src_ids = para
        .1
        .iter()
        .flat_map(|l| l.2.iter().map(|p| p.obj_idx))
        .collect();
    let [mut is_bold, mut is_italic, mut is_serif, is_monospace] = first.style;
    let (mut text_color_rgb, mut sampled_bg_rgb) = (first.rgb, [255, 255, 255]);
    if is_scan
        && let Some((_, mat, rgba)) = scan_img
        && let Some(bpx) = pdf_rect_to_image_px_box(mat, rgba.width(), rgba.height(), para.0)
    {
        let st = estimate_raster_text_style(rgba, bpx);
        (sampled_bg_rgb, text_color_rgb) = (st.paper_rgb, st.ink_rgb);
        (is_bold, is_italic, is_serif) = (
            is_bold | st.is_bold,
            is_italic | st.is_italic,
            is_serif | st.is_serif,
        );
    }
    let backdrop = if is_scan {
        EditBackdropKind::PreOcredScan
    } else {
        EditBackdropKind::VectorDigital
    };
    EditableTextBlock {
        block_id: format!("p{page_index}_b{idx}"),
        page_index,
        rect: para.0,
        max_right_pt: page_box.right,
        max_bottom_pt: page_box.bottom,
        text,
        font_family: first.font_family.clone(),
        font_size_pt: first.font_size_pt,
        line_height_pt,
        is_bold,
        is_italic,
        is_serif,
        is_monospace,
        text_color_rgb,
        sampled_bg_rgb,
        angle_deg: first.angle_deg,
        source_object_indices: src_ids,
        backdrop,
    }
}

/// Inspect editable text blocks on `page`, clustering line/paragraph handles and collision limits.
pub fn inspect_page_editable_blocks(
    doc: &PdfDocument<'_>,
    page: &PdfPage<'_>,
    page_index: u32,
) -> ZunResult<Vec<EditableTextBlock>> {
    let metrics = inspect_page_metrics(page, page_index);
    let page_box = metrics
        .media_box
        .intersect(metrics.crop_box)
        .unwrap_or(metrics.media_box);
    let min_area = metrics.media_box.area().max(1.0) * 0.55;
    let scan_img = (metrics.union_img_coverage >= 0.55)
        .then(|| find_scan_image(doc, page, min_area, None))
        .flatten();
    let ruling_lines = extract_page_ruling_lines(page);
    let pieces: Vec<_> = extract_text_pieces(page)
        .into_iter()
        .filter(|p| !p.is_invisible || scan_img.is_some())
        .collect();
    let paras = cluster_paragraphs(cluster_lines(pieces, &ruling_lines.vertical));
    let mut blocks: Vec<_> = paras
        .iter()
        .enumerate()
        .map(|(i, p)| build_editable_block(i, page_index, page_box, p, scan_img.as_ref()))
        .collect();
    compute_collision_bounds(&mut blocks, page_box, Some(&ruling_lines));
    Ok(blocks)
}

/// Synthesize editable blocks from cached live OCR blocks when the PDF has no committed `Tr 3` layer yet.
#[must_use]
pub fn editable_blocks_from_ocr(
    doc: &PdfDocument<'_>,
    page: &PdfPage<'_>,
    page_index: u32,
    ocr_blocks: &[OcrTextBlock],
    cached_lines: Option<&TableLineSegments>,
) -> Vec<EditableTextBlock> {
    let metrics = inspect_page_metrics(page, page_index);
    let page_box = metrics
        .media_box
        .intersect(metrics.crop_box)
        .unwrap_or(metrics.media_box);
    let min_area = metrics.media_box.area().max(1.0) * 0.55;
    let scan_img = (metrics.union_img_coverage >= 0.55)
        .then(|| find_scan_image(doc, page, min_area, None))
        .flatten();
    let owned_lines;
    let ruling_lines = if let Some(l) = cached_lines {
        l
    } else {
        owned_lines = extract_page_ruling_lines(page);
        &owned_lines
    };
    let mut out = Vec::new();
    for blk in ocr_blocks {
        let trimmed = blk.text.trim();
        if trimmed.is_empty() {
            continue;
        }
        let raw = blk.tight_bbox_pt.unwrap_or(blk.bbox_pt);
        let rect = PdfRect::new(raw[0], raw[1], raw[2], raw[3]);
        let rot_90 = matches!(
            metrics.rotation,
            zunpdf_core::PageRotation::Deg90 | zunpdf_core::PageRotation::Deg270
        ) || (blk.angle_deg.abs() - 90.0).abs() < 25.0;
        let span = if rot_90 { rect.width() } else { rect.height() };
        let font_size = (span * 0.85).clamp(4.0, 96.0);
        let local_scan;
        let matched_scan = if scan_img.is_some() {
            scan_img.as_ref()
        } else {
            local_scan = find_scan_image(doc, page, 0.0, Some(rect));
            local_scan.as_ref()
        };
        let (text_color_rgb, sampled_bg_rgb, backdrop) = if let Some((_, mat, rgba)) = matched_scan
        {
            if let Some(px_box) = pdf_rect_to_image_px_box(mat, rgba.width(), rgba.height(), rect) {
                let st = estimate_raster_text_style(rgba, px_box);
                (st.ink_rgb, st.paper_rgb, EditBackdropKind::PreOcredScan)
            } else {
                ([24, 24, 28], [255, 255, 255], EditBackdropKind::RawScan)
            }
        } else {
            ([24, 24, 28], [255, 255, 255], EditBackdropKind::RawScan)
        };
        let block_id = format!("p{page_index}_ocr_{}", out.len());
        out.push(EditableTextBlock {
            block_id,
            page_index,
            rect,
            max_right_pt: page_box.right,
            max_bottom_pt: page_box.bottom,
            text: trimmed.to_string(),
            font_family: "Arial".to_string(),
            font_size_pt: font_size,
            line_height_pt: font_size * 1.22,
            is_bold: false,
            is_italic: false,
            is_serif: false,
            is_monospace: false,
            text_color_rgb,
            sampled_bg_rgb,
            angle_deg: blk.angle_deg,
            source_object_indices: Vec::new(),
            backdrop,
        });
    }
    compute_collision_bounds(&mut out, page_box, Some(ruling_lines));
    out
}

fn obj_overlaps_orig(obj: &PdfPageObject<'_>, orig: PdfRect) -> bool {
    let Some(b) = obj.as_text_object().and_then(|_| obj.bounds().ok()) else {
        return false;
    };
    let r = to_core_rect(b.to_rect());
    let (cx, cy) = (
        f32::midpoint(r.left, r.right),
        f32::midpoint(r.bottom, r.top),
    );
    let (pl, pb, pr, pt_) = (
        orig.left - 1.5,
        orig.bottom - 1.5,
        orig.right + 1.5,
        orig.top + 1.5,
    );
    ((pl..=pr).contains(&cx) && (pb..=pt_).contains(&cy))
        || r.intersect(PdfRect::new(pl, pb, pr, pt_)).is_some()
}

fn resolve_target_indices(page: &PdfPage<'_>, commit: &TextEditCommit) -> Vec<usize> {
    let len = page.objects().len();
    let ok = |i: usize| {
        i < len
            && page
                .objects()
                .get(i)
                .is_ok_and(|o| obj_overlaps_orig(&o, commit.orig_rect))
    };
    let src = &commit.source_object_indices;
    let mut indices: Vec<_> = if !src.is_empty() && src.iter().all(|&i| ok(i as usize)) {
        src.iter().map(|&i| i as usize).collect()
    } else {
        (0..len).filter(|&i| ok(i)).collect()
    };
    indices.sort_unstable();
    indices.dedup();
    indices
}

fn existing_baseline_anchor(
    page: &PdfPage<'_>,
    indices: &[usize],
    commit: &TextEditCommit,
) -> Option<(f32, f32)> {
    let mut rects = Vec::new();
    let mut candidates = Vec::new();
    for &idx in indices {
        let Ok(obj) = page.objects().get(idx) else {
            continue;
        };
        let Some(tobj) = obj.as_text_object() else {
            continue;
        };
        let (Ok(b), Ok(mat)) = (tobj.bounds(), tobj.matrix()) else {
            continue;
        };
        let r = to_core_rect(b.to_rect());
        rects.push(r);
        candidates.push((r, mat));
    }
    let union = union_rects(&rects)?;
    let er = commit.orig_rect;
    let same_box = (union.left - er.left).abs() <= 0.75
        && (union.right - er.right).abs() <= 0.75
        && (union.top - er.top).abs() <= 0.75
        && (union.bottom - er.bottom).abs() <= 0.75;
    if !same_box {
        return None;
    }
    let rad = commit.angle_deg.to_radians();
    let (cos_a, sin_a) = (rad.cos(), rad.sin());
    let best = candidates.into_iter().max_by(|(_, ma), (_, mb)| {
        let by_a = -ma.e() * sin_a + ma.f() * cos_a;
        let by_b = -mb.e() * sin_a + mb.f() * cos_a;
        let al_a = ma.e() * cos_a + ma.f() * sin_a;
        let al_b = mb.e() * cos_a + mb.f() * sin_a;
        by_a.total_cmp(&by_b).then_with(|| al_b.total_cmp(&al_a))
    })?;
    let raw_ang = best.1.b().atan2(best.1.a()).to_degrees();
    (angle_diff_deg(raw_ang, commit.angle_deg) <= 1.0).then_some((best.1.e(), best.1.f()))
}

fn append_text_line<'a>(
    doc: &PdfDocument<'a>,
    objs: &mut PdfPageObjects<'a>,
    insert_at: Option<&mut usize>,
    line: &str,
    style: &TextLineStyle,
    pos: (f32, f32),
) -> ZunResult<()> {
    let mut tobj = p_ctx(
        PdfPageTextObject::new(doc, line, style.font, pt(style.size_pt)),
        "Create text",
    )?;
    let _ = tobj.set_fill_color(style.color);
    if style.invisible {
        let _ = tobj.set_render_mode(PdfPageTextRenderMode::Invisible);
    }
    if style.angle_deg.abs() > 0.25 {
        p_ctx(
            tobj.rotate_counter_clockwise_degrees(style.angle_deg),
            "Rotate text",
        )?;
    }
    p_ctx(tobj.translate(pt(pos.0), pt(pos.1)), "Translate text")?;
    if let Some(idx) = insert_at {
        p_ctx(
            objs.insert_object_at_index(*idx, PdfPageObject::Text(tobj)),
            "Insert text",
        )?;
        *idx += 1;
    } else {
        p_ctx(objs.add_text_object(tobj), "Add text")?;
    }
    Ok(())
}

fn resolve_vector_anchor(
    page: &PdfPage<'_>,
    indices: &[usize],
    visual_top: f32,
    commit: &TextEditCommit,
) -> (f32, f32) {
    let (rx, ry) = rotated_baseline_anchor(commit.orig_rect, visual_top, commit.angle_deg);
    let Some((ex, ey)) = existing_baseline_anchor(page, indices, commit) else {
        return (rx, ry);
    };
    match commit.text_align.as_deref().map(str::trim) {
        Some("center" | "right") if commit.angle_deg.abs() <= 0.25 => (commit.orig_rect.left, ey),
        Some("center" | "right") => {
            let rad = commit.angle_deg.to_radians();
            let (cos_a, sin_a) = (rad.cos(), rad.sin());
            let (along, perp) = (rx * cos_a + ry * sin_a, -ex * sin_a + ey * cos_a);
            (along * cos_a - perp * sin_a, along * sin_a + perp * cos_a)
        }
        _ => (ex, ey),
    }
}

fn apply_vector_edit<'a>(
    doc: &PdfDocument<'a>,
    page: &mut PdfPage<'a>,
    font: PdfFontToken,
    ascent_pt: f32,
    layout: &WrappedLayout,
    commit: &TextEditCommit,
) -> ZunResult<()> {
    let indices = resolve_target_indices(page, commit);
    let visual_top = measure_first_line_visual_top(doc, layout, font, ascent_pt);
    let anchor = resolve_vector_anchor(page, &indices, visual_top, commit);
    let step = line_step_vector(commit.angle_deg, layout.line_height_pt);
    let [r, g, b] = commit.text_color_rgb;
    let style = TextLineStyle {
        font,
        size_pt: layout.font_size_pt,
        color: PdfiumColor::new(r, g, b, 255),
        angle_deg: commit.angle_deg,
        invisible: false,
    };
    let objs = page.objects_mut();
    let mut insert_at = indices.first().copied().unwrap_or(objs.len());
    for i in indices.into_iter().rev() {
        let _ = objs.remove_object_at_index(i);
    }
    insert_at = insert_at.min(objs.len());
    for (i, line) in layout.lines.iter().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let off = line_align_offset(layout, i, commit);
        let pos = line_position_for_index(anchor, step, commit.angle_deg, i, off);
        append_text_line(doc, objs, Some(&mut insert_at), line, &style, pos)?;
    }
    p_ctx(page.regenerate_content(), "Regenerate content")
}

fn sample_coverage_from_frame(
    ctx: &ScanCtx<'_>,
    frame: &zunpdf_core::RgbaFrame,
    rw: f32,
    rh: f32,
) -> Vec<u8> {
    let (x0, y0, x1, y1) = ctx.draw_box_px;
    let (pw, ph) = ((x1 - x0).max(1), (y1 - y0).max(1));
    let mut cov = vec![0_u8; (pw as usize) * (ph as usize)];
    for row in 0..ph {
        for col in 0..pw {
            let (px, py) = ((x0 + col) as f32 + 0.5, (y0 + row) as f32 + 0.5);
            let (xp, yp) =
                image_px_to_pdf_point(ctx.img_matrix, ctx.img_dims.0, ctx.img_dims.1, px, py);
            let (fx, fy) = (
                ((xp - ctx.draw_rect.left) / rw) * frame.width as f32,
                ((ctx.draw_rect.top - yp) / rh) * frame.height as f32,
            );
            if fx < 0.0 || fy < 0.0 || fx >= frame.width as f32 || fy >= frame.height as f32 {
                continue;
            }
            let (sx, sy) = (
                (fx as u32).min(frame.width.saturating_sub(1)),
                (fy as u32).min(frame.height.saturating_sub(1)),
            );
            let off = (sy as usize * frame.width as usize + sx as usize) * 4;
            let lum = (299_u32 * u32::from(frame.pixels[off])
                + 587 * u32::from(frame.pixels[off + 1])
                + 114 * u32::from(frame.pixels[off + 2]))
                / 1000;
            cov[(row as usize) * (pw as usize) + (col as usize)] =
                255_u32.saturating_sub(lum) as u8;
        }
    }
    cov
}

fn render_scan_glyph_coverage(pdfium: &Pdfium, ctx: &ScanCtx<'_>) -> ZunResult<Vec<u8>> {
    let mut scratch = p_ctx(pdfium.create_new_pdf(), "Scratch PDF")?;
    let sfont = load_matched_vietnamese_font(&mut scratch, ctx.spec);
    let (rw, rh) = (
        ctx.draw_rect.width().max(4.0),
        ctx.draw_rect.height().max(4.0),
    );
    let step = line_step_vector(ctx.commit.angle_deg, ctx.layout.line_height_pt);
    let style = TextLineStyle {
        font: sfont,
        size_pt: ctx.layout.font_size_pt,
        color: PdfiumColor::BLACK,
        angle_deg: ctx.commit.angle_deg,
        invisible: false,
    };
    {
        let mut sp = p_ctx(
            scratch
                .pages_mut()
                .create_page_at_start(PdfPagePaperSize::Custom(pt(rw), pt(rh))),
            "Scratch page",
        )?;
        for (i, line) in ctx.layout.lines.iter().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            let off = line_align_offset(ctx.layout, i, ctx.commit);
            let abs = line_position_for_index(ctx.anchor, step, ctx.commit.angle_deg, i, off);
            let pos = (abs.0 - ctx.draw_rect.left, abs.1 - ctx.draw_rect.bottom);
            append_text_line(&scratch, sp.objects_mut(), None, line, &style, pos)?;
        }
        p_ctx(sp.regenerate_content(), "Scratch regen")?;
    }
    let (x0, y0, x1, y1) = ctx.draw_box_px;
    let (pw, ph) = ((x1 - x0).max(1), (y1 - y0).max(1));
    let dpi = ((pw as f32 / rw).max(ph as f32 / rh) * 72.0).clamp(144.0, 600.0);
    let sp0 = p_ctx(scratch.pages().get(0), "Scratch get")?;
    let frame = render_page_rgba_options(&sp0, dpi, &SafetyPolicy::default(), false)?;
    Ok(sample_coverage_from_frame(ctx, &frame, rw, rh))
}

fn replace_scan_image_and_tr3<'a>(
    doc: &PdfDocument<'a>,
    page: &mut PdfPage<'a>,
    img: (usize, PdfMatrix, RgbaImage),
    tr3: (PdfFontToken, (f32, f32)),
    layout: &WrappedLayout,
    commit: &TextEditCommit,
) -> ZunResult<()> {
    let ((img_idx, img_matrix, rgba), (tr3_font, anchor)) = (img, tr3);
    let jpeg_buf = encode_rgba_as_jpeg(&rgba, 90)?;
    let mut new_img = p_ctx(
        PdfPageImageObject::new_from_jpeg_reader(doc, Cursor::new(&jpeg_buf)),
        "JPEG embed",
    )?;
    p_ctx(new_img.reset_matrix(img_matrix), "CTM restore")?;
    let to_remove: Vec<usize> = resolve_target_indices(page, commit)
        .into_iter()
        .filter(|&i| i != img_idx)
        .collect();
    let objs = page.objects_mut();
    let _ = objs.remove_object_at_index(img_idx);
    p_ctx(
        objs.insert_object_at_index(img_idx, PdfPageObject::Image(new_img)),
        "Insert scan img",
    )?;
    for idx in to_remove.into_iter().rev() {
        let _ = objs.remove_object_at_index(idx);
    }
    let step = line_step_vector(commit.angle_deg, layout.line_height_pt);
    let style = TextLineStyle {
        font: tr3_font,
        size_pt: layout.font_size_pt,
        color: PdfiumColor::BLACK,
        angle_deg: commit.angle_deg,
        invisible: true,
    };
    for (i, line) in layout.lines.iter().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let off = line_align_offset(layout, i, commit);
        let pos = line_position_for_index(anchor, step, commit.angle_deg, i, off);
        append_text_line(doc, objs, None, line, &style, pos)?;
    }
    p_ctx(page.regenerate_content(), "Regenerate scan")
}

fn compute_scan_draw_rect(
    commit: &TextEditCommit,
    anchor: (f32, f32),
    visual_top: f32,
    layout: &WrappedLayout,
) -> PdfRect {
    let er = commit.orig_rect;
    let max_end = (0..layout.lines.len())
        .map(|i| {
            let off = line_align_offset(layout, i, commit);
            let w = layout.line_widths_pt.get(i).copied().unwrap_or(0.0);
            off + w
        })
        .fold(0.0_f32, f32::max);
    if commit.angle_deg.abs() > 0.25 {
        let rad = commit.angle_deg.to_radians();
        let (cos_a, sin_a) = (rad.cos(), rad.sin());
        let (step_x, step_y) = line_step_vector(commit.angle_deg, layout.line_height_pt);
        let w = max_end.max(er.width()).max(24.0);
        let (v_up, v_dn) = (visual_top + 2.0, layout.font_size_pt * 0.35 + 2.0);
        let last_i = layout.lines.len().saturating_sub(1) as f32;
        let (mut min_x, mut max_x, mut min_y, mut max_y) = (
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::INFINITY,
            f32::NEG_INFINITY,
        );
        for idx_f in [0.0_f32, last_i] {
            let (ox, oy) = (anchor.0 + idx_f * step_x, anchor.1 + idx_f * step_y);
            for (u, v) in [(0.0, -v_dn), (w, -v_dn), (0.0, v_up), (w, v_up)] {
                let (px, py) = (ox + u * cos_a - v * sin_a, oy + u * sin_a + v * cos_a);
                (min_x, max_x) = (min_x.min(px), max_x.max(px));
                (min_y, max_y) = (min_y.min(py), max_y.max(py));
            }
        }
        return PdfRect::new(min_x, min_y, max_x, max_y);
    }
    let last_i = layout.lines.len().saturating_sub(1);
    let draw_b = (anchor.1 - (last_i as f32) * layout.line_height_pt - layout.font_size_pt * 0.32)
        .min(er.bottom)
        .max(commit.max_bottom_pt.min(er.bottom) - 2.0);
    let draw_r = (er.left + max_end + 4.0)
        .max(er.right)
        .min(commit.max_right_pt.max(er.right) + 2.0);
    PdfRect::new(er.left, draw_b, draw_r, er.top + layout.font_size_pt * 0.25)
}

#[allow(clippy::too_many_arguments)]
fn apply_scan_edit<'a>(
    pdfium: &Pdfium,
    doc: &PdfDocument<'a>,
    page: &mut PdfPage<'a>,
    spec: &FontMatchSpec<'_>,
    visual_font: PdfFontToken,
    ascent_pt: f32,
    layout: &WrappedLayout,
    commit: &TextEditCommit,
    mut base_raster: Option<&mut Option<RgbaImage>>,
    working_raster: Option<&mut Option<RgbaImage>>,
) -> ZunResult<()> {
    let Some((img_idx, img_matrix, page_rgba)) =
        find_scan_image(doc, page, 0.0, Some(commit.orig_rect))
    else {
        return apply_vector_edit(doc, page, visual_font, ascent_pt, layout, commit);
    };
    if let Some(slot) = base_raster.as_deref_mut()
        && slot.is_none()
    {
        *slot = Some(page_rgba.clone());
    }
    let mut rgba = if let Some(Some(cached)) = working_raster.as_deref()
        && cached.dimensions() == page_rgba.dimensions()
    {
        cached.clone()
    } else if let Some(Some(base)) = base_raster.as_deref()
        && base.dimensions() == page_rgba.dimensions()
        && working_raster.as_deref().is_some_and(Option::is_none)
    {
        base.clone()
    } else {
        page_rgba
    };
    let (iw, ih, er) = (rgba.width(), rgba.height(), commit.orig_rect);
    let erase_rect = PdfRect::new(er.left - 1.0, er.bottom - 1.0, er.right + 1.0, er.top + 1.0);
    let erase_box = pdf_rect_to_image_px_box(&img_matrix, iw, ih, erase_rect)
        .ok_or_else(|| ZunError::InvalidArgument("Invertible image CTM failed".into()))?;
    let style = estimate_raster_text_style(&rgba, erase_box);
    inpaint_paper_patch(&mut rgba, erase_box, &style);

    let visual_top = measure_first_line_visual_top(doc, layout, visual_font, ascent_pt);
    let anchor = rotated_baseline_anchor(er, visual_top, commit.angle_deg);
    if !layout.lines.is_empty() {
        let draw_rect = compute_scan_draw_rect(commit, anchor, visual_top, layout);
        if let Some(draw_box_px) = pdf_rect_to_image_px_box(&img_matrix, iw, ih, draw_rect) {
            let ctx = ScanCtx {
                spec,
                layout,
                anchor,
                commit,
                draw_rect,
                img_matrix: &img_matrix,
                img_dims: (iw, ih),
                draw_box_px,
            };
            let cov = render_scan_glyph_coverage(pdfium, &ctx)?;
            let ink = if commit.preserve_sampled_ink {
                style.ink_rgb
            } else {
                commit.text_color_rgb
            };
            composite_optical_glyphs(&mut rgba, draw_box_px, &cov, ink);
        }
    }
    if let Some(slot) = working_raster {
        *slot = Some(rgba.clone());
    }
    replace_scan_image_and_tr3(
        doc,
        page,
        (img_idx, img_matrix, rgba),
        (visual_font, anchor),
        layout,
        commit,
    )
}

/// Apply an inline digital vector or scanned paper text edit onto `page_index`.
pub fn apply_inline_text_edit(
    pdfium: &Pdfium,
    doc: &mut PdfDocument<'_>,
    page_index: u32,
    commit: &TextEditCommit,
) -> ZunResult<()> {
    apply_inline_text_edit_with_scan_cache(pdfium, doc, page_index, commit, None, None)
}

/// Apply an inline edit while preserving a pristine `base_raster` and lossless `working_raster` across edits.
pub fn apply_inline_text_edit_with_scan_cache(
    pdfium: &Pdfium,
    doc: &mut PdfDocument<'_>,
    page_index: u32,
    commit: &TextEditCommit,
    base_raster: Option<&mut Option<RgbaImage>>,
    working_raster: Option<&mut Option<RgbaImage>>,
) -> ZunResult<()> {
    let normalized_text: String = commit.new_text.nfc().collect();
    let spec = FontMatchSpec {
        family: commit.font_family.as_deref(),
        is_serif: commit.is_serif,
        is_monospace: commit.is_monospace,
        is_bold: commit.is_bold,
        is_italic: commit.is_italic,
    };
    let visual_font = load_matched_vietnamese_font(doc, &spec);
    let idx_i32 = i32::try_from(page_index)
        .map_err(|_| ZunError::InvalidArgument(format!("Page index overflow: {page_index}")))?;
    let mut effective_commit = commit.clone();
    {
        let page_ref = p_ctx(doc.pages().get(idx_i32), "Page load")?;
        let lines = extract_page_ruling_lines(&page_ref);
        clamp_bounds_against_ruling_walls(
            effective_commit.orig_rect,
            &mut effective_commit.max_right_pt,
            &mut effective_commit.max_bottom_pt,
            &lines,
        );
    }
    let layout = layout_wrapped_text(doc, &normalized_text, visual_font, &effective_commit);
    let ascent_pt = doc
        .fonts()
        .get(visual_font)
        .and_then(|f| f.ascent(pt(layout.font_size_pt)).ok())
        .map_or(layout.font_size_pt * 0.78, |p| p.value.max(1.0));
    let mut page = p_ctx(doc.pages().get(idx_i32), "Page load")?;
    match effective_commit.backdrop {
        EditBackdropKind::VectorDigital => apply_vector_edit(
            doc,
            &mut page,
            visual_font,
            ascent_pt,
            &layout,
            &effective_commit,
        ),
        EditBackdropKind::PreOcredScan | EditBackdropKind::RawScan => apply_scan_edit(
            pdfium,
            doc,
            &mut page,
            &spec,
            visual_font,
            ascent_pt,
            &layout,
            &effective_commit,
            base_raster,
            working_raster,
        ),
    }
}
