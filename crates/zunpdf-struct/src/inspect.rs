//! Structural inspection: recursive `/Kids` attachments, 4-class signatures, tags, XFA, and JS.

use std::path::Path;

use lopdf::{Dictionary, Document, Object, ObjectId};
use serde::{Deserialize, Serialize};
use zunpdf_core::{
    AttachmentInfo, CycleGuard, EncryptionInfo, OcgLayer, SafetyPolicy, SignatureClass, ZunResult,
};

use crate::ocg::parse_ocg_layers;
use crate::repair::{LoadedStructDoc, load_document_tolerant, load_document_tolerant_bytes};
use crate::strings::decode_pdf_string;

/// Comprehensive structural profile produced by `zunpdf-struct`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools)]
pub struct StructuralReport {
    pub effective_version: String,
    pub encryption: EncryptionInfo,
    pub is_linearized: bool,
    pub is_tagged: bool,
    pub has_xfa: bool,
    pub has_javascript: bool,
    pub ocg_layers: Vec<OcgLayer>,
    pub attachments: Vec<AttachmentInfo>,
    pub signatures: Vec<SignatureClass>,
}

fn deref_dict<'a>(doc: &'a Document, obj: &'a Object) -> Option<&'a Dictionary> {
    match obj {
        Object::Dictionary(d) => Some(d),
        Object::Reference(id) => doc.get_dictionary(*id).ok(),
        _ => None,
    }
}

fn filespec_info(
    doc: &Document,
    obj: &Object,
    fallback_name: &str,
    source: &str,
) -> AttachmentInfo {
    let Some(fs_dict) = deref_dict(doc, obj) else {
        return AttachmentInfo {
            name: fallback_name.to_string(),
            source: source.to_string(),
            size_bytes: None,
        };
    };

    let name = fs_dict
        .get(b"UF")
        .or_else(|_| fs_dict.get(b"F"))
        .ok()
        .and_then(|o| match o {
            Object::String(bytes, _) => Some(decode_pdf_string(bytes)),
            _ => None,
        })
        .unwrap_or_else(|| fallback_name.to_string());

    let size_bytes = fs_dict
        .get(b"EF")
        .ok()
        .and_then(|ef| deref_dict(doc, ef))
        .and_then(|ef_d| ef_d.get(b"F").ok())
        .and_then(|f| f.as_reference().ok())
        .and_then(|id| doc.get_object(id).ok())
        .and_then(|obj| match obj {
            Object::Stream(st) => st
                .dict
                .get(b"Params")
                .ok()
                .and_then(|p| deref_dict(doc, p))
                .and_then(|pd| pd.get(b"Size").ok())
                .and_then(|s| s.as_i64().ok())
                .map(|v| v.max(0) as u64)
                .or(Some(st.content.len() as u64)),
            _ => None,
        });

    AttachmentInfo {
        name,
        source: source.to_string(),
        size_bytes,
    }
}

fn walk_name_tree(
    doc: &Document,
    node_obj: &Object,
    depth: u16,
    max_depth: u16,
    guard: &mut CycleGuard<ObjectId>,
    out: &mut Vec<AttachmentInfo>,
) {
    if depth >= max_depth {
        return;
    }
    let Some(dict) = deref_dict(doc, node_obj) else {
        return;
    };
    let ref_id = match node_obj {
        Object::Reference(id) => {
            if guard.enter(*id).is_err() {
                return;
            }
            Some(*id)
        }
        _ => None,
    };

    if let Ok(Object::Array(names)) = dict.get(b"Names") {
        for pair in names.chunks_exact(2) {
            let fallback = match &pair[0] {
                Object::String(bytes, _) => decode_pdf_string(bytes),
                _ => "embedded-file".to_string(),
            };
            out.push(filespec_info(
                doc,
                &pair[1],
                &fallback,
                "Names/EmbeddedFiles",
            ));
        }
    }
    if let Ok(Object::Array(kids)) = dict.get(b"Kids") {
        for kid in kids {
            walk_name_tree(doc, kid, depth + 1, max_depth, guard, out);
        }
    }

    if let Some(id) = ref_id {
        guard.leave(&id);
    }
}

fn collect_attachments(doc: &Document, policy: &SafetyPolicy) -> Vec<AttachmentInfo> {
    let mut out = Vec::new();
    let Ok(catalog) = doc.catalog() else {
        return out;
    };

    if let Ok(names_obj) = catalog.get(b"Names")
        && let Some(names_dict) = deref_dict(doc, names_obj)
        && let Ok(ef_obj) = names_dict.get(b"EmbeddedFiles")
    {
        let mut guard = CycleGuard::new(policy.max_recursion_depth, "embedded_files");
        walk_name_tree(
            doc,
            ef_obj,
            0,
            policy.max_recursion_depth,
            &mut guard,
            &mut out,
        );
    }

    if let Ok(af_obj) = catalog.get(b"AF")
        && let Object::Array(items) = af_obj
    {
        for item in items {
            out.push(filespec_info(doc, item, "associated-file", "Catalog/AF"));
        }
    }

    for page_id in doc.page_iter().take(20) {
        let Ok(page_dict) = doc.get_dictionary(page_id) else {
            continue;
        };
        let Ok(Object::Array(annots)) = page_dict.get(b"Annots") else {
            continue;
        };
        for annot_ref in annots {
            let Some(annot) = deref_dict(doc, annot_ref) else {
                continue;
            };
            if annot
                .get(b"Subtype")
                .is_ok_and(|s| matches!(s, Object::Name(n) if n == b"FileAttachment"))
                && let Ok(fs) = annot.get(b"FS")
            {
                out.push(filespec_info(
                    doc,
                    fs,
                    "annotation-attachment",
                    "Annot/FileAttachment",
                ));
            }
        }
    }
    out
}

fn classify_sig_dict(sig_v: &Dictionary) -> Option<SignatureClass> {
    let sub = sig_v
        .get(b"SubFilter")
        .ok()
        .and_then(|o| match o {
            Object::Name(n) => Some(String::from_utf8_lossy(n).into_owned()),
            _ => None,
        })
        .unwrap_or_default();

    if sub == "ETSI.RFC3161" {
        Some(SignatureClass::DocTimestamp)
    } else if sub == "adbe.x509.rsa_sha1" {
        Some(SignatureClass::LegacyPkcs1 { subfilter: sub })
    } else if !sub.is_empty() {
        Some(SignatureClass::PadesCms { subfilter: sub })
    } else {
        None
    }
}

fn walk_sig_fields(
    doc: &Document,
    field_ref: &Object,
    guard: &mut CycleGuard<ObjectId>,
    out: &mut Vec<SignatureClass>,
) {
    let Some(dict) = deref_dict(doc, field_ref) else {
        return;
    };
    if let Object::Reference(oid) = field_ref
        && guard.enter(*oid).is_err()
    {
        return;
    }

    if dict
        .get(b"FT")
        .is_ok_and(|ft| matches!(ft, Object::Name(n) if n == b"Sig"))
        && let Ok(v_obj) = dict.get(b"V")
        && let Some(v_dict) = deref_dict(doc, v_obj)
        && let Some(cls) = classify_sig_dict(v_dict)
    {
        out.push(cls);
    }

    if let Ok(Object::Array(kids)) = dict.get(b"Kids") {
        for kid in kids {
            walk_sig_fields(doc, kid, guard, out);
        }
    }

    if let Object::Reference(oid) = field_ref {
        guard.leave(oid);
    }
}

fn collect_signatures(doc: &Document, policy: &SafetyPolicy) -> Vec<SignatureClass> {
    let mut out = Vec::new();
    let Ok(catalog) = doc.catalog() else {
        return out;
    };

    if let Ok(perms_obj) = catalog.get(b"Perms")
        && let Some(perms) = deref_dict(doc, perms_obj)
        && perms.has(b"UR3")
    {
        out.push(SignatureClass::UsageRightsUr3);
    }

    if let Ok(acro_obj) = catalog.get(b"AcroForm")
        && let Some(acro) = deref_dict(doc, acro_obj)
        && let Ok(Object::Array(fields)) = acro.get(b"Fields")
    {
        let mut guard = CycleGuard::new(policy.max_recursion_depth, "acroform_sigs");
        for f in fields {
            walk_sig_fields(doc, f, &mut guard, &mut out);
        }
    }
    out
}

fn inspect_loaded_doc(loaded: &LoadedStructDoc, policy: &SafetyPolicy) -> StructuralReport {
    let doc = &loaded.doc;
    let catalog = doc.catalog().ok();
    let is_tagged = catalog.is_some_and(|c| c.has(b"StructTreeRoot"));
    let acro = catalog
        .and_then(|c| c.get(b"AcroForm").ok())
        .and_then(|o| deref_dict(doc, o));
    let has_xfa = acro.is_some_and(|a| a.has(b"XFA"));
    let has_javascript = catalog
        .and_then(|c| c.get(b"Names").ok())
        .and_then(|o| deref_dict(doc, o))
        .is_some_and(|n| n.has(b"JavaScript"));

    StructuralReport {
        effective_version: loaded.effective_version.clone(),
        encryption: loaded.encryption.clone(),
        is_linearized: loaded.is_linearized,
        is_tagged,
        has_xfa,
        has_javascript,
        ocg_layers: parse_ocg_layers(doc),
        attachments: collect_attachments(doc, policy),
        signatures: collect_signatures(doc, policy),
    }
}

/// Inspect structural traits from pre-loaded PDF bytes (avoids redundant disk reads).
pub fn inspect_structure_bytes(
    raw: &[u8],
    label: &str,
    passwords: &[&str],
) -> ZunResult<StructuralReport> {
    let policy = SafetyPolicy::default();
    let loaded = load_document_tolerant_bytes(raw, label, passwords)?;
    Ok(inspect_loaded_doc(&loaded, &policy))
}

/// Inspect structural traits, encryption, OCG layers, recursive attachments, and signature classes.
pub fn inspect_structure(path: &Path, passwords: &[&str]) -> ZunResult<StructuralReport> {
    let policy = SafetyPolicy::default();
    let loaded = load_document_tolerant(path, passwords)?;
    Ok(inspect_loaded_doc(&loaded, &policy))
}
