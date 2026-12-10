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

fn first_on_state_in_ap(doc: &Document, dict: &Dictionary) -> Option<Vec<u8>> {
    let ap_obj = dict.get(b"AP").ok()?;
    let ap_dict = match ap_obj {
        Object::Dictionary(d) => d,
        Object::Reference(id) => doc.get_dictionary(*id).ok()?,
        _ => return None,
    };
    let n_obj = ap_dict.get(b"N").ok()?;
    let n_dict = match n_obj {
        Object::Dictionary(d) => d,
        Object::Reference(id) => doc.get_dictionary(*id).ok()?,
        _ => return None,
    };
    n_dict
        .iter()
        .map(|(k, _)| k)
        .find(|k| k.as_slice() != b"Off")
        .cloned()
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
        let mut kid_on_states: Vec<(ObjectId, Vec<u8>)> = Vec::with_capacity(kid_ids.len());
        for &kid_id in kid_ids {
            if let Ok(d) = doc.get_dictionary(kid_id) {
                let on = first_on_state_in_ap(doc, d).unwrap_or_else(|| b"Yes".to_vec());
                if chosen.is_none() && update.checked {
                    chosen = Some(on.clone());
                }
                kid_on_states.push((kid_id, on));
            }
        }
        let target_state = chosen.unwrap_or_else(|| b"Off".to_vec());
        if let Ok(Object::Dictionary(d)) = doc.get_object_mut(field_id) {
            d.set("V", Object::Name(target_state.clone()));
        }
        for (kid_id, on_state) in kid_on_states {
            let as_name = if target_state != b"Off" && on_state == target_state {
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

    let update_opt = ctx
        .by_name
        .get(&full_name)
        .copied()
        .or_else(|| partial.as_ref().and_then(|p| ctx.by_name.get(p).copied()));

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

    let by_name: HashMap<String, &FormFieldUpdate> = updates
        .iter()
        .map(|u| (u.name.trim().to_string(), u))
        .collect();

    let acro_id_opt = doc
        .catalog()
        .ok()
        .and_then(|c| c.get(b"AcroForm").ok())
        .and_then(|o| o.as_reference().ok());

    let root_fields: Vec<ObjectId> = doc
        .catalog()
        .ok()
        .and_then(|c| c.get(b"AcroForm").ok())
        .and_then(|o| match o {
            Object::Dictionary(d) => Some(d),
            Object::Reference(id) => doc.get_dictionary(*id).ok(),
            _ => None,
        })
        .and_then(|acro| acro.get(b"Fields").ok())
        .and_then(|o| match o {
            Object::Array(a) => Some(a.clone()),
            _ => None,
        })
        .unwrap_or_default()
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::loader::bind_pdfium;
    use std::path::PathBuf;

    fn sample_path(rel: &str) -> Option<PathBuf> {
        let mut cur = std::env::current_dir().ok()?;
        loop {
            let p = cur.join("samples").join(rel);
            if p.is_file() {
                return Some(p);
            }
            if !cur.pop() {
                return None;
            }
        }
    }

    #[test]
    fn lists_and_fills_real_acroform_samples_with_vietnamese_and_flatten() {
        let Ok(pdfium) = bind_pdfium() else {
            return;
        };
        if let Some(libre) = sample_path("02-forms-acroform-and-xfa/libreoffice-form.pdf") {
            let fields = list_form_fields(&pdfium, &libre, None).expect("list libreoffice form");
            assert_ne!(fields, [] as [FormFieldInfo; 0]);

            let dir = std::env::temp_dir().join(format!("zunpdf_form_test_{}", std::process::id()));
            let _ = std::fs::create_dir_all(&dir);
            let filled = dir.join("filled.pdf");
            let flat = dir.join("flattened.pdf");

            let updates: Vec<FormFieldUpdate> = fields
                .iter()
                .filter(|f| !f.read_only)
                .take(4)
                .map(|f| match f.kind {
                    FormFieldKind::Checkbox => FormFieldUpdate {
                        name: f.name.clone(),
                        value: "Yes".to_string(),
                        checked: true,
                    },
                    FormFieldKind::Dropdown | FormFieldKind::ListBox => FormFieldUpdate {
                        name: f.name.clone(),
                        value: f.options.first().cloned().unwrap_or_default(),
                        checked: true,
                    },
                    _ => FormFieldUpdate {
                        name: f.name.clone(),
                        value: "Nguyễn Văn An".to_string(),
                        checked: false,
                    },
                })
                .collect();

            let rep = fill_form_fields(&pdfium, &libre, None, &updates, false, &filled)
                .expect("fill form");
            assert!(rep.fields_updated > 0);
            let reopened = list_form_fields(&pdfium, &filled, None).expect("relist filled");
            assert!(
                reopened
                    .iter()
                    .any(|f| f.value.contains("Nguyễn Văn An") || f.checked)
            );

            let flat_rep =
                fill_form_fields(&pdfium, &filled, None, &[], true, &flat).expect("flatten form");
            assert!(flat_rep.flattened);
            let post_flat = list_form_fields(&pdfium, &flat, None).expect("relist flat");
            assert_eq!(post_flat, [] as [FormFieldInfo; 0]);
            let _ = std::fs::remove_dir_all(&dir);
        }

        if let Some(f1040) = sample_path("02-forms-acroform-and-xfa/irs-f1040-acroform.pdf") {
            let fields = list_form_fields(&pdfium, &f1040, None).expect("list irs f1040");
            assert!(fields.len() > 20);
        }
    }
}
