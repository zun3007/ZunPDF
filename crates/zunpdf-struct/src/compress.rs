//! Pure-Rust structural PDF compression, stream deduplication, PNG-Up Indexed Flate
//! assembly, and compact PDF 1.5+ serialization.

use std::collections::HashMap;
use std::io::Write;

use flate2::Compression;
use flate2::write::ZlibEncoder;
use lopdf::{Dictionary, Document, Object, ObjectId, SaveOptions, Stream, dictionary};
use sha2::{Digest, Sha256};
use zunpdf_core::{ZunError, ZunResult};

/// Summary of pure-Rust structural optimization passes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StructuralCompressStats {
    pub duplicate_streams_removed: u32,
}

/// Encoded raster payload representing one flattened CAD/scan page.
#[derive(Debug, Clone)]
pub enum EncodedPageImage {
    IndexedFlate {
        width: u32,
        height: u32,
        palette_rgb: Vec<u8>,
        flate_png_up: Vec<u8>,
    },
    Jpeg {
        width: u32,
        height: u32,
        jpeg_bytes: Vec<u8>,
    },
}

/// Page geometry paired with an encoded image stream for [`build_raster_pdf`].
#[derive(Debug, Clone)]
pub struct RasterPagePayload {
    pub width_pt: f32,
    pub height_pt: f32,
    pub image: EncodedPageImage,
}

/// Apply PNG Up predictor (`filter = 2`) per scanline to 8-bit palette indices and Flate-compress.
pub fn encode_png_up_flate(indices: &[u8], width: usize, height: usize) -> ZunResult<Vec<u8>> {
    if width == 0 || height == 0 || indices.len() != width.saturating_mul(height) {
        return Err(ZunError::InvalidArgument(format!(
            "Invalid indexed raster dimensions {width}x{height} len={}",
            indices.len()
        )));
    }
    let row_stride = width + 1;
    let mut predicted = Vec::with_capacity(row_stride * height);
    let zero_row = vec![0u8; width];
    let mut prev: &[u8] = &zero_row;

    for y in 0..height {
        let start = y * width;
        let row = &indices[start..start + width];
        predicted.push(2u8); // PNG Up filter byte
        for x in 0..width {
            predicted.push(row[x].wrapping_sub(prev[x]));
        }
        prev = row;
    }

    zlib_compress_best(&predicted)
}

pub(crate) fn zlib_compress_best(raw: &[u8]) -> ZunResult<Vec<u8>> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::best());
    encoder.write_all(raw)?;
    encoder.finish().map_err(ZunError::Io)
}

fn pdf_i64(n: usize) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

/// Construct a compact PDF 1.5 document from encoded page images.
pub fn build_raster_pdf(pages: &[RasterPagePayload]) -> ZunResult<Vec<u8>> {
    if pages.is_empty() {
        return Err(ZunError::InvalidArgument(
            "Cannot build raster PDF with zero pages".to_string(),
        ));
    }
    let mut doc = Document::with_version("1.5");
    let pages_root_id = doc.new_object_id();
    let mut kid_refs = Vec::with_capacity(pages.len());

    for payload in pages {
        let img_id = add_encoded_image_object(&mut doc, &payload.image)?;
        let content_raw = format!(
            "q {:.4} 0 0 {:.4} 0 0 cm /Im0 Do Q",
            payload.width_pt, payload.height_pt
        );
        let content_bytes = zlib_compress_best(content_raw.as_bytes())?;
        let content_id = doc.add_object(Object::Stream(Stream::new(
            dictionary! {
                "Filter" => "FlateDecode",
                "Length" => pdf_i64(content_bytes.len()),
            },
            content_bytes,
        )));

        let resources = dictionary! {
            "XObject" => dictionary! { "Im0" => img_id },
            "ProcSet" => vec![Object::Name(b"PDF".to_vec()), Object::Name(b"ImageC".to_vec())],
        };
        let page_dict = dictionary! {
            "Type" => "Page",
            "Parent" => pages_root_id,
            "MediaBox" => vec![
                Object::Integer(0),
                Object::Integer(0),
                Object::Real(f64::from(payload.width_pt)),
                Object::Real(f64::from(payload.height_pt)),
            ],
            "Resources" => resources,
            "Contents" => content_id,
        };
        let page_id = doc.add_object(Object::Dictionary(page_dict));
        kid_refs.push(Object::Reference(page_id));
    }

    let pages_dict = dictionary! {
        "Type" => "Pages",
        "Count" => pdf_i64(pages.len()),
        "Kids" => kid_refs,
    };
    doc.objects
        .insert(pages_root_id, Object::Dictionary(pages_dict));
    let catalog_id = doc.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_root_id,
    });
    doc.trailer.set("Root", catalog_id);
    save_compact_pdf(&mut doc)
}

fn add_encoded_image_object(doc: &mut Document, image: &EncodedPageImage) -> ZunResult<ObjectId> {
    match image {
        EncodedPageImage::IndexedFlate {
            width,
            height,
            palette_rgb,
            flate_png_up,
        } => {
            if palette_rgb.is_empty() || palette_rgb.len() % 3 != 0 {
                return Err(ZunError::InvalidArgument(
                    "Indexed palette RGB length must be non-empty multiple of 3".to_string(),
                ));
            }
            let hival = pdf_i64((palette_rgb.len() / 3).saturating_sub(1));
            let dict = dictionary! {
                "Type" => "XObject",
                "Subtype" => "Image",
                "Width" => i64::from(*width),
                "Height" => i64::from(*height),
                "ColorSpace" => vec![
                    Object::Name(b"Indexed".to_vec()),
                    Object::Name(b"DeviceRGB".to_vec()),
                    Object::Integer(hival),
                    Object::String(palette_rgb.clone(), lopdf::StringFormat::Hexadecimal),
                ],
                "BitsPerComponent" => 8_i64,
                "Interpolate" => true,
                "Filter" => "FlateDecode",
                "DecodeParms" => dictionary! {
                    "Predictor" => 12_i64,
                    "Colors" => 1_i64,
                    "BitsPerComponent" => 8_i64,
                    "Columns" => i64::from(*width),
                },
                "Length" => pdf_i64(flate_png_up.len()),
            };
            Ok(doc.add_object(Object::Stream(Stream::new(dict, flate_png_up.clone()))))
        }
        EncodedPageImage::Jpeg {
            width,
            height,
            jpeg_bytes,
        } => {
            let dict = dictionary! {
                "Type" => "XObject",
                "Subtype" => "Image",
                "Width" => i64::from(*width),
                "Height" => i64::from(*height),
                "ColorSpace" => "DeviceRGB",
                "BitsPerComponent" => 8_i64,
                "Filter" => "DCTDecode",
                "Length" => pdf_i64(jpeg_bytes.len()),
            };
            Ok(doc.add_object(Object::Stream(Stream::new(dict, jpeg_bytes.clone()))))
        }
    }
}

/// Deduplicate identical streams, recompress Flate/raw streams, optionally strip metadata, and prune.
pub fn compress_structural_doc(
    doc: &mut Document,
    strip_metadata: bool,
) -> ZunResult<StructuralCompressStats> {
    if strip_metadata {
        strip_doc_metadata(doc);
    }

    let remap = collect_duplicate_stream_map(doc);
    let duplicate_streams_removed = remap.len() as u32;
    if !remap.is_empty() {
        rewrite_doc_references(doc, &remap);
    }

    recompress_flate_streams(doc);
    doc.prune_objects();
    doc.renumber_objects();

    Ok(StructuralCompressStats {
        duplicate_streams_removed,
    })
}

fn strip_doc_metadata(doc: &mut Document) {
    doc.trailer.remove(b"Info");
    if let Ok(cat_id) = doc.trailer.get(b"Root").and_then(Object::as_reference)
        && let Ok(cat_dict) = doc.get_dictionary_mut(cat_id)
    {
        cat_dict.remove(b"Metadata");
        cat_dict.remove(b"PieceInfo");
    }
    let page_ids: Vec<ObjectId> = doc.get_pages().into_values().collect();
    for page_id in page_ids {
        if let Ok(page_dict) = doc.get_dictionary_mut(page_id) {
            page_dict.remove(b"Metadata");
            page_dict.remove(b"PieceInfo");
        }
    }
}

fn stream_dedup_key(stream: &Stream) -> Option<[u8; 32]> {
    if stream.content.len() < 256 || is_page_or_struct_stream(&stream.dict) {
        return None;
    }
    let mut keys: Vec<&[u8]> = stream
        .dict
        .iter()
        .map(|(k, _)| k.as_slice())
        .filter(|k| *k != b"Length")
        .collect();
    keys.sort_unstable();

    let mut hasher = Sha256::new();
    for key in keys {
        hasher.update(key);
        hasher.update(b"=");
        if let Ok(val) = stream.dict.get(key) {
            hasher.update(format!("{val:?}").as_bytes());
        }
        hasher.update(b";");
    }
    hasher.update(b"|");
    hasher.update(&stream.content);
    Some(hasher.finalize().into())
}

fn is_page_or_struct_stream(dict: &Dictionary) -> bool {
    dict.get(b"Type")
        .and_then(Object::as_name)
        .is_ok_and(|n| n == b"ObjStm" || n == b"XRef")
}

fn collect_duplicate_stream_map(doc: &Document) -> HashMap<ObjectId, ObjectId> {
    let mut seen: HashMap<[u8; 32], ObjectId> = HashMap::new();
    let mut remap: HashMap<ObjectId, ObjectId> = HashMap::new();
    let mut ids: Vec<ObjectId> = doc.objects.keys().copied().collect();
    ids.sort_unstable();

    for id in ids {
        if let Some(Object::Stream(stream)) = doc.objects.get(&id)
            && let Some(key) = stream_dedup_key(stream)
        {
            if let Some(&canonical) = seen.get(&key) {
                remap.insert(id, canonical);
            } else {
                seen.insert(key, id);
            }
        }
    }
    remap
}

fn rewrite_doc_references(doc: &mut Document, remap: &HashMap<ObjectId, ObjectId>) {
    rewrite_dict_refs(&mut doc.trailer, remap);
    for obj in doc.objects.values_mut() {
        rewrite_object_refs(obj, remap);
    }
}

fn rewrite_object_refs(obj: &mut Object, remap: &HashMap<ObjectId, ObjectId>) {
    match obj {
        Object::Reference(id) => {
            if let Some(&target) = remap.get(id) {
                *id = target;
            }
        }
        Object::Array(items) => {
            for item in items {
                rewrite_object_refs(item, remap);
            }
        }
        Object::Dictionary(dict) => rewrite_dict_refs(dict, remap),
        Object::Stream(stream) => rewrite_dict_refs(&mut stream.dict, remap),
        _ => {}
    }
}

fn rewrite_dict_refs(dict: &mut Dictionary, remap: &HashMap<ObjectId, ObjectId>) {
    for (_, value) in dict.iter_mut() {
        rewrite_object_refs(value, remap);
    }
}

fn recompress_flate_streams(doc: &mut Document) {
    for obj in doc.objects.values_mut() {
        let Object::Stream(stream) = obj else {
            continue;
        };
        if is_page_or_struct_stream(&stream.dict) || stream.dict.has(b"DecodeParms") {
            continue;
        }
        let has_no_filter = !stream.dict.has(b"Filter");
        let is_plain_flate = stream
            .dict
            .get(b"Filter")
            .and_then(Object::as_name)
            .is_ok_and(|f| f == b"FlateDecode");
        if !(has_no_filter || is_plain_flate) {
            continue;
        }
        let Ok(raw) = stream.decompressed_content() else {
            continue;
        };
        if let Ok(best) = zlib_compress_best(&raw)
            && best.len() + 12 < stream.content.len()
        {
            stream.content = best;
            stream.dict.set("Filter", "FlateDecode");
            stream.dict.set("Length", pdf_i64(stream.content.len()));
        }
    }
}

fn ensure_pdf_min_version(doc: &mut Document, min_minor: u32) {
    let mut parts = doc.version.split('.');
    let major = parts
        .next()
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(1);
    let minor = parts
        .next()
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(4);
    if major == 1 && minor < min_minor {
        doc.version = format!("1.{min_minor}");
    }
}

/// Save a `lopdf::Document` using object streams and xref streams (PDF 1.5+).
pub fn save_compact_pdf(doc: &mut Document) -> ZunResult<Vec<u8>> {
    ensure_pdf_min_version(doc, 5);
    let mut out = Vec::new();
    let opts = SaveOptions::builder()
        .use_object_streams(true)
        .use_xref_streams(true)
        .compression_level(9)
        .build();
    if doc.save_with_options(&mut out, opts).is_ok() && out.starts_with(b"%PDF-") {
        return Ok(out);
    }
    out.clear();
    doc.save_to(&mut out)
        .map_err(|err| ZunError::Structural(format!("Compact PDF save failed: {err}")))?;
    Ok(out)
}
