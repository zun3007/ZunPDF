//! Interactive `AcroForm` inspection (`list_form_fields`), COS filling & optional flattening (`forms.rs`).

use std::collections::HashMap;
use std::path::Path;

use lopdf::{Dictionary, Document, Object, ObjectId, StringFormat};
use pdfium_render::prelude::*;
use zunpdf_core::{
    CycleGuard, FormFieldInfo, FormFieldKind, FormFieldUpdate, FormFillReport, SafetyPolicy,
    ZunError, ZunResult,
};
use zunpdf_struct::{decode_pdf_string, load_document_tolerant};

use crate::office_ops::write_bytes_atomic;
use crate::render::{maybe_reencrypt_source, open_document_path};

fn form_field_to_info(
    field: &PdfFormField<'_>,
    page_index: u32,
    rect: [f32; 4],
) -> Option<FormFieldInfo> {
    let name = field
        .name()
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    if name.is_empty() {
        return None;
    }
    let read_only = field.is_read_only();
    match field {
        PdfFormField::Text(t) => Some(FormFieldInfo {
            name,
            kind: FormFieldKind::Text,
            page_index,
            rect,
            value: t.value().unwrap_or_default(),
            options: Vec::new(),
            checked: false,
            read_only,
        }),
        PdfFormField::Checkbox(c) => {
            let ap = c.appearance_stream();
            let checked = ap
                .as_deref()
                .is_some_and(|s| !s.is_empty() && s != "Off" && s != "/Off")
                || c.is_checked().unwrap_or(false);
            let value = c.group_value().or(ap).unwrap_or_else(|| {
                if checked {
                    "Yes".to_string()
                } else {
                    "Off".to_string()
                }
            });
            Some(FormFieldInfo {
                name,
                kind: FormFieldKind::Checkbox,
                page_index,
                rect,
                value,
                options: Vec::new(),
                checked,
                read_only,
            })
        }
        PdfFormField::RadioButton(r) => {
            let ap = r.appearance_stream();
            let checked = r.is_checked().unwrap_or(false);
            let value = ap.or_else(|| r.group_value()).unwrap_or_default();
            Some(FormFieldInfo {
                name,
                kind: FormFieldKind::Radio,
                page_index,
                rect,
                value,
                options: Vec::new(),
                checked,
                read_only,
            })
        }
        PdfFormField::ComboBox(cb) => Some(FormFieldInfo {
            name,
            kind: FormFieldKind::Dropdown,
            page_index,
            rect,
            value: cb.value().unwrap_or_default(),
            options: cb
                .options()
                .iter()
                .filter_map(|o| o.label().cloned())
                .collect(),
            checked: false,
            read_only,
        }),
        PdfFormField::ListBox(lb) => Some(FormFieldInfo {
            name,
            kind: FormFieldKind::ListBox,
            page_index,
            rect,
            value: lb.value().unwrap_or_default(),
            options: lb
                .options()
                .iter()
                .filter_map(|o| o.label().cloned())
                .collect(),
            checked: false,
            read_only,
        }),
        PdfFormField::PushButton(_) | PdfFormField::Signature(_) | PdfFormField::Unknown(_) => None,
    }
}

/// Inspect all interactive `AcroForm` widgets across every page of `input`.
pub fn list_form_fields(
    pdfium: &Pdfium,
    input: &Path,
    password: Option<&str>,
) -> ZunResult<Vec<FormFieldInfo>> {
    let doc = open_document_path(pdfium, input, password)?;
    let mut fields = Vec::new();
    for (page_idx_usize, page) in doc.pages().iter().enumerate() {
        let page_index = u32::try_from(page_idx_usize).unwrap_or(0);
        for annot in page.annotations().iter() {
            let Some(field) = annot.as_form_field() else {
                continue;
            };
            let rect = annot.bounds().map_or([0.0; 4], |b| {
                [
                    b.left().value,
                    b.bottom().value,
                    b.right().value,
                    b.top().value,
                ]
            });
            if let Some(info) = form_field_to_info(field, page_index, rect) {
                fields.push(info);
            }
        }
    }
    Ok(fields)
}

fn encode_pdf_unicode(value: &str) -> Object {
    if value.is_ascii() {
        return Object::String(value.as_bytes().to_vec(), StringFormat::Literal);
    }
    let mut bytes = Vec::with_capacity(2 + value.len() * 2);
    bytes.push(0xFE);
    bytes.push(0xFF);
    for unit in value.encode_utf16() {
        bytes.extend_from_slice(&unit.to_be_bytes());
    }
    Object::String(bytes, StringFormat::Literal)
}

fn ap_n_on_states(doc: &Document, dict: &Dictionary) -> Vec<Vec<u8>> {
    let Ok(ap_obj) = dict.get(b"AP") else {
        return Vec::new();
    };
    let ap_dict = match ap_obj {
        Object::Dictionary(d) => d,
        Object::Reference(id) => match doc.get_dictionary(*id) {
            Ok(d) => d,
            Err(_) => return Vec::new(),
        },
        _ => return Vec::new(),
    };
    let Ok(n_obj) = ap_dict.get(b"N") else {
        return Vec::new();
    };
    let n_dict = match n_obj {
        Object::Dictionary(d) => d,
        Object::Reference(id) => match doc.get_dictionary(*id) {
            Ok(d) => d,
            Err(_) => return Vec::new(),
        },
        _ => return Vec::new(),
    };
    n_dict
        .iter()
        .map(|(k, _)| k)
        .filter(|k| k.as_slice() != b"Off")
        .cloned()
        .collect()
}

fn first_on_state_in_ap(doc: &Document, dict: &Dictionary) -> Option<Vec<u8>> {
    ap_n_on_states(doc, dict).into_iter().next()
}

fn extract_opt_entries(doc: &Document, dict: &Dictionary) -> Vec<(String, String)> {
    let Ok(opt_obj) = dict.get(b"Opt") else {
        return Vec::new();
    };
    let arr = match opt_obj {
        Object::Array(a) => a,
        Object::Reference(id) => match doc.get_object(*id) {
            Ok(Object::Array(a)) => a,
            _ => return Vec::new(),
        },
        _ => return Vec::new(),
    };
    arr.iter()
        .filter_map(|item| match item {
            Object::String(bytes, _) => {
                let s = decode_pdf_string(bytes);
                Some((s.clone(), s))
            }
            Object::Array(pair) => {
                let export = pair.first().and_then(|o| match o {
                    Object::String(bytes, _) => Some(decode_pdf_string(bytes)),
                    _ => None,
                });
                let label = pair.get(1).and_then(|o| match o {
                    Object::String(bytes, _) => Some(decode_pdf_string(bytes)),
                    _ => None,
                });
                match (export, label) {
                    (Some(e), Some(l)) => Some((e, l)),
                    (Some(e), None) => Some((e.clone(), e)),
                    _ => None,
                }
            }
            _ => None,
        })
        .collect()
}

fn strip_ap_from_ids(doc: &mut Document, ids: &[ObjectId]) {
    for &id in ids {
        if let Ok(Object::Dictionary(d)) = doc.get_object_mut(id) {
            d.remove(b"AP");
        }
    }
}

fn apply_choice_update(doc: &mut Document, field_id: ObjectId, value: &str, kid_ids: &[ObjectId]) {
    let opts = doc
        .get_dictionary(field_id)
        .ok()
        .map(|d| extract_opt_entries(doc, d))
        .unwrap_or_default();
    let matched = opts
        .iter()
        .enumerate()
        .find(|(_, (exp, lbl))| exp == value || lbl == value);
    let chosen_export = matched
        .map_or(value, |(_, (exp, _))| exp.as_str())
        .to_string();
    let idx_opt = matched.map(|(i, _)| i);

    if let Ok(Object::Dictionary(d)) = doc.get_object_mut(field_id) {
        d.set("V", encode_pdf_unicode(&chosen_export));
        if let Some(idx) = idx_opt
            && let Ok(idx_i64) = i64::try_from(idx)
        {
            d.set("I", Object::Array(vec![Object::Integer(idx_i64)]));
        }
        d.remove(b"AP");
    }
    strip_ap_from_ids(doc, kid_ids);
}

fn apply_button_update(
    doc: &mut Document,
    field_id: ObjectId,
    kid_ids: &[ObjectId],
    ff: i64,
    update: &FormFieldUpdate,
) {
    let is_radio = (ff & (1 << 15)) != 0;
    if is_radio {
        let wanted = update
            .value
            .trim()
            .trim_start_matches('/')
            .as_bytes()
            .to_vec();
        let mut chosen = (!wanted.is_empty() && wanted != b"Off").then_some(wanted);
        if kid_ids.is_empty() {
            let on_states = doc
                .get_dictionary(field_id)
                .ok()
                .map(|d| ap_n_on_states(doc, d))
                .unwrap_or_default();
            if chosen.is_none() && update.checked {
                chosen = on_states.first().cloned().or_else(|| Some(b"Yes".to_vec()));
            }
            let target_state = chosen.unwrap_or_else(|| b"Off".to_vec());
            let widget_matches = target_state != b"Off"
                && (on_states.iter().any(|s| s == &target_state)
                    || (on_states.is_empty() && update.checked));
            let as_name = if widget_matches {
                target_state.clone()
            } else {
                b"Off".to_vec()
            };
            if let Ok(Object::Dictionary(d)) = doc.get_object_mut(field_id) {
                d.set("V", Object::Name(target_state));
                if d.get(b"Subtype")
                    .is_ok_and(|s| matches!(s, Object::Name(n) if n == b"Widget"))
                {
                    d.set("AS", Object::Name(as_name));
                }
            }
            return;
        }
        let mut kid_on_states: Vec<(ObjectId, Vec<Vec<u8>>)> = Vec::with_capacity(kid_ids.len());
        for &kid_id in kid_ids {
            if let Ok(d) = doc.get_dictionary(kid_id) {
                let mut states = ap_n_on_states(doc, d);
                if states.is_empty() {
                    states.push(b"Yes".to_vec());
                }
                if chosen.is_none() && update.checked {
                    chosen = states.first().cloned();
                }
                kid_on_states.push((kid_id, states));
            }
        }
        let target_state = chosen.unwrap_or_else(|| b"Off".to_vec());
        if let Ok(Object::Dictionary(d)) = doc.get_object_mut(field_id) {
            d.set("V", Object::Name(target_state.clone()));
        }
        for (kid_id, on_states) in kid_on_states {
            let as_name = if target_state != b"Off" && on_states.iter().any(|s| s == &target_state)
            {
                target_state.clone()
            } else {
                b"Off".to_vec()
            };
            if let Ok(Object::Dictionary(d)) = doc.get_object_mut(kid_id) {
                d.set("AS", Object::Name(as_name));
            }
        }
        return;
    }

    let mut on_name = doc
        .get_dictionary(field_id)
        .ok()
        .and_then(|d| first_on_state_in_ap(doc, d));
    if on_name.is_none() {
        for &kid_id in kid_ids {
            if let Ok(d) = doc.get_dictionary(kid_id)
                && let Some(st) = first_on_state_in_ap(doc, d)
            {
                on_name = Some(st);
                break;
            }
        }
    }
    let state = if update.checked {
        on_name.unwrap_or_else(|| b"Yes".to_vec())
    } else {
        b"Off".to_vec()
    };
    if let Ok(Object::Dictionary(d)) = doc.get_object_mut(field_id) {
        d.set("V", Object::Name(state.clone()));
        if d.get(b"Subtype")
            .is_ok_and(|s| matches!(s, Object::Name(n) if n == b"Widget"))
        {
            d.set("AS", Object::Name(state.clone()));
        }
    }
    for &kid_id in kid_ids {
        if let Ok(Object::Dictionary(d)) = doc.get_object_mut(kid_id) {
            d.set("AS", Object::Name(state.clone()));
        }
    }
}

struct AcroUpdateCtx<'a> {
    by_name: &'a HashMap<String, &'a FormFieldUpdate>,
    updated: usize,
}

fn walk_and_update_field(
    doc: &mut Document,
    field_id: ObjectId,
    prefix: &str,
    parent_field_type: Option<&[u8]>,
    parent_flags: i64,
    guard: &mut CycleGuard<ObjectId>,
    ctx: &mut AcroUpdateCtx<'_>,
) {
    if guard.enter(field_id).is_err() {
        return;
    }
    let Ok(dict) = doc.get_dictionary(field_id).cloned() else {
        guard.leave(&field_id);
        return;
    };

    let partial = dict.get(b"T").ok().and_then(|o| match o {
        Object::String(bytes, _) => Some(decode_pdf_string(bytes)),
        _ => None,
    });
    let full_name = match (&partial, prefix.is_empty()) {
        (Some(t), true) => t.clone(),
        (Some(t), false) => format!("{prefix}.{t}"),
        (None, _) => prefix.to_string(),
    };
    let field_type_owned: Option<Vec<u8>> = dict
        .get(b"FT")
        .ok()
        .and_then(|o| match o {
            Object::Name(n) => Some(n.clone()),
            _ => None,
        })
        .or_else(|| parent_field_type.map(<[u8]>::to_vec));
    let flags = dict
        .get(b"Ff")
        .ok()
        .and_then(|o| o.as_i64().ok())
        .unwrap_or(parent_flags);

    let kid_ids: Vec<ObjectId> = match dict.get(b"Kids") {
        Ok(Object::Array(arr)) => arr.iter().filter_map(|o| o.as_reference().ok()).collect(),
        _ => Vec::new(),
    };

    let update_opt = if partial.is_some() {
        ctx.by_name
            .get(&full_name)
            .copied()
            .or_else(|| partial.as_ref().and_then(|p| ctx.by_name.get(p).copied()))
    } else {
        None
    };

    if let Some(update) = update_opt
        && let Some(ft) = field_type_owned.as_deref()
    {
        match ft {
            b"Tx" => {
                if let Ok(Object::Dictionary(d)) = doc.get_object_mut(field_id) {
                    d.set("V", encode_pdf_unicode(&update.value));
                    d.remove(b"AP");
                }
                strip_ap_from_ids(doc, &kid_ids);
                ctx.updated += 1;
            }
            b"Ch" => {
                apply_choice_update(doc, field_id, &update.value, &kid_ids);
                ctx.updated += 1;
            }
            b"Btn" if (flags & (1 << 16)) == 0 => {
                apply_button_update(doc, field_id, &kid_ids, flags, update);
                ctx.updated += 1;
            }
            _ => {}
        }
    }

    for kid_id in kid_ids {
        walk_and_update_field(
            doc,
            kid_id,
            &full_name,
            field_type_owned.as_deref(),
            flags,
            guard,
            ctx,
        );
    }
    guard.leave(&field_id);
}

fn flatten_bytes_via_pdfium(
    pdfium: &Pdfium,
    bytes: &[u8],
    password: Option<&str>,
) -> ZunResult<Vec<u8>> {
    let mut doc = pdfium
        .load_pdf_from_byte_slice(bytes, password)
        .map_err(|err| ZunError::PdfOpen(format!("PDFium form flatten open failed: {err}")))?;
    for mut page in doc.pages_mut().iter() {
        page.flatten()
            .map_err(|err| ZunError::PdfOpen(format!("PDFium flatten failed: {err}")))?;
    }
    doc.save_to_bytes()
        .map_err(|err| ZunError::PdfOpen(format!("Flattened save_to_bytes failed: {err}")))
}

/// Update `AcroForm` field values (preserving Vietnamese UTF-16BE & optional static flattening).
pub fn fill_form_fields(
    pdfium: &Pdfium,
    input: &Path,
    password: Option<&str>,
    updates: &[FormFieldUpdate],
    flatten: bool,
    output: &Path,
) -> ZunResult<FormFillReport> {
    let passwords: Vec<&str> = password.into_iter().collect();
    let mut doc = load_document_tolerant(input, &passwords)?.doc;

    let mut by_name: HashMap<String, &FormFieldUpdate> = HashMap::with_capacity(updates.len());
    for update in updates {
        let key = update.name.trim().to_string();
        match by_name.get(&key) {
            Some(existing) if existing.checked && !update.checked => {}
            _ => {
                by_name.insert(key, update);
            }
        }
    }

    let acro_id_opt = doc
        .catalog()
        .ok()
        .and_then(|c| c.get(b"AcroForm").ok())
        .and_then(|o| o.as_reference().ok());

    let acro_fields_obj = doc
        .catalog()
        .ok()
        .and_then(|c| c.get(b"AcroForm").ok())
        .and_then(|o| match o {
            Object::Dictionary(d) => Some(d),
            Object::Reference(id) => doc.get_dictionary(*id).ok(),
            _ => None,
        })
        .and_then(|acro| acro.get(b"Fields").ok())
        .cloned();
    let root_fields: Vec<ObjectId> = match acro_fields_obj {
        Some(Object::Array(a)) => a,
        Some(Object::Reference(id)) => match doc.get_object(id) {
            Ok(Object::Array(a)) => a.clone(),
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
    .into_iter()
    .filter_map(|o| o.as_reference().ok())
    .collect();

    let mut ctx = AcroUpdateCtx {
        by_name: &by_name,
        updated: 0,
    };
    let mut guard = CycleGuard::new(SafetyPolicy::default().max_recursion_depth, "acroform_fill");
    for root_id in root_fields {
        walk_and_update_field(&mut doc, root_id, "", None, 0, &mut guard, &mut ctx);
    }

    if let Some(acro_id) = acro_id_opt
        && let Ok(Object::Dictionary(acro_dict)) = doc.get_object_mut(acro_id)
    {
        acro_dict.set("NeedAppearances", Object::Boolean(true));
    } else if let Ok(cat) = doc.catalog_mut()
        && let Ok(Object::Dictionary(acro_dict)) = cat.get_mut(b"AcroForm")
    {
        acro_dict.set("NeedAppearances", Object::Boolean(true));
    }

    let mut cos_bytes = Vec::new();
    doc.save_to(&mut cos_bytes)
        .map_err(|err| ZunError::Structural(format!("Save filled AcroForm failed: {err}")))?;

    let pre_encrypt = if flatten {
        flatten_bytes_via_pdfium(pdfium, &cos_bytes, password)?
    } else {
        cos_bytes
    };
    let final_bytes = maybe_reencrypt_source(pre_encrypt, input, password)?;
    write_bytes_atomic(&final_bytes, output)?;

    Ok(FormFillReport {
        output_path: output.to_string_lossy().into_owned(),
        fields_updated: ctx.updated,
        flattened: flatten,
    })
}
