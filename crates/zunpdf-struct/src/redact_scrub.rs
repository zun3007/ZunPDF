//! Pure-Rust structural COS scrub for redacted PDFs: removes hidden metadata,
//! intersecting annotations, structure trees, and orphaned indirect objects.

use std::collections::HashSet;

use lopdf::{Document, Object, ObjectId};
use zunpdf_core::{PdfRect, RedactionRegion, ZunError, ZunResult};

use crate::compress::save_compact_pdf;

fn normalize_rect(r: PdfRect) -> (f32, f32, f32, f32) {
    (
        r.left.min(r.right),
        r.bottom.min(r.top),
        r.left.max(r.right),
        r.bottom.max(r.top),
    )
}

fn rects_intersect(a: PdfRect, b: PdfRect) -> bool {
    let (al, ab, ar, at) = normalize_rect(a);
    let (bl, bb, br, bt) = normalize_rect(b);
    al <= br && ar >= bl && ab <= bt && at >= bb
}

fn obj_to_f32(obj: &Object) -> Option<f32> {
    match obj {
        Object::Real(v) => Some(*v as f32),
        Object::Integer(v) => Some(*v as f32),
        _ => None,
    }
}

fn annot_dict_intersects_regions(dict: &lopdf::Dictionary, regions: &[&RedactionRegion]) -> bool {
    let Ok(rect_arr) = dict.get(b"Rect").and_then(Object::as_array) else {
        return false;
    };
    if rect_arr.len() != 4 {
        return false;
    }
    let (Some(left), Some(bottom), Some(right), Some(top)) = (
        obj_to_f32(&rect_arr[0]),
        obj_to_f32(&rect_arr[1]),
        obj_to_f32(&rect_arr[2]),
        obj_to_f32(&rect_arr[3]),
    ) else {
        return false;
    };
    let annot_rect = PdfRect {
        left,
        bottom,
        right,
        top,
    };
    regions
        .iter()
        .any(|reg| rects_intersect(annot_rect, reg.rect))
}

fn annot_item_intersects_regions(
    doc: &Document,
    item: &Object,
    regions: &[&RedactionRegion],
) -> bool {
    match item {
        Object::Reference(id) => doc
            .get_dictionary(*id)
            .is_ok_and(|dict| annot_dict_intersects_regions(dict, regions)),
        Object::Dictionary(dict) => annot_dict_intersects_regions(dict, regions),
        _ => false,
    }
}

fn scrub_page_annots(doc: &mut Document, page_id: ObjectId, regions: &[&RedactionRegion]) {
    let annot_items = {
        let Ok(page_dict) = doc.get_dictionary(page_id) else {
            return;
        };
        let Ok(annots_obj) = page_dict.get(b"Annots") else {
            return;
        };
        match annots_obj {
            Object::Array(arr) => arr.clone(),
            Object::Reference(arr_id) => doc
                .get_object(*arr_id)
                .and_then(Object::as_array)
                .cloned()
                .unwrap_or_default(),
            _ => Vec::new(),
        }
    };
    if annot_items.is_empty() {
        return;
    }
    let filtered: Vec<Object> = annot_items
        .into_iter()
        .filter(|item| !annot_item_intersects_regions(doc, item, regions))
        .collect();

    if let Ok(page_dict) = doc.get_dictionary_mut(page_id) {
        if filtered.is_empty() {
            page_dict.remove(b"Annots");
        } else {
            page_dict.set("Annots", filtered);
        }
    }
}

/// Remove `/Info`, `/Metadata`, `/PieceInfo`, `/StructTreeRoot`, intersecting `/Annots`, and prune orphans.
pub fn scrub_redacted_cos(pdf_bytes: &[u8], regions: &[RedactionRegion]) -> ZunResult<Vec<u8>> {
    let mut doc = Document::load_mem(pdf_bytes).map_err(|err| {
        ZunError::Structural(format!("COS load during redaction scrub failed: {err}"))
    })?;

    doc.trailer.remove(b"Info");
    if let Ok(cat_id) = doc.trailer.get(b"Root").and_then(Object::as_reference)
        && let Ok(cat_dict) = doc.get_dictionary_mut(cat_id)
    {
        cat_dict.remove(b"Metadata");
        cat_dict.remove(b"PieceInfo");
        cat_dict.remove(b"StructTreeRoot");
    }

    let pages_by_num = doc.get_pages();
    let redacted_page_indices: HashSet<u32> = regions.iter().map(|r| r.page_index).collect();

    for (page_num, page_id) in pages_by_num {
        if let Ok(page_dict) = doc.get_dictionary_mut(page_id) {
            page_dict.remove(b"Metadata");
            page_dict.remove(b"PieceInfo");
        }
        let page_index = page_num.saturating_sub(1);
        if redacted_page_indices.contains(&page_index) {
            let page_regs: Vec<&RedactionRegion> = regions
                .iter()
                .filter(|r| r.page_index == page_index)
                .collect();
            scrub_page_annots(&mut doc, page_id, &page_regs);
        }
    }

    doc.prune_objects();
    doc.renumber_objects();
    save_compact_pdf(&mut doc)
}
