//! Native ISO 32000-1 non-destructive PDF annotations (`Highlight`, `Underline`, `StickyNote`, `FreeText`).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;

use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use pdfium_render::prelude::*;
use zunpdf_core::{AnnotationKind, AnnotationReceipt, AnnotationSpec, ZunError, ZunResult};
use zunpdf_struct::load_document_tolerant_bytes;

use crate::office_ops::{load_vietnamese_or_default_font, write_bytes_atomic};
use crate::render::{maybe_reencrypt_source, open_document_path};

type PdfiumRect = pdfium_render::prelude::PdfRect;
type PdfiumColor = pdfium_render::prelude::PdfColor;

pub(crate) fn normalize_rect(raw: [f32; 4], min_span: f32) -> ZunResult<(f32, f32, f32, f32)> {
    if !raw.iter().all(|v| v.is_finite()) {
        return Err(ZunError::InvalidArgument(
            "Tọa độ ghi chú PDF không hợp lệ".to_string(),
        ));
    }
    let left = raw[0].min(raw[2]);
    let bottom = raw[1].min(raw[3]);
    let right = raw[0].max(raw[2]).max(left + min_span);
    let top = raw[1].max(raw[3]).max(bottom + min_span);
    Ok((left, bottom, right, top))
}

pub(crate) fn set_optional_meta(
    ann: &mut impl PdfPageAnnotationCommon,
    spec: &AnnotationSpec,
) -> ZunResult<()> {
    if !spec.contents.trim().is_empty() {
        ann.set_contents(spec.contents.trim())
            .map_err(|err| ZunError::PdfOpen(format!("Annotation contents failed: {err}")))?;
    }
    if !spec.author.trim().is_empty() {
        ann.set_creator(spec.author.trim())
            .map_err(|err| ZunError::PdfOpen(format!("Annotation author failed: {err}")))?;
    }
    Ok(())
}

fn set_quad_and_meta<'a, A>(
    mut ann: A,
    bounds: (f32, f32, f32, f32),
    spec: &AnnotationSpec,
    ap_fn: fn(&mut A) -> &mut PdfPageAnnotationAttachmentPoints<'a>,
) -> ZunResult<()>
where
    A: PdfPageAnnotationCommon,
{
    let (l, b, r, t) = bounds;
    set_optional_meta(&mut ann, spec)?;
    ap_fn(&mut ann)
        .create_attachment_point_at_end(PdfQuadPoints::new_from_values(l, b, r, b, r, t, l, t))
        .map_err(|err| ZunError::PdfOpen(format!("QuadPoints error: {err}")))
}

fn apply_quad_ann<'a, A: PdfPageAnnotationCommon>(
    mut ann: A,
    bounds: (f32, f32, f32, f32),
    color: PdfiumColor,
    with_stroke: bool,
    spec: &AnnotationSpec,
    ap_fn: fn(&mut A) -> &mut PdfPageAnnotationAttachmentPoints<'a>,
) -> ZunResult<()> {
    let (l, b, r, t) = bounds;
    ann.set_bounds(PdfiumRect::new_from_values(b, l, t, r))
        .map_err(|err| ZunError::PdfOpen(format!("Annotation bounds failed: {err}")))?;
    if with_stroke {
        ann.set_stroke_color(color)
            .map_err(|err| ZunError::PdfOpen(format!("Annotation stroke failed: {err}")))?;
    }
    ann.set_fill_color(color)
        .map_err(|err| ZunError::PdfOpen(format!("Annotation fill failed: {err}")))?;
    set_quad_and_meta(ann, bounds, spec, ap_fn)
}

fn add_freetext_annotation(
    page: &mut PdfPage<'_>,
    spec: &AnnotationSpec,
    color: PdfiumColor,
) -> ZunResult<()> {
    let (l, b, r, t) = normalize_rect(spec.rect, 24.0)?;
    let mut ann = page
        .annotations_mut()
        .create_free_text_annotation(spec.contents.trim())
        .map_err(|err| ZunError::PdfOpen(format!("FreeText creation failed: {err}")))?;
    ann.set_bounds(PdfiumRect::new_from_values(b, l, t, r))
        .map_err(|err| ZunError::PdfOpen(format!("FreeText bounds failed: {err}")))?;
    ann.set_stroke_color(color)
        .map_err(|err| ZunError::PdfOpen(format!("FreeText border failed: {err}")))?;
    ann.set_fill_color(PdfiumColor::new(255, 252, 232, 235))
        .map_err(|err| ZunError::PdfOpen(format!("FreeText bg failed: {err}")))?;
    set_optional_meta(&mut ann, spec)
}

fn add_box_annotation(
    page: &mut PdfPage<'_>,
    spec: &AnnotationSpec,
    color: PdfiumColor,
) -> ZunResult<()> {
    match spec.kind {
        AnnotationKind::Rectangle => {
            let (l, b, r, t) = normalize_rect(spec.rect, 4.0)?;
            let mut ann = page
                .annotations_mut()
                .create_square_annotation()
                .map_err(|err| ZunError::PdfOpen(format!("Rectangle creation failed: {err}")))?;
            ann.set_bounds(PdfiumRect::new_from_values(b, l, t, r))
                .map_err(|err| ZunError::PdfOpen(format!("Rectangle bounds failed: {err}")))?;
            ann.set_stroke_color(color)
                .map_err(|err| ZunError::PdfOpen(format!("Rectangle stroke failed: {err}")))?;
            set_optional_meta(&mut ann, spec)
        }
        AnnotationKind::StickyNote => {
            let (l, _b, _r, t) = normalize_rect(spec.rect, 2.0)?;
            let note_bottom = (t - 22.0).max(0.0);
            let mut ann = page
                .annotations_mut()
                .create_text_annotation(spec.contents.trim())
                .map_err(|err| ZunError::PdfOpen(format!("StickyNote creation failed: {err}")))?;
            ann.set_bounds(PdfiumRect::new_from_values(
                note_bottom,
                l,
                note_bottom + 22.0,
                l + 22.0,
            ))
            .map_err(|err| ZunError::PdfOpen(format!("StickyNote bounds failed: {err}")))?;
            ann.set_fill_color(color)
                .map_err(|err| ZunError::PdfOpen(format!("StickyNote color failed: {err}")))?;
            set_optional_meta(&mut ann, spec)
        }
        AnnotationKind::FreeText => add_freetext_annotation(page, spec, color),
        _ => Ok(()),
    }
}

pub(crate) fn add_single_annotation(
    page: &mut PdfPage<'_>,
    spec: &AnnotationSpec,
) -> ZunResult<()> {
    let safe_opacity = if spec.opacity.is_finite() {
        spec.opacity.clamp(0.08, 1.0)
    } else {
        1.0
    };
    let alpha = (safe_opacity * 255.0).round() as u8;
    let color = PdfiumColor::new(
        spec.color_rgb[0],
        spec.color_rgb[1],
        spec.color_rgb[2],
        alpha,
    );

    match spec.kind {
        AnnotationKind::Highlight => {
            let bounds = normalize_rect(spec.rect, 4.0)?;
            let ann = page
                .annotations_mut()
                .create_highlight_annotation()
                .map_err(|err| ZunError::PdfOpen(format!("Highlight creation failed: {err}")))?;
            apply_quad_ann(
                ann,
                bounds,
                color,
                false,
                spec,
                PdfPageHighlightAnnotation::attachment_points_mut,
            )
        }
        AnnotationKind::Underline => {
            let bounds = normalize_rect(spec.rect, 4.0)?;
            let ann = page
                .annotations_mut()
                .create_underline_annotation()
                .map_err(|err| ZunError::PdfOpen(format!("Underline creation failed: {err}")))?;
            apply_quad_ann(
                ann,
                bounds,
                color,
                true,
                spec,
                PdfPageUnderlineAnnotation::attachment_points_mut,
            )
        }
        AnnotationKind::Strikethrough => {
            let bounds = normalize_rect(spec.rect, 4.0)?;
            let ann = page
                .annotations_mut()
                .create_strikeout_annotation()
                .map_err(|err| {
                    ZunError::PdfOpen(format!("Strikethrough creation failed: {err}"))
                })?;
            apply_quad_ann(
                ann,
                bounds,
                color,
                true,
                spec,
                PdfPageStrikeoutAnnotation::attachment_points_mut,
            )
        }
        AnnotationKind::Rectangle | AnnotationKind::StickyNote | AnnotationKind::FreeText => {
            add_box_annotation(page, spec, color)
        }
    }
}

fn clone_object_graph(
    src: &Document,
    dst: &mut Document,
    obj: &Object,
    id_map: &mut HashMap<ObjectId, ObjectId>,
) -> Object {
    match obj {
        Object::Reference(old_id) => {
            if let Some(&new_id) = id_map.get(old_id) {
                return Object::Reference(new_id);
            }
            let placeholder_id = dst.new_object_id();
            id_map.insert(*old_id, placeholder_id);
            if let Ok(resolved) = src.get_object(*old_id) {
                let cloned = clone_object_graph(src, dst, resolved, id_map);
                dst.objects.insert(placeholder_id, cloned);
            }
            Object::Reference(placeholder_id)
        }
        Object::Array(items) => Object::Array(
            items
                .iter()
                .map(|item| clone_object_graph(src, dst, item, id_map))
                .collect(),
        ),
        Object::Dictionary(dict) => {
            let mut out = Dictionary::new();
            for (k, v) in dict {
                out.set(k.clone(), clone_object_graph(src, dst, v, id_map));
            }
            Object::Dictionary(out)
        }
        Object::Stream(stream) => {
            let mut dict = Dictionary::new();
            for (k, v) in &stream.dict {
                dict.set(k.clone(), clone_object_graph(src, dst, v, id_map));
            }
            Object::Stream(Stream::new(dict, stream.content.clone()))
        }
        primitive => primitive.clone(),
    }
}

fn wrap_note_lines(text: &str, max_chars_per_line: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for raw_line in text.lines() {
        let mut cur = String::new();
        for word in raw_line.split_whitespace() {
            if cur.is_empty() {
                cur.push_str(word);
            } else if cur.chars().count() + 1 + word.chars().count() <= max_chars_per_line {
                cur.push(' ');
                cur.push_str(word);
            } else {
                lines.push(cur);
                cur = word.to_string();
            }
        }
        if !cur.is_empty() {
            lines.push(cur);
        }
    }
    if lines.is_empty() && !text.trim().is_empty() {
        lines.push(text.trim().to_string());
    }
    lines
}

pub(crate) fn build_freetext_ap_xobject(
    pdfium: &Pdfium,
    dst: &mut Document,
    spec: &AnnotationSpec,
) -> ZunResult<ObjectId> {
    let (left, bottom, right, top) = normalize_rect(spec.rect, 24.0)?;
    let width = (right - left).max(24.0);
    let height = (top - bottom).max(20.0);

    let mut tmp = pdfium
        .create_new_pdf()
        .map_err(|err| ZunError::PdfOpen(format!("Create FreeText helper PDF failed: {err}")))?;
    let font = load_vietnamese_or_default_font(&mut tmp);
    {
        let mut page = tmp
            .pages_mut()
            .create_page_at_start(PdfPagePaperSize::Custom(
                PdfPoints::new(width),
                PdfPoints::new(height),
            ))
            .map_err(|err| ZunError::PdfOpen(format!("Create FreeText page failed: {err}")))?;

        let bg = PdfPagePathObject::new_rect(
            &tmp,
            PdfiumRect::new_from_values(0.5, 0.5, height - 0.5, width - 0.5),
            Some(PdfiumColor::new(
                spec.color_rgb[0],
                spec.color_rgb[1],
                spec.color_rgb[2],
                220,
            )),
            Some(PdfPoints::new(1.0)),
            Some(PdfiumColor::new(255, 252, 232, 235)),
        )
        .map_err(|err| ZunError::PdfOpen(format!("FreeText rect object failed: {err}")))?;
        page.objects_mut()
            .add_path_object(bg)
            .map_err(|err| ZunError::PdfOpen(err.to_string()))?;

        let font_size = 10.5_f32;
        let max_chars = ((width - 10.0) / (font_size * 0.52)).floor().max(8.0) as usize;
        let lines = wrap_note_lines(spec.contents.trim(), max_chars);
        let mut cursor_y = height - font_size - 4.0;
        for line in lines {
            if cursor_y < 3.0 {
                break;
            }
            let mut text_obj = PdfPageTextObject::new(&tmp, &line, font, PdfPoints::new(font_size))
                .map_err(|err| ZunError::PdfOpen(format!("FreeText text failed: {err}")))?;
            text_obj
                .set_fill_color(PdfiumColor::new(18, 24, 38, 255))
                .map_err(|err| ZunError::PdfOpen(err.to_string()))?;
            text_obj
                .translate(PdfPoints::new(5.0), PdfPoints::new(cursor_y))
                .map_err(|err| ZunError::PdfOpen(err.to_string()))?;
            page.objects_mut()
                .add_text_object(text_obj)
                .map_err(|err| ZunError::PdfOpen(err.to_string()))?;
            cursor_y -= font_size * 1.25;
        }
        page.regenerate_content()
            .map_err(|err| ZunError::PdfOpen(err.to_string()))?;
    }

    let tmp_bytes = tmp
        .save_to_bytes()
        .map_err(|err| ZunError::PdfOpen(format!("FreeText AP save failed: {err}")))?;
    drop(tmp);

    let src = Document::load_mem(&tmp_bytes)
        .map_err(|err| ZunError::Structural(format!("FreeText AP parse failed: {err}")))?;
    let page_id = src
        .get_pages()
        .values()
        .next()
        .copied()
        .ok_or_else(|| ZunError::Structural("FreeText helper page missing".into()))?;
    let raw_content = src.get_page_content(page_id);
    let (res_opt, _) = src
        .get_page_resources(page_id)
        .map_err(|err| ZunError::Structural(format!("FreeText AP resources failed: {err}")))?;

    // Use a fresh ObjectId remapping per `tmp` Document so font subsets never collide across items.
    let mut id_map: HashMap<ObjectId, ObjectId> = HashMap::new();
    let mut form_dict = Dictionary::new();
    form_dict.set("Type", Object::Name(b"XObject".to_vec()));
    form_dict.set("Subtype", Object::Name(b"Form".to_vec()));
    form_dict.set(
        "BBox",
        Object::Array(vec![0.into(), 0.into(), width.into(), height.into()]),
    );
    if let Some(res_dict) = res_opt {
        form_dict.set(
            "Resources",
            clone_object_graph(
                &src,
                dst,
                &Object::Dictionary(res_dict.clone()),
                &mut id_map,
            ),
        );
    }
    let mut stream = Stream::new(form_dict, raw_content);
    let _ = stream.compress();
    Ok(dst.add_object(Object::Stream(stream)))
}

pub(crate) fn resolve_annots_array(doc: &Document, page_dict: &Dictionary) -> Vec<ObjectId> {
    let Ok(annots_obj) = page_dict.get(b"Annots") else {
        return Vec::new();
    };
    let resolved = match annots_obj {
        Object::Array(arr) => Some(arr),
        Object::Reference(arr_id) => match doc.get_object(*arr_id) {
            Ok(Object::Array(arr)) => Some(arr),
            _ => None,
        },
        _ => None,
    };
    resolved
        .map(|arr| arr.iter().filter_map(|o| o.as_reference().ok()).collect())
        .unwrap_or_default()
}

pub(crate) fn inject_freetext_cos_fallbacks(
    pdfium: &Pdfium,
    raw_bytes: &[u8],
    password: Option<&str>,
    specs: &[AnnotationSpec],
    pre_existing_counts: &BTreeMap<u32, usize>,
) -> ZunResult<Vec<u8>> {
    let freetext_specs: Vec<&AnnotationSpec> = specs
        .iter()
        .filter(|s| s.kind == AnnotationKind::FreeText)
        .collect();
    if freetext_specs.is_empty() {
        return Ok(raw_bytes.to_vec());
    }

    let passwords: Vec<&str> = password.into_iter().collect();
    let mut doc = load_document_tolerant_bytes(raw_bytes, "annotations.pdf", &passwords)?.doc;
    let pages = doc.get_pages();
    let mut injected_ids: HashSet<ObjectId> = HashSet::new();

    for spec in freetext_specs {
        let Some(&page_id) = pages.get(&(spec.page_index + 1)) else {
            continue;
        };
        let Ok(page_dict) = doc.get_dictionary(page_id).cloned() else {
            continue;
        };
        let skip_count = pre_existing_counts
            .get(&spec.page_index)
            .copied()
            .unwrap_or(0);
        let annots = resolve_annots_array(&doc, &page_dict);
        // Locate earliest newly-added FreeText annotation lacking an explicit `/AP` in forward order.
        let mut target_id = None;
        for aid in annots.into_iter().skip(skip_count) {
            if injected_ids.contains(&aid) {
                continue;
            }
            let Ok(dict) = doc.get_dictionary(aid) else {
                continue;
            };
            let is_ft = dict
                .get(b"Subtype")
                .is_ok_and(|s| matches!(s, Object::Name(n) if n == b"FreeText"));
            if is_ft && !dict.has(b"AP") {
                target_id = Some(aid);
                break;
            }
        }
        if let Some(aid) = target_id {
            injected_ids.insert(aid);
            let ap_id = build_freetext_ap_xobject(pdfium, &mut doc, spec)?;
            if let Ok(Object::Dictionary(dict)) = doc.get_object_mut(aid) {
                let mut ap_dict = Dictionary::new();
                ap_dict.set("N", Object::Reference(ap_id));
                dict.set("AP", Object::Dictionary(ap_dict));
                dict.set("F", Object::Integer(4));
                if !dict.has(b"DA") {
                    dict.set(
                        "DA",
                        Object::string_literal("0.07 0.09 0.15 rg /Helv 11 Tf"),
                    );
                }
            }
        }
    }

    let mut out = Vec::new();
    doc.save_to(&mut out)
        .map_err(|err| ZunError::Structural(format!("Save FreeText AP failed: {err}")))?;
    Ok(out)
}

/// Apply native ISO 32000-1 non-destructive annotations (`Highlight`, `Underline`, `StickyNote`, `FreeText`).
pub fn apply_annotations_native(
    pdfium: &Pdfium,
    input: &Path,
    password: Option<&str>,
    specs: &[AnnotationSpec],
    output: &Path,
) -> ZunResult<AnnotationReceipt> {
    if specs.is_empty() {
        return Err(ZunError::InvalidArgument(
            "Không có ghi chú nào để lưu".to_string(),
        ));
    }

    let doc = open_document_path(pdfium, input, password)?;
    let total_pages = doc.pages().len().max(0) as u32;
    let mut by_page: BTreeMap<u32, Vec<&AnnotationSpec>> = BTreeMap::new();
    let mut touched_pages = BTreeSet::new();

    for spec in specs {
        if spec.page_index >= total_pages {
            return Err(ZunError::InvalidArgument(format!(
                "Số trang ghi chú ({}) vượt quá tổng trang ({total_pages})",
                spec.page_index + 1
            )));
        }
        by_page.entry(spec.page_index).or_default().push(spec);
        touched_pages.insert(spec.page_index);
    }

    let mut pre_existing_counts: BTreeMap<u32, usize> = BTreeMap::new();
    for (page_idx, items) in by_page {
        let idx_i32 = i32::try_from(page_idx).unwrap_or(0);
        let mut page = doc
            .pages()
            .get(idx_i32)
            .map_err(|err| ZunError::PdfOpen(format!("Page load failed: {err}")))?;
        pre_existing_counts.insert(page_idx, page.annotations().len());
        for spec in items {
            add_single_annotation(&mut page, spec)?;
        }
    }

    let raw_bytes = doc
        .save_to_bytes()
        .map_err(|err| ZunError::PdfOpen(format!("save_to_bytes failed: {err}")))?;
    drop(doc);

    let with_ap =
        inject_freetext_cos_fallbacks(pdfium, &raw_bytes, password, specs, &pre_existing_counts)?;
    let final_bytes = maybe_reencrypt_source(with_ap, input, password)?;
    write_bytes_atomic(&final_bytes, output)?;

    Ok(AnnotationReceipt {
        output_path: output.to_string_lossy().into_owned(),
        annotations_added: specs.len(),
        pages_annotated: touched_pages.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::loader::bind_pdfium;
    use zunpdf_core::SafetyPolicy;

    struct FreeTextApInfo {
        ap_id: ObjectId,
        bbox: Vec<f32>,
        content: Vec<u8>,
        font_ids: Vec<ObjectId>,
    }

    fn collect_freetext_ap_streams(cos: &Document, annots: &[ObjectId]) -> Vec<FreeTextApInfo> {
        let mut out = Vec::new();
        for &aid in annots {
            let dict = cos.get_dictionary(aid).expect("annot dict");
            let is_ft = dict
                .get(b"Subtype")
                .is_ok_and(|s| matches!(s, Object::Name(n) if n == b"FreeText"));
            if !is_ft || !dict.has(b"AP") {
                continue;
            }
            let ap_dict = dict
                .get(b"AP")
                .and_then(Object::as_dict)
                .expect("FreeText missing /AP");
            let ap_id = ap_dict
                .get(b"N")
                .and_then(Object::as_reference)
                .expect("FreeText /AP missing /N ref");
            let ap_stream = cos
                .get_object(ap_id)
                .and_then(Object::as_stream)
                .expect("FreeText /AP /N stream");
            let bbox: Vec<f32> = ap_stream
                .dict
                .get(b"BBox")
                .and_then(Object::as_array)
                .expect("AP /BBox")
                .iter()
                .map(|o| match o {
                    Object::Integer(i) => *i as f32,
                    Object::Real(r) => *r as f32,
                    other => panic!("unexpected BBox item: {other:?}"),
                })
                .collect();
            let mut font_ids = Vec::new();
            if let Ok(res_obj) = ap_stream.dict.get(b"Resources") {
                let res_dict = match res_obj {
                    Object::Dictionary(d) => Some(d),
                    Object::Reference(id) => cos.get_dictionary(*id).ok(),
                    _ => None,
                };
                if let Some(res) = res_dict
                    && let Ok(font_obj) = res.get(b"Font")
                {
                    let font_dict = match font_obj {
                        Object::Dictionary(d) => Some(d),
                        Object::Reference(id) => cos.get_dictionary(*id).ok(),
                        _ => None,
                    };
                    if let Some(fd) = font_dict {
                        for (_, v) in fd {
                            if let Ok(fid) = v.as_reference() {
                                assert!(
                                    cos.get_dictionary(fid).is_ok(),
                                    "embedded AP Font {fid:?} must exist"
                                );
                                font_ids.push(fid);
                            }
                        }
                    }
                }
            }
            let decompressed = ap_stream
                .decompressed_content()
                .unwrap_or_else(|_| ap_stream.content.clone());
            assert_ne!(decompressed, [] as [u8; 0]);
            out.push(FreeTextApInfo {
                ap_id,
                bbox,
                content: decompressed,
                font_ids,
            });
        }
        out
    }

    fn seed_preexisting_apless_freetext(src: &Path) {
        let mut seed_cos = lopdf::Document::load(src).expect("load seed");
        let seed_page_id = *seed_cos.get_pages().get(&1).expect("seed page 1");
        let mut pre_ft = Dictionary::new();
        pre_ft.set("Type", Object::Name(b"Annot".to_vec()));
        pre_ft.set("Subtype", Object::Name(b"FreeText".to_vec()));
        pre_ft.set(
            "Rect",
            Object::Array(vec![72.into(), 380.into(), 220.into(), 410.into()]),
        );
        pre_ft.set("Contents", Object::string_literal("Existing AP-less note"));
        let pre_ft_id = seed_cos.add_object(Object::Dictionary(pre_ft));
        let annots_arr_id = seed_cos.add_object(Object::Array(vec![Object::Reference(pre_ft_id)]));
        if let Ok(Object::Dictionary(pdict)) = seed_cos.get_object_mut(seed_page_id) {
            pdict.set("Annots", Object::Reference(annots_arr_id));
        }
        seed_cos
            .save(src)
            .expect("save seed with pre-existing FreeText");
    }

    fn sample_annotation_specs() -> Vec<AnnotationSpec> {
        vec![
            AnnotationSpec {
                page_index: 0,
                kind: AnnotationKind::Highlight,
                rect: [72.0, 700.0, 260.0, 720.0],
                color_rgb: [250, 204, 21],
                opacity: 0.45,
                contents: "Bôi sáng điều khoản".to_string(),
                author: "Nguyễn Văn An".to_string(),
            },
            AnnotationSpec {
                page_index: 0,
                kind: AnnotationKind::Underline,
                rect: [72.0, 660.0, 260.0, 676.0],
                color_rgb: [15, 118, 110],
                opacity: 1.0,
                contents: "Gạch chân quan trọng".to_string(),
                author: "Nguyễn Văn An".to_string(),
            },
            AnnotationSpec {
                page_index: 0,
                kind: AnnotationKind::Strikethrough,
                rect: [72.0, 635.0, 260.0, 650.0],
                color_rgb: [220, 38, 38],
                opacity: 1.0,
                contents: "Gạch bỏ điều khoản cũ".to_string(),
                author: "Nguyễn Văn An".to_string(),
            },
            AnnotationSpec {
                page_index: 0,
                kind: AnnotationKind::Rectangle,
                rect: [340.0, 635.0, 460.0, 685.0],
                color_rgb: [37, 99, 235],
                opacity: 1.0,
                contents: "Khoanh vùng kiểm tra".to_string(),
                author: "Kế toán".to_string(),
            },
            AnnotationSpec {
                page_index: 0,
                kind: AnnotationKind::StickyNote,
                rect: [300.0, 700.0, 322.0, 722.0],
                color_rgb: [245, 158, 11],
                opacity: 1.0,
                contents: "Kiểm tra số liệu VAT".to_string(),
                author: "Kế toán".to_string(),
            },
            AnnotationSpec {
                page_index: 0,
                kind: AnnotationKind::FreeText,
                rect: [72.0, 560.0, 340.0, 620.0],
                color_rgb: [15, 118, 110],
                opacity: 1.0,
                contents: "Ghi chú hợp đồng — Độc lập Tự do Hạnh phúc".to_string(),
                author: "Pháp chế".to_string(),
            },
            AnnotationSpec {
                page_index: 0,
                kind: AnnotationKind::FreeText,
                rect: [72.0, 470.0, 380.0, 520.0],
                color_rgb: [37, 99, 235],
                opacity: 1.0,
                contents: "Điều khoản ư ơ ă â đ — Xác nhận quý IV".to_string(),
                author: "Tài chính".to_string(),
            },
        ]
    }

    #[test]
    fn native_annotations_round_trip_highlight_underline_note_and_vietnamese_freetext() {
        let Ok(pdfium) = bind_pdfium() else {
            return;
        };
        let dir = std::env::temp_dir().join(format!("zunpdf_annot_rt_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let src = dir.join("src.pdf");
        let dst = dir.join("annotated.pdf");

        let mut doc = pdfium.create_new_pdf().expect("create pdf");
        {
            let _ = doc
                .pages_mut()
                .create_page_at_start(PdfPagePaperSize::a4())
                .expect("a4 page");
        }
        doc.save_to_file(&src).expect("save src");
        drop(doc);
        seed_preexisting_apless_freetext(&src);

        let specs = sample_annotation_specs();

        let receipt =
            apply_annotations_native(&pdfium, &src, None, &specs, &dst).expect("apply annotations");
        assert_eq!(receipt.annotations_added, 7);
        assert_eq!(receipt.pages_annotated, 1);

        let loaded = pdfium.load_pdf_from_file(&dst, None).expect("reopen");
        let page = loaded.pages().get(0).expect("page 0");
        assert_eq!(page.annotations().len(), 8);
        let frame = crate::render::render_page_rgba(&page, 144.0, &SafetyPolicy::default())
            .expect("render annotated page");
        assert!(
            frame
                .pixels
                .chunks_exact(4)
                .any(|px| px[0] < 245 || px[1] < 245)
        );

        let cos = lopdf::Document::load(&dst).expect("lopdf load");
        let page_id = *cos.get_pages().get(&1).expect("cos page 1");
        let page_dict = cos.get_dictionary(page_id).expect("page dict");
        let annots = resolve_annots_array(&cos, page_dict);
        assert_eq!(annots.len(), 8);
        let pre_dict = cos.get_dictionary(annots[0]).expect("pre-existing annot");
        assert!(
            !pre_dict.has(b"AP"),
            "pre-existing AP-less FreeText must never be overwritten"
        );
        let freetext_ap_streams = collect_freetext_ap_streams(&cos, &annots[1..]);
        assert_eq!(freetext_ap_streams.len(), 2);
        assert_ne!(freetext_ap_streams[0].ap_id, freetext_ap_streams[1].ap_id);
        assert_ne!(
            freetext_ap_streams[0].content,
            freetext_ap_streams[1].content
        );
        assert_ne!(freetext_ap_streams[0].font_ids, [] as [ObjectId; 0]);
        assert_ne!(freetext_ap_streams[1].font_ids, [] as [ObjectId; 0]);
        assert_ne!(
            freetext_ap_streams[0].font_ids, freetext_ap_streams[1].font_ids,
            "distinct FreeText items must not share embedded Font ObjectIds"
        );
        // Verify forward-order pairing: first FreeText (268x60) then second FreeText (308x50).
        assert!((freetext_ap_streams[0].bbox[2] - 268.0).abs() < 0.5);
        assert!((freetext_ap_streams[0].bbox[3] - 60.0).abs() < 0.5);
        assert!((freetext_ap_streams[1].bbox[2] - 308.0).abs() < 0.5);
        assert!((freetext_ap_streams[1].bbox[3] - 50.0).abs() < 0.5);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
