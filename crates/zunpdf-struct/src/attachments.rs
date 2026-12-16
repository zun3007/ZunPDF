//! Embedded PDF attachment traversal & extraction (`/Names/EmbeddedFiles`, `/AF`, `/Annots`).
//!
//! Handles both `Object::Reference` and inline `Object::Dictionary`/`Object::Stream`
//! entries per `[[ZK-02]]`, including compressed XML e-invoice attachments.

use std::collections::HashSet;
use std::path::Path;

use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use serde::{Deserialize, Serialize};
use zunpdf_core::{AttachmentInfo, CycleGuard, SafetyPolicy, ZunError, ZunResult};

use crate::repair::{load_document_tolerant, load_document_tolerant_bytes};
use crate::strings::decode_pdf_string;

const MAX_ATTACHMENT_BYTES: usize = 128 * 1024 * 1024;
const MAX_ANNOTATION_PAGES: usize = 10_000;

/// Decoded embedded attachment payload extracted from a PDF.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtractedAttachment {
    pub name: String,
    pub mime_type: String,
    pub bytes: Vec<u8>,
}

pub(crate) fn deref_dict<'a>(doc: &'a Document, obj: &'a Object) -> Option<&'a Dictionary> {
    match obj {
        Object::Dictionary(d) => Some(d),
        Object::Reference(id) => doc.get_dictionary(*id).ok(),
        _ => None,
    }
}

fn deref_string(doc: &Document, obj: &Object) -> Option<String> {
    match obj {
        Object::String(bytes, _) => Some(decode_pdf_string(bytes)),
        Object::Reference(id) => match doc.get_object(*id).ok()? {
            Object::String(bytes, _) => Some(decode_pdf_string(bytes)),
            _ => None,
        },
        _ => None,
    }
}

fn deref_array<'a>(doc: &'a Document, obj: &'a Object) -> Option<&'a [Object]> {
    match obj {
        Object::Array(arr) => Some(arr.as_slice()),
        Object::Reference(id) => match doc.get_object(*id).ok()? {
            Object::Array(arr) => Some(arr.as_slice()),
            _ => None,
        },
        _ => None,
    }
}

fn deref_stream<'a>(doc: &'a Document, obj: &'a Object) -> Option<&'a Stream> {
    match obj {
        Object::Stream(st) => Some(st),
        Object::Reference(id) => match doc.get_object(*id).ok()? {
            Object::Stream(st) => Some(st),
            _ => None,
        },
        _ => None,
    }
}

fn resolve_ef_stream<'a>(doc: &'a Document, fs_dict: &'a Dictionary) -> Option<&'a Stream> {
    let ef = fs_dict.get(b"EF").ok()?;
    let ef_dict = deref_dict(doc, ef)?;
    ef_dict
        .get(b"UF")
        .ok()
        .and_then(|o| deref_stream(doc, o))
        .or_else(|| ef_dict.get(b"F").ok().and_then(|o| deref_stream(doc, o)))
}

pub(crate) fn filespec_info(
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
        .and_then(|o| deref_string(doc, o))
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| fallback_name.to_string());

    let size_bytes = resolve_ef_stream(doc, fs_dict).and_then(|st| {
        st.dict
            .get(b"Params")
            .ok()
            .and_then(|p| deref_dict(doc, p))
            .and_then(|pd| pd.get(b"Size").ok())
            .and_then(|s| s.as_i64().ok())
            .map(|v| v.max(0) as u64)
            .or(Some(st.content.len() as u64))
    });

    AttachmentInfo {
        name,
        source: source.to_string(),
        size_bytes,
    }
}

struct AttachmentRef<'a> {
    info: AttachmentInfo,
    filespec_obj: &'a Object,
}

fn push_attachment_if_new<'a>(
    doc: &'a Document,
    fs_obj: &'a Object,
    fallback_name: &str,
    source: &str,
    seen_ids: &mut HashSet<ObjectId>,
    out: &mut Vec<AttachmentRef<'a>>,
) {
    if let Object::Reference(id) = fs_obj
        && !seen_ids.insert(*id)
    {
        return;
    }
    out.push(AttachmentRef {
        info: filespec_info(doc, fs_obj, fallback_name, source),
        filespec_obj: fs_obj,
    });
}

fn walk_name_tree<'a>(
    doc: &'a Document,
    node_obj: &'a Object,
    depth: u16,
    max_depth: u16,
    guard: &mut CycleGuard<ObjectId>,
    seen_ids: &mut HashSet<ObjectId>,
    out: &mut Vec<AttachmentRef<'a>>,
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

    if let Ok(names_obj) = dict.get(b"Names")
        && let Some(names) = deref_array(doc, names_obj)
    {
        for pair in names.chunks_exact(2) {
            let fallback =
                deref_string(doc, &pair[0]).unwrap_or_else(|| "embedded-file".to_string());
            push_attachment_if_new(
                doc,
                &pair[1],
                &fallback,
                "Names/EmbeddedFiles",
                seen_ids,
                out,
            );
        }
    }
    if let Ok(kids_obj) = dict.get(b"Kids")
        && let Some(kids) = deref_array(doc, kids_obj)
    {
        for kid in kids {
            walk_name_tree(doc, kid, depth + 1, max_depth, guard, seen_ids, out);
        }
    }

    if let Some(id) = ref_id {
        guard.leave(&id);
    }
}

fn collect_attachment_refs<'a>(doc: &'a Document, policy: &SafetyPolicy) -> Vec<AttachmentRef<'a>> {
    let mut out = Vec::new();
    let mut seen_ids = HashSet::new();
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
            &mut seen_ids,
            &mut out,
        );
    }

    if let Ok(af_obj) = catalog.get(b"AF")
        && let Some(items) = deref_array(doc, af_obj)
    {
        for item in items {
            push_attachment_if_new(
                doc,
                item,
                "associated-file",
                "Catalog/AF",
                &mut seen_ids,
                &mut out,
            );
        }
    }

    for page_id in doc.page_iter().take(MAX_ANNOTATION_PAGES) {
        let Ok(page_dict) = doc.get_dictionary(page_id) else {
            continue;
        };
        let Ok(annots_obj) = page_dict.get(b"Annots") else {
            continue;
        };
        let Some(annots) = deref_array(doc, annots_obj) else {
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
                push_attachment_if_new(
                    doc,
                    fs,
                    "annotation-attachment",
                    "Annot/FileAttachment",
                    &mut seen_ids,
                    &mut out,
                );
            }
        }
    }
    out
}

pub(crate) fn collect_attachments(doc: &Document, policy: &SafetyPolicy) -> Vec<AttachmentInfo> {
    collect_attachment_refs(doc, policy)
        .into_iter()
        .map(|entry| entry.info)
        .collect()
}

fn decode_pdf_name_escapes(raw: &[u8]) -> String {
    let mut out = Vec::with_capacity(raw.len());
    let mut idx = 0;
    while idx < raw.len() {
        if raw[idx] == b'#' && idx + 2 < raw.len() {
            let hex = std::str::from_utf8(&raw[idx + 1..idx + 3]).ok();
            if let Some(byte) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(byte);
                idx += 3;
                continue;
            }
        }
        out.push(raw[idx]);
        idx += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn mime_from_extension(filename: &str) -> &'static str {
    let ext = Path::new(filename)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    match ext.as_deref() {
        Some("xml") => "application/xml",
        Some("pdf") => "application/pdf",
        Some("json") => "application/json",
        Some("txt" | "log") => "text/plain",
        Some("csv") => "text/csv",
        Some("html" | "htm") => "text/html",
        Some("xlsx") => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        Some("docx") => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("zip") => "application/zip",
        _ => "application/octet-stream",
    }
}

/// Guess MIME type from PDF `/Subtype` or filename extension.
#[must_use]
pub fn guess_attachment_mime(filename: &str, stream_subtype: Option<&[u8]>) -> String {
    if let Some(sub) = stream_subtype {
        let decoded = decode_pdf_name_escapes(sub);
        let trimmed = decoded.trim();
        if trimmed.contains('/') && !trimmed.eq_ignore_ascii_case("application/octet-stream") {
            return trimmed.to_string();
        }
    }
    mime_from_extension(filename).to_string()
}

fn materialize_attachment(
    doc: &Document,
    item: &AttachmentRef<'_>,
) -> ZunResult<ExtractedAttachment> {
    let fs_dict = deref_dict(doc, item.filespec_obj).ok_or_else(|| {
        ZunError::InvalidArgument(format!(
            "Tệp đính kèm '{}' thiếu từ điển FileSpec",
            item.info.name
        ))
    })?;
    let stream = resolve_ef_stream(doc, fs_dict).ok_or_else(|| {
        ZunError::InvalidArgument(format!(
            "Tệp đính kèm '{}' không chứa luồng dữ liệu /EF",
            item.info.name
        ))
    })?;

    if item
        .info
        .size_bytes
        .is_some_and(|s| s > MAX_ATTACHMENT_BYTES as u64)
        || stream.content.len() > MAX_ATTACHMENT_BYTES
    {
        return Err(ZunError::InvalidArgument(format!(
            "Tệp đính kèm '{}' vượt quá giới hạn 128 MB",
            item.info.name
        )));
    }

    let subtype = stream.dict.get(b"Subtype").ok().and_then(|o| match o {
        Object::Name(n) => Some(n.as_slice()),
        _ => None,
    });
    let mime_type = guess_attachment_mime(&item.info.name, subtype);
    let bytes = if stream.dict.has(b"Filter") {
        let decompressed = stream.decompressed_content().map_err(|e| {
            ZunError::InvalidArgument(format!(
                "Không giải nén được tệp đính kèm '{}': {e}",
                item.info.name
            ))
        })?;
        if decompressed.len() > MAX_ATTACHMENT_BYTES {
            return Err(ZunError::InvalidArgument(format!(
                "Tệp đính kèm '{}' sau giải nén vượt quá giới hạn 128 MB",
                item.info.name
            )));
        }
        decompressed
    } else {
        stream.content.clone()
    };

    Ok(ExtractedAttachment {
        name: item.info.name.clone(),
        mime_type,
        bytes,
    })
}

/// Extract an embedded attachment by 0-based index (matching `inspect_structure` order).
pub fn extract_attachment_by_index(
    raw: &[u8],
    label: &str,
    passwords: &[&str],
    index: usize,
) -> ZunResult<ExtractedAttachment> {
    let policy = SafetyPolicy::default();
    let loaded = load_document_tolerant_bytes(raw, label, passwords)?;
    let refs = collect_attachment_refs(&loaded.doc, &policy);
    let item = refs.get(index).ok_or_else(|| {
        ZunError::InvalidArgument(format!(
            "Không tìm thấy tệp đính kèm tại vị trí {index} (tổng số {})",
            refs.len()
        ))
    })?;
    materialize_attachment(&loaded.doc, item)
}

/// Extract an embedded attachment by exact name (case-insensitive fallback).
pub fn extract_attachment_by_name(
    raw: &[u8],
    label: &str,
    passwords: &[&str],
    name: &str,
) -> ZunResult<ExtractedAttachment> {
    let policy = SafetyPolicy::default();
    let loaded = load_document_tolerant_bytes(raw, label, passwords)?;
    let refs = collect_attachment_refs(&loaded.doc, &policy);
    let item = refs
        .iter()
        .find(|r| r.info.name == name)
        .or_else(|| refs.iter().find(|r| r.info.name.eq_ignore_ascii_case(name)))
        .ok_or_else(|| {
            ZunError::InvalidArgument(format!("Không tìm thấy tệp đính kèm '{name}'"))
        })?;
    materialize_attachment(&loaded.doc, item)
}

/// Extract all embedded attachments from pre-loaded PDF bytes.
pub fn extract_all_attachments(
    raw: &[u8],
    label: &str,
    passwords: &[&str],
) -> ZunResult<Vec<ExtractedAttachment>> {
    let policy = SafetyPolicy::default();
    let loaded = load_document_tolerant_bytes(raw, label, passwords)?;
    let refs = collect_attachment_refs(&loaded.doc, &policy);
    refs.iter()
        .map(|item| materialize_attachment(&loaded.doc, item))
        .collect()
}

/// Extract an embedded attachment by index or name from a PDF file on disk.
pub fn extract_attachment_from_file(
    path: &Path,
    passwords: &[&str],
    index: Option<usize>,
    name: Option<&str>,
) -> ZunResult<ExtractedAttachment> {
    let policy = SafetyPolicy::default();
    let loaded = load_document_tolerant(path, passwords)?;
    let refs = collect_attachment_refs(&loaded.doc, &policy);
    let item = match (index, name) {
        (Some(idx), _) => refs.get(idx).ok_or_else(|| {
            ZunError::InvalidArgument(format!(
                "Không tìm thấy tệp đính kèm tại vị trí {idx} (tổng số {})",
                refs.len()
            ))
        })?,
        (None, Some(target)) => refs
            .iter()
            .find(|r| r.info.name == target)
            .or_else(|| {
                refs.iter()
                    .find(|r| r.info.name.eq_ignore_ascii_case(target))
            })
            .ok_or_else(|| {
                ZunError::InvalidArgument(format!("Không tìm thấy tệp đính kèm '{target}'"))
            })?,
        (None, None) => {
            return Err(ZunError::InvalidArgument(
                "Cần chỉ định vị trí hoặc tên tệp đính kèm".to_string(),
            ));
        }
    };
    materialize_attachment(&loaded.doc, item)
}

#[cfg(test)]
mod tests {
    use lopdf::{Dictionary, Object, Stream, StringFormat, dictionary};

    use super::*;
    use crate::inspect::inspect_structure_bytes;

    fn build_pdf_with_attachments() -> Vec<u8> {
        let mut doc = Document::with_version("1.7");
        let pages_id = doc.new_object_id();
        let first_page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
        });
        doc.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => vec![first_page_id.into()],
                "Count" => 1,
            }),
        );

        let xml_invoice = b"<?xml version=\"1.0\" encoding=\"UTF-8\"?><HDon><TTChung><SHDon>0001234</SHDon></TTChung></HDon>";
        // Attachment 1: Indirect Reference stream (Flate compressed)
        let mut s1 = Stream::new(
            dictionary! {
                "Type" => "EmbeddedFile",
                "Subtype" => "application#2Fxml",
            },
            xml_invoice.to_vec(),
        );
        let _ = s1.compress();
        let s1_id = doc.add_object(Object::Stream(s1));
        let fs1_id = doc.add_object(dictionary! {
            "Type" => "Filespec",
            "F" => Object::String(b"hoa-don-gtgt.xml".to_vec(), StringFormat::Literal),
            "UF" => Object::String(b"hoa-don-gtgt.xml".to_vec(), StringFormat::Literal),
            "EF" => dictionary! { "F" => s1_id },
        });

        // Attachment 2: Inline Object::Dictionary for Filespec & /EF (ZK-02 edge case!)
        let inline_payload = b"Ghi chu dinh kem noi tiep";
        let inline_stream = Stream::new(
            dictionary! { "Type" => "EmbeddedFile" },
            inline_payload.to_vec(),
        );
        let s2_id = doc.add_object(Object::Stream(inline_stream));
        let mut inline_ef = Dictionary::new();
        inline_ef.set("F", s2_id);
        let mut inline_fs = Dictionary::new();
        inline_fs.set("Type", "Filespec");
        inline_fs.set(
            "UF",
            Object::String(b"phu-luc.txt".to_vec(), StringFormat::Literal),
        );
        inline_fs.set("EF", Object::Dictionary(inline_ef));

        let ef_tree_id = doc.add_object(dictionary! {
            "Names" => vec![
                Object::String(b"hoa-don-gtgt.xml".to_vec(), StringFormat::Literal),
                fs1_id.into(),
                Object::String(b"phu-luc.txt".to_vec(), StringFormat::Literal),
                Object::Dictionary(inline_fs),
            ]
        });
        let names_id = doc.add_object(dictionary! { "EmbeddedFiles" => ef_tree_id });
        let cat_id = doc.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
            "Names" => names_id,
        });
        doc.trailer.set("Root", cat_id);

        let mut out = Vec::new();
        doc.save_to(&mut out).expect("save pdf");
        out
    }

    #[test]
    fn extracts_xml_einvoice_and_inline_embedded_files() {
        let pdf = build_pdf_with_attachments();
        let report = inspect_structure_bytes(&pdf, "test.pdf", &[]).expect("inspect");
        assert_eq!(report.attachments.len(), 2);
        assert_eq!(report.attachments[0].name, "hoa-don-gtgt.xml");
        assert_eq!(report.attachments[1].name, "phu-luc.txt");
        assert!(report.attachments[1].size_bytes.is_some());

        let by_idx = extract_attachment_by_index(&pdf, "test.pdf", &[], 0).expect("extract idx 0");
        assert_eq!(by_idx.name, "hoa-don-gtgt.xml");
        assert_eq!(by_idx.mime_type, "application/xml");
        assert!(
            String::from_utf8_lossy(&by_idx.bytes).contains("<SHDon>0001234</SHDon>"),
            "decompressed xml invoice mismatch"
        );

        let by_name = extract_attachment_by_name(&pdf, "test.pdf", &[], "phu-luc.txt")
            .expect("extract inline");
        assert_eq!(by_name.mime_type, "text/plain");
        assert_eq!(by_name.bytes, b"Ghi chu dinh kem noi tiep");
    }
}
