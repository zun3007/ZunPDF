//! Structural inspection: recursive `/Kids` attachments, 4-class signatures, tags, XFA, and JS.

use std::path::Path;

use lopdf::{Dictionary, Document, Object, ObjectId};
use serde::{Deserialize, Serialize};
use zunpdf_core::{
    AttachmentInfo, CycleGuard, EncryptionInfo, OcgLayer, SafetyPolicy, SignatureClass, ZunResult,
};

use crate::attachments::{collect_attachments, deref_dict};
use crate::ocg::parse_ocg_layers;
use crate::repair::{LoadedStructDoc, load_document_tolerant, load_document_tolerant_bytes};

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
