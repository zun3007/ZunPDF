//! Optional Content Group (CAD/map layer) parser and in-memory trailer visibility patcher.

use std::collections::{HashMap, HashSet};

use lopdf::{Dictionary, Document, Object, ObjectId};
use zunpdf_core::{OcgLayer, ZunError, ZunResult};

use crate::strings::decode_pdf_string;

fn deref_dict<'a>(doc: &'a Document, obj: &'a Object) -> Option<&'a Dictionary> {
    match obj {
        Object::Dictionary(d) => Some(d),
        Object::Reference(id) => doc.get_dictionary(*id).ok(),
        _ => None,
    }
}

fn collect_object_ids(doc: &Document, dict: &Dictionary, key: &[u8]) -> HashSet<ObjectId> {
    let mut set = HashSet::new();
    let Ok(arr_obj) = dict.get(key) else {
        return set;
    };
    let arr = match arr_obj {
        Object::Array(a) => a,
        Object::Reference(id) => match doc.get_object(*id) {
            Ok(Object::Array(a)) => a,
            _ => return set,
        },
        _ => return set,
    };
    for item in arr {
        if let Object::Reference(oid) = item {
            set.insert(*oid);
        }
    }
    set
}

fn collect_ocg_list(doc: &Document, oc_props: &Dictionary) -> Vec<ObjectId> {
    let Ok(ocgs_obj) = oc_props.get(b"OCGs") else {
        return Vec::new();
    };
    let arr = match ocgs_obj {
        Object::Array(a) => a,
        Object::Reference(id) => match doc.get_object(*id) {
            Ok(Object::Array(a)) => a,
            _ => return Vec::new(),
        },
        _ => return Vec::new(),
    };
    arr.iter()
        .filter_map(|item| match item {
            Object::Reference(oid) => Some(*oid),
            _ => None,
        })
        .collect()
}

/// Extract all Optional Content Groups (`/OCProperties`) with decoded UTF-8/UTF-16 names.
#[must_use]
pub fn parse_ocg_layers(doc: &Document) -> Vec<OcgLayer> {
    let Ok(catalog) = doc.catalog() else {
        return Vec::new();
    };
    let Ok(oc_obj) = catalog.get(b"OCProperties") else {
        return Vec::new();
    };
    let Some(oc_props) = deref_dict(doc, oc_obj) else {
        return Vec::new();
    };

    let d_dict = oc_props.get(b"D").ok().and_then(|obj| deref_dict(doc, obj));

    let base_off = d_dict
        .and_then(|d| d.get(b"BaseState").ok())
        .is_some_and(|o| matches!(o, Object::Name(n) if n == b"OFF"));
    let on_ids = d_dict
        .map(|d| collect_object_ids(doc, d, b"ON"))
        .unwrap_or_default();
    let off_ids = d_dict
        .map(|d| collect_object_ids(doc, d, b"OFF"))
        .unwrap_or_default();
    let locked_ids = d_dict
        .map(|d| collect_object_ids(doc, d, b"Locked"))
        .unwrap_or_default();

    let mut layers = Vec::new();
    for oid in collect_ocg_list(doc, oc_props) {
        let name = doc
            .get_dictionary(oid)
            .ok()
            .and_then(|d| d.get(b"Name").ok())
            .and_then(|o| match o {
                Object::String(bytes, _) => Some(decode_pdf_string(bytes)),
                _ => None,
            })
            .unwrap_or_else(|| format!("Layer {}", oid.0));

        let visible = if off_ids.contains(&oid) {
            false
        } else if on_ids.contains(&oid) {
            true
        } else {
            !base_off
        };

        layers.push(OcgLayer {
            object_id: oid,
            name,
            visible,
            locked: locked_ids.contains(&oid),
        });
    }
    layers
}

fn find_default_oc_dict_mut(doc: &mut Document) -> Option<&mut Dictionary> {
    let cat_id = doc
        .trailer
        .get(b"Root")
        .ok()
        .and_then(|o| o.as_reference().ok())?;
    let oc_ref_id = {
        let cat = doc.get_dictionary(cat_id).ok()?;
        match cat.get(b"OCProperties").ok()? {
            Object::Reference(id) => Some(*id),
            _ => None,
        }
    };
    let d_ref_id = {
        let oc_dict = match oc_ref_id {
            Some(id) => doc.get_dictionary(id).ok()?,
            None => doc
                .get_dictionary(cat_id)
                .ok()?
                .get(b"OCProperties")
                .ok()
                .and_then(|o| o.as_dict().ok())?,
        };
        oc_dict.get(b"D").ok().and_then(|o| o.as_reference().ok())
    };
    if let Some(d_id) = d_ref_id {
        return doc.get_dictionary_mut(d_id).ok();
    }

    let oc_dict = if let Some(id) = oc_ref_id {
        doc.get_dictionary_mut(id).ok()?
    } else {
        let cat = doc.get_dictionary_mut(cat_id).ok()?;
        match cat.get_mut(b"OCProperties").ok()? {
            Object::Dictionary(d) => d,
            _ => return None,
        }
    };

    if !oc_dict.has(b"D") {
        oc_dict.set("D", Object::Dictionary(Dictionary::new()));
    }
    match oc_dict.get_mut(b"D").ok()? {
        Object::Dictionary(d) => Some(d),
        _ => None,
    }
}

/// Produce an in-memory PDF with updated `/OCProperties /D /ON` and `/OFF` arrays for `PDFium` preview.
pub fn patch_ocg_visibility<S: std::hash::BuildHasher>(
    doc: &Document,
    overrides: &HashMap<(u32, u16), bool, S>,
) -> ZunResult<Vec<u8>> {
    let existing = parse_ocg_layers(doc);
    let mut cloned = doc.clone();

    let mut on_refs = Vec::new();
    let mut off_refs = Vec::new();
    for layer in existing {
        let next_vis = overrides
            .get(&layer.object_id)
            .copied()
            .unwrap_or(layer.visible);
        let obj_ref = Object::Reference(layer.object_id);
        if next_vis {
            on_refs.push(obj_ref);
        } else {
            off_refs.push(obj_ref);
        }
    }

    let d_dict = find_default_oc_dict_mut(&mut cloned).ok_or_else(|| {
        ZunError::Structural("Document has no mutable /OCProperties /D dictionary".to_string())
    })?;
    d_dict.set("ON", Object::Array(on_refs));
    d_dict.set("OFF", Object::Array(off_refs));

    let mut out = Vec::new();
    cloned
        .save_to(&mut out)
        .map_err(|err| ZunError::Structural(format!("Failed to serialize OCG patch: {err}")))?;
    Ok(out)
}
