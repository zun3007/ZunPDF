//! Live PDF page annotation inspection and in-memory CRUD (`Add`, `Update`, `Delete`).

use std::collections::BTreeMap;

use lopdf::{Dictionary, Document, Object, ObjectId, StringFormat};
use pdfium_render::prelude::*;
use zunpdf_core::{
    AnnotationAction, AnnotationKind, AnnotationMutationRequest, AnnotationSpec,
    PageAnnotationItem, ZunError, ZunResult,
};
use zunpdf_struct::{decode_pdf_string, load_document_tolerant_bytes};

use crate::annotations::{
    add_single_annotation, build_freetext_ap_xobject, inject_freetext_cos_fallbacks,
    normalize_rect, resolve_annots_array,
};

fn map_cos_subtype(name: &[u8]) -> Option<AnnotationKind> {
    match name {
        b"Highlight" => Some(AnnotationKind::Highlight),
        b"Underline" => Some(AnnotationKind::Underline),
        b"StrikeOut" => Some(AnnotationKind::Strikethrough),
        b"Square" => Some(AnnotationKind::Rectangle),
        b"Text" => Some(AnnotationKind::StickyNote),
        b"FreeText" => Some(AnnotationKind::FreeText),
        _ => None,
    }
}

fn default_kind_color(kind: AnnotationKind) -> ([u8; 3], f32) {
    match kind {
        AnnotationKind::Highlight => ([250, 204, 21], 0.5),
        AnnotationKind::Underline | AnnotationKind::FreeText => ([15, 118, 110], 1.0),
        AnnotationKind::Strikethrough => ([220, 38, 38], 1.0),
        AnnotationKind::Rectangle => ([37, 99, 235], 1.0),
        AnnotationKind::StickyNote => ([245, 158, 11], 1.0),
    }
}

fn resolve_cos_ref<'a>(doc: &'a Document, obj: &'a Object) -> Option<&'a Object> {
    match obj {
        Object::Reference(id) => doc.get_object(*id).ok(),
        other => Some(other),
    }
}

fn cos_num(doc: &Document, obj: &Object) -> Option<f32> {
    match resolve_cos_ref(doc, obj)? {
        Object::Integer(i) => Some(*i as f32),
        Object::Real(r) => Some(*r as f32),
        _ => None,
    }
}

fn cos_text_field(doc: &Document, dict: &Dictionary, key: &[u8]) -> String {
    match dict.get(key).ok().and_then(|o| resolve_cos_ref(doc, o)) {
        Some(Object::String(bytes, _)) => decode_pdf_string(bytes),
        _ => String::new(),
    }
}

fn encode_pdf_utf16be(text: &str) -> Object {
    let mut bytes = Vec::with_capacity(2 + text.len() * 2);
    bytes.extend_from_slice(&[0xFE, 0xFF]);
    for unit in text.encode_utf16() {
        bytes.extend_from_slice(&unit.to_be_bytes());
    }
    Object::String(bytes, StringFormat::Literal)
}

fn cos_rect(doc: &Document, dict: &Dictionary) -> Option<[f32; 4]> {
    let arr = dict
        .get(b"Rect")
        .ok()
        .and_then(|o| resolve_cos_ref(doc, o))
        .and_then(|o| o.as_array().ok())?;
    if arr.len() < 4 {
        return None;
    }
    let vals = [
        cos_num(doc, &arr[0])?,
        cos_num(doc, &arr[1])?,
        cos_num(doc, &arr[2])?,
        cos_num(doc, &arr[3])?,
    ];
    Some([
        vals[0].min(vals[2]),
        vals[1].min(vals[3]),
        vals[0].max(vals[2]),
        vals[1].max(vals[3]),
    ])
}

fn cos_color_and_opacity(
    doc: &Document,
    dict: &Dictionary,
    kind: AnnotationKind,
) -> ([u8; 3], f32) {
    let (def_rgb, def_op) = default_kind_color(kind);
    let rgb = dict
        .get(b"C")
        .ok()
        .and_then(|o| resolve_cos_ref(doc, o))
        .and_then(|o| o.as_array().ok())
        .filter(|a| a.len() >= 3)
        .and_then(|a| {
            let r = (cos_num(doc, &a[0])?.clamp(0.0, 1.0) * 255.0).round() as u8;
            let g = (cos_num(doc, &a[1])?.clamp(0.0, 1.0) * 255.0).round() as u8;
            let b = (cos_num(doc, &a[2])?.clamp(0.0, 1.0) * 255.0).round() as u8;
            Some([r, g, b])
        })
        .unwrap_or(def_rgb);
    let opacity = dict
        .get(b"CA")
        .ok()
        .and_then(|o| cos_num(doc, o))
        .filter(|v| v.is_finite())
        .map_or(def_op, |v| v.clamp(0.0, 1.0));
    (rgb, opacity)
}

/// Read existing `/Annots` directly from PDF COS bytes, preserving exact `/C`, `/CA`, `/Contents`, and `/T`.
pub fn list_page_annotations_from_bytes(
    raw_bytes: &[u8],
    password: Option<&str>,
    page_index: u32,
) -> ZunResult<Vec<PageAnnotationItem>> {
    let passwords: Vec<&str> = password.into_iter().collect();
    let doc = load_document_tolerant_bytes(raw_bytes, "annot_list.pdf", &passwords)?.doc;
    let Some(&page_id) = doc.get_pages().get(&(page_index + 1)) else {
        return Err(ZunError::InvalidArgument(format!(
            "Page {} out of bounds",
            page_index + 1
        )));
    };
    let page_dict = doc
        .get_dictionary(page_id)
        .map_err(|e| ZunError::Structural(format!("Page dict missing: {e}")))?;
    let annots = resolve_annots_array(&doc, page_dict);
    let mut items = Vec::new();
    for (idx, aid) in annots.into_iter().enumerate() {
        let Ok(dict) = doc.get_dictionary(aid) else {
            continue;
        };
        let Some(Object::Name(subtype)) = dict
            .get(b"Subtype")
            .ok()
            .and_then(|o| resolve_cos_ref(&doc, o))
        else {
            continue;
        };
        let Some(kind) = map_cos_subtype(subtype) else {
            continue;
        };
        let Some(rect) = cos_rect(&doc, dict) else {
            continue;
        };
        let (color_rgb, opacity) = cos_color_and_opacity(&doc, dict, kind);
        let nm = cos_text_field(&doc, dict, b"NM");
        let id = if nm.trim().is_empty() {
            format!("p{page_index}_a{idx}")
        } else {
            nm
        };
        items.push(PageAnnotationItem {
            id,
            page_index,
            kind,
            rect,
            color_rgb,
            opacity,
            contents: cos_text_field(&doc, dict, b"Contents"),
            author: cos_text_field(&doc, dict, b"T"),
        });
    }
    Ok(items)
}

fn find_cos_annot_target(
    doc: &Document,
    annots: &[ObjectId],
    page_index: u32,
    target_id: &str,
) -> ZunResult<(usize, ObjectId)> {
    for (idx, &aid) in annots.iter().enumerate() {
        let nm = doc
            .get_dictionary(aid)
            .ok()
            .map(|d| cos_text_field(doc, d, b"NM"))
            .unwrap_or_default();
        if !nm.trim().is_empty() && nm == target_id {
            return Ok((idx, aid));
        }
    }
    for (idx, &aid) in annots.iter().enumerate() {
        let nm = doc
            .get_dictionary(aid)
            .ok()
            .map(|d| cos_text_field(doc, d, b"NM"))
            .unwrap_or_default();
        if nm.trim().is_empty() && format!("p{page_index}_a{idx}") == target_id {
            return Ok((idx, aid));
        }
    }
    Err(ZunError::InvalidArgument(format!(
        "Không tìm thấy ghi chú '{target_id}' ở trang {}",
        page_index + 1
    )))
}

fn update_annot_cos(
    pdfium: &Pdfium,
    raw_bytes: &[u8],
    password: Option<&str>,
    page_index: u32,
    target_id: &str,
    spec: &AnnotationSpec,
) -> ZunResult<Vec<u8>> {
    let passwords: Vec<&str> = password.into_iter().collect();
    let mut doc = load_document_tolerant_bytes(raw_bytes, "annot_edit.pdf", &passwords)?.doc;
    let Some(&page_id) = doc.get_pages().get(&(page_index + 1)) else {
        return Err(ZunError::InvalidArgument(format!(
            "Page {} missing in COS tree",
            page_index + 1
        )));
    };
    let page_dict = doc
        .get_dictionary(page_id)
        .map_err(|e| ZunError::Structural(format!("Page dict missing: {e}")))?
        .clone();
    let annots = resolve_annots_array(&doc, &page_dict);
    let (_, aid) = find_cos_annot_target(&doc, &annots, page_index, target_id)?;

    let min_span = match spec.kind {
        AnnotationKind::FreeText => 24.0,
        AnnotationKind::StickyNote => 2.0,
        _ => 4.0,
    };
    let (left, bottom, right, top) = normalize_rect(spec.rect, min_span)?;
    let (rl, rb, rr, rt) = if spec.kind == AnnotationKind::StickyNote {
        let nb = (top - 22.0).max(0.0);
        (left, nb, left + 22.0, nb + 22.0)
    } else {
        (left, bottom, right, top)
    };
    let is_freetext = doc.get_dictionary(aid).is_ok_and(|d| {
        d.get(b"Subtype")
            .is_ok_and(|s| matches!(s, Object::Name(nm) if nm == b"FreeText"))
    });
    let ap_id = if is_freetext {
        Some(build_freetext_ap_xobject(pdfium, &mut doc, spec)?)
    } else {
        None
    };

    let safe_op = if spec.opacity.is_finite() {
        spec.opacity.clamp(0.08, 1.0)
    } else {
        1.0
    };
    if let Ok(Object::Dictionary(dict)) = doc.get_object_mut(aid) {
        dict.set(
            "Rect",
            Object::Array(vec![rl.into(), rb.into(), rr.into(), rt.into()]),
        );
        dict.set(
            "C",
            Object::Array(vec![
                (f32::from(spec.color_rgb[0]) / 255.0).into(),
                (f32::from(spec.color_rgb[1]) / 255.0).into(),
                (f32::from(spec.color_rgb[2]) / 255.0).into(),
            ]),
        );
        dict.set("CA", Object::Real(f64::from(safe_op)));
        dict.set("Contents", encode_pdf_utf16be(spec.contents.trim()));
        if spec.author.trim().is_empty() {
            dict.remove(b"T");
        } else {
            dict.set("T", encode_pdf_utf16be(spec.author.trim()));
        }
        if matches!(
            spec.kind,
            AnnotationKind::Highlight | AnnotationKind::Underline | AnnotationKind::Strikethrough
        ) {
            dict.set(
                "QuadPoints",
                Object::Array(vec![
                    rl.into(),
                    rb.into(),
                    rr.into(),
                    rb.into(),
                    rr.into(),
                    rt.into(),
                    rl.into(),
                    rt.into(),
                ]),
            );
        }
        if let Some(new_ap) = ap_id {
            let mut ap_dict = Dictionary::new();
            ap_dict.set("N", Object::Reference(new_ap));
            dict.set("AP", Object::Dictionary(ap_dict));
            dict.set("F", Object::Integer(4));
        } else {
            dict.remove(b"AP");
        }
    }

    let mut out = Vec::new();
    doc.save_to(&mut out)
        .map_err(|e| ZunError::Structural(format!("Save annotation edit failed: {e}")))?;
    Ok(out)
}

fn delete_annot_cos(
    raw_bytes: &[u8],
    password: Option<&str>,
    page_index: u32,
    target_id: &str,
) -> ZunResult<Vec<u8>> {
    let passwords: Vec<&str> = password.into_iter().collect();
    let mut doc = load_document_tolerant_bytes(raw_bytes, "annot_del.pdf", &passwords)?.doc;
    let Some(&page_id) = doc.get_pages().get(&(page_index + 1)) else {
        return Err(ZunError::InvalidArgument(format!(
            "Page {} missing in COS tree",
            page_index + 1
        )));
    };
    let page_dict = doc
        .get_dictionary(page_id)
        .map_err(|e| ZunError::Structural(format!("Page dict missing: {e}")))?
        .clone();
    let annots = resolve_annots_array(&doc, &page_dict);
    let (annot_idx, _) = find_cos_annot_target(&doc, &annots, page_index, target_id)?;

    let annots_ref = page_dict
        .get(b"Annots")
        .ok()
        .and_then(|o| o.as_reference().ok());
    if let Some(arr_id) = annots_ref {
        if let Ok(Object::Array(arr)) = doc.get_object_mut(arr_id)
            && annot_idx < arr.len()
        {
            arr.remove(annot_idx);
        }
    } else if let Ok(Object::Dictionary(pdict)) = doc.get_object_mut(page_id)
        && let Ok(Object::Array(arr)) = pdict.get_mut(b"Annots")
        && annot_idx < arr.len()
    {
        arr.remove(annot_idx);
    }
    let mut out = Vec::new();
    doc.save_to(&mut out)
        .map_err(|e| ZunError::Structural(format!("Save after annotation removal failed: {e}")))?;
    Ok(out)
}

/// Apply an `Add` / `Update` / `Delete` mutation to an in-memory PDF byte buffer.
pub fn mutate_annotation_in_bytes(
    pdfium: &Pdfium,
    raw_bytes: &[u8],
    password: Option<&str>,
    req: &AnnotationMutationRequest,
) -> ZunResult<Vec<u8>> {
    match req.action {
        AnnotationAction::Add => {
            let doc = pdfium
                .load_pdf_from_byte_vec(raw_bytes.to_vec(), password)
                .map_err(|e| ZunError::PdfOpen(format!("Annotation load failed: {e}")))?;
            let total_pages = doc.pages().len().max(0) as u32;
            if req.page_index >= total_pages {
                return Err(ZunError::InvalidArgument(format!(
                    "Số trang ghi chú ({}) vượt quá tổng trang ({total_pages})",
                    req.page_index + 1
                )));
            }
            let idx_i32 = i32::try_from(req.page_index).unwrap_or(0);
            let mut page = doc
                .pages()
                .get(idx_i32)
                .map_err(|e| ZunError::PdfOpen(format!("Page load failed: {e}")))?;
            let mut spec = req.spec.clone().ok_or_else(|| {
                ZunError::InvalidArgument("AnnotationMutationRequest(Add) requires spec".into())
            })?;
            spec.page_index = req.page_index;
            let pre_count = page.annotations().len();
            add_single_annotation(&mut page, &spec)?;
            drop(page);
            let bytes = doc
                .save_to_bytes()
                .map_err(|e| ZunError::PdfOpen(format!("save_to_bytes failed: {e}")))?;
            drop(doc);
            if spec.kind == AnnotationKind::FreeText {
                let mut counts = BTreeMap::new();
                counts.insert(req.page_index, pre_count);
                inject_freetext_cos_fallbacks(pdfium, &bytes, password, &[spec], &counts)
            } else {
                Ok(bytes)
            }
        }
        AnnotationAction::Update => {
            let target_id = req.annotation_id.as_deref().ok_or_else(|| {
                ZunError::InvalidArgument(
                    "AnnotationMutationRequest(Update) requires annotation_id".into(),
                )
            })?;
            let mut spec = req.spec.clone().ok_or_else(|| {
                ZunError::InvalidArgument("AnnotationMutationRequest(Update) requires spec".into())
            })?;
            spec.page_index = req.page_index;
            update_annot_cos(
                pdfium,
                raw_bytes,
                password,
                req.page_index,
                target_id,
                &spec,
            )
        }
        AnnotationAction::Delete => {
            let target_id = req.annotation_id.as_deref().ok_or_else(|| {
                ZunError::InvalidArgument(
                    "AnnotationMutationRequest(Delete) requires annotation_id".into(),
                )
            })?;
            delete_annot_cos(raw_bytes, password, req.page_index, target_id)
        }
    }
}
