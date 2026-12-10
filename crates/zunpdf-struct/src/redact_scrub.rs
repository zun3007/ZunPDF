//! Pure-Rust structural COS scrub for redacted PDFs: removes hidden metadata,
//! intersecting annotations, structure trees, and orphaned indirect objects.

use std::collections::HashSet;

use lopdf::{Document, Object, ObjectId};
use zunpdf_core::{CycleGuard, PdfRect, RedactionRegion, SafetyPolicy, ZunError, ZunResult};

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

fn scrub_page_annots(
    doc: &mut Document,
    page_id: ObjectId,
    regions: &[&RedactionRegion],
    removed_ids: &mut HashSet<ObjectId>,
) {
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
    let mut filtered = Vec::with_capacity(annot_items.len());
    for item in annot_items {
        if annot_item_intersects_regions(doc, &item, regions) {
            if let Object::Reference(oid) = item {
                removed_ids.insert(oid);
            }
        } else {
            filtered.push(item);
        }
    }

    if let Ok(page_dict) = doc.get_dictionary_mut(page_id) {
        if filtered.is_empty() {
            page_dict.remove(b"Annots");
        } else {
            page_dict.set("Annots", filtered);
        }
    }
}

fn resolve_array_items(
    doc: &Document,
    obj: Option<&Object>,
) -> Option<(Vec<Object>, Option<ObjectId>)> {
    match obj? {
        Object::Array(arr) => Some((arr.clone(), None)),
        Object::Reference(arr_id) => doc
            .get_object(*arr_id)
            .and_then(Object::as_array)
            .ok()
            .map(|arr| (arr.clone(), Some(*arr_id))),
        _ => None,
    }
}

fn store_updated_array(
    doc: &mut Document,
    owner_id: ObjectId,
    key: &[u8],
    indirect_id: Option<ObjectId>,
    items: Vec<Object>,
    remove_when_empty: bool,
) {
    if remove_when_empty && items.is_empty() {
        if let Ok(dict) = doc.get_dictionary_mut(owner_id) {
            dict.remove(key);
        }
        return;
    }
    if let Some(arr_id) = indirect_id
        && let Ok(Object::Array(arr)) = doc.get_object_mut(arr_id)
    {
        *arr = items;
        return;
    }
    if let Ok(dict) = doc.get_dictionary_mut(owner_id) {
        dict.set(key, items);
    }
}

/// Recursively scrub a field/widget node and its nested `/Kids`.
/// Returns `(prune_self, any_descendant_removed)`.
fn scrub_field_node(
    doc: &mut Document,
    fid: ObjectId,
    removed_ids: &HashSet<ObjectId>,
    guard: &mut CycleGuard<ObjectId>,
) -> (bool, bool) {
    if guard.enter(fid).is_err() {
        return (false, false);
    }

    let remove_self = removed_ids.contains(&fid);
    let kids_info = doc
        .get_dictionary(fid)
        .ok()
        .and_then(|d| resolve_array_items(doc, d.get(b"Kids").ok()));

    let mut any_descendant_removed = false;
    if let Some((kids, indirect_kids_id)) = kids_info {
        let mut kept_kids = Vec::with_capacity(kids.len());
        for kid in kids {
            if let Ok(kid_id) = kid.as_reference() {
                let (prune_kid, kid_changed) = scrub_field_node(doc, kid_id, removed_ids, guard);
                if prune_kid || kid_changed {
                    any_descendant_removed = true;
                }
                if !prune_kid {
                    kept_kids.push(kid);
                }
            } else {
                kept_kids.push(kid);
            }
        }
        if any_descendant_removed || remove_self {
            store_updated_array(doc, fid, b"Kids", indirect_kids_id, kept_kids, false);
        }
    }

    if (remove_self || any_descendant_removed)
        && let Ok(fdict) = doc.get_dictionary_mut(fid)
    {
        fdict.remove(b"V");
        fdict.remove(b"DV");
        fdict.remove(b"AP");
    }

    guard.leave(&fid);
    (remove_self, remove_self || any_descendant_removed)
}

fn scrub_acroform_dict(
    doc: &mut Document,
    acro_dict: &mut lopdf::Dictionary,
    removed_ids: &HashSet<ObjectId>,
) {
    let Some((fields, indirect_fields_id)) =
        resolve_array_items(doc, acro_dict.get(b"Fields").ok())
    else {
        return;
    };

    let mut guard = CycleGuard::new(
        SafetyPolicy::default().max_recursion_depth,
        "acroform_scrub",
    );
    let mut kept_fields = Vec::with_capacity(fields.len());
    let mut pruned_any = false;

    for item in fields {
        if let Ok(fid) = item.as_reference() {
            let (prune, _) = scrub_field_node(doc, fid, removed_ids, &mut guard);
            if prune {
                pruned_any = true;
            } else {
                kept_fields.push(item);
            }
        } else {
            kept_fields.push(item);
        }
    }

    if pruned_any {
        if kept_fields.is_empty() {
            acro_dict.remove(b"Fields");
        } else if let Some(arr_id) = indirect_fields_id
            && let Ok(Object::Array(arr)) = doc.get_object_mut(arr_id)
        {
            *arr = kept_fields;
        } else {
            acro_dict.set("Fields", kept_fields);
        }
    }
}

fn scrub_acroform_fields(doc: &mut Document, removed_ids: &HashSet<ObjectId>) {
    if removed_ids.is_empty() {
        return;
    }
    let Some(cat_id) = doc
        .trailer
        .get(b"Root")
        .ok()
        .and_then(|o| o.as_reference().ok())
    else {
        return;
    };
    let Some(acro_obj) = doc
        .get_dictionary(cat_id)
        .ok()
        .and_then(|cat| cat.get(b"AcroForm").ok())
        .cloned()
    else {
        return;
    };

    match acro_obj {
        Object::Reference(acro_id) => {
            if let Ok(mut acro_dict) = doc.get_dictionary(acro_id).cloned() {
                scrub_acroform_dict(doc, &mut acro_dict, removed_ids);
                if let Ok(target) = doc.get_dictionary_mut(acro_id) {
                    *target = acro_dict;
                }
            }
        }
        Object::Dictionary(mut acro_dict) => {
            scrub_acroform_dict(doc, &mut acro_dict, removed_ids);
            if let Ok(cat_dict) = doc.get_dictionary_mut(cat_id) {
                cat_dict.set("AcroForm", Object::Dictionary(acro_dict));
            }
        }
        _ => {}
    }
}

/// Remove `/Info`, `/Metadata`, `/PieceInfo`, `/StructTreeRoot`, intersecting `/Annots` + `/AcroForm` values, and prune orphans.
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
    let mut removed_annot_ids = HashSet::new();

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
            scrub_page_annots(&mut doc, page_id, &page_regs, &mut removed_annot_ids);
        }
    }

    scrub_acroform_fields(&mut doc, &removed_annot_ids);
    doc.prune_objects();
    doc.renumber_objects();
    save_compact_pdf(&mut doc)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::dictionary;

    fn build_inline_acroform_test_pdf() -> Vec<u8> {
        let mut doc = Document::with_version("1.5");
        let pages_tree_id = doc.new_object_id();
        let page_id = doc.new_object_id();

        let removed_widget = doc.add_object(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Widget",
            "Rect" => vec![10.into(), 10.into(), 100.into(), 40.into()],
            "V" => "SecretWidget",
            "DV" => "DefaultWidget",
            "AP" => dictionary! {},
        });
        let kept_widget = doc.add_object(dictionary! {
            "Type" => "Annot",
            "Subtype" => "Widget",
            "Rect" => vec![300.into(), 300.into(), 400.into(), 340.into()],
        });
        let child_field = doc.add_object(dictionary! {
            "T" => "Child",
            "V" => "SecretChild",
            "DV" => "DefaultChild",
            "AP" => dictionary! {},
            "Kids" => vec![removed_widget.into(), kept_widget.into()],
        });
        let parent_field = doc.add_object(dictionary! {
            "T" => "Parent",
            "V" => "SecretParent",
            "DV" => "DefaultParent",
            "AP" => dictionary! {},
            "Kids" => vec![child_field.into()],
        });
        let untouched_field = doc.add_object(dictionary! {
            "T" => "Safe",
            "V" => "KeepMe",
            "Kids" => vec![kept_widget.into()],
        });

        doc.objects.insert(
            page_id,
            Object::Dictionary(dictionary! {
                "Type" => "Page",
                "Parent" => pages_tree_id,
                "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
                "Annots" => vec![removed_widget.into(), kept_widget.into()],
            }),
        );
        doc.objects.insert(
            pages_tree_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => vec![page_id.into()],
                "Count" => 1,
            }),
        );
        let catalog_id = doc.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_tree_id,
            "AcroForm" => dictionary! {
                "Fields" => vec![parent_field.into(), untouched_field.into()],
            },
        });
        doc.trailer.set("Root", catalog_id);

        let mut raw = Vec::new();
        doc.save_to(&mut raw).expect("save test pdf");
        raw
    }

    #[test]
    fn scrubs_inline_acroform_and_nested_kids() {
        let raw = build_inline_acroform_test_pdf();

        let regions = vec![RedactionRegion {
            page_index: 0,
            rect: PdfRect::new(0.0, 0.0, 120.0, 50.0),
            label: None,
            fill_rgb: [0, 0, 0],
        }];
        let scrubbed_bytes = scrub_redacted_cos(&raw, &regions).expect("scrub cos");
        let scrubbed = Document::load_mem(&scrubbed_bytes).expect("reload scrubbed");

        let cat_id = scrubbed
            .trailer
            .get(b"Root")
            .and_then(Object::as_reference)
            .expect("catalog");
        let acro = scrubbed
            .get_dictionary(cat_id)
            .and_then(|c| c.get(b"AcroForm"))
            .and_then(Object::as_dict)
            .expect("inline AcroForm");
        let fields = acro
            .get(b"Fields")
            .and_then(Object::as_array)
            .expect("AcroForm Fields");
        assert_eq!(fields.len(), 2);

        let p_id = fields[0].as_reference().expect("parent ref");
        let p_dict = scrubbed.get_dictionary(p_id).expect("parent dict");
        assert!(!p_dict.has(b"V"));
        assert!(!p_dict.has(b"DV"));
        assert!(!p_dict.has(b"AP"));

        let p_kids = p_dict
            .get(b"Kids")
            .and_then(Object::as_array)
            .expect("parent kids");
        let c_id = p_kids[0].as_reference().expect("child ref");
        let c_dict = scrubbed.get_dictionary(c_id).expect("child dict");
        assert!(!c_dict.has(b"V"));
        assert!(!c_dict.has(b"DV"));
        assert!(!c_dict.has(b"AP"));

        let c_kids = c_dict
            .get(b"Kids")
            .and_then(Object::as_array)
            .expect("child kids");
        assert_eq!(c_kids.len(), 1, "removed widget ref must be pruned");

        let u_id = fields[1].as_reference().expect("untouched ref");
        let u_dict = scrubbed.get_dictionary(u_id).expect("untouched dict");
        assert!(u_dict.has(b"V"), "unrelated field /V should remain");
    }

    #[test]
    fn cycle_guard_stops_cyclic_kids_traversal() {
        let mut cyc_doc = Document::with_version("1.5");
        let a = cyc_doc.new_object_id();
        let b = cyc_doc.new_object_id();
        cyc_doc.objects.insert(
            a,
            Object::Dictionary(dictionary! { "Kids" => vec![b.into()] }),
        );
        cyc_doc.objects.insert(
            b,
            Object::Dictionary(dictionary! { "Kids" => vec![a.into()] }),
        );
        let mut removed = HashSet::new();
        removed.insert(cyc_doc.new_object_id());
        let mut guard = CycleGuard::new(16, "acroform_cycle_test");
        let (prune, changed) = scrub_field_node(&mut cyc_doc, a, &removed, &mut guard);
        assert!(!prune && !changed);
    }
}
