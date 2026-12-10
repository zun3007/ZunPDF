//! Local ONNX Runtime (`ort` dynamic loading) & CTC Vietnamese NFC text decoder.

use std::path::Path;
use std::sync::OnceLock;

use image::imageops::FilterType;
use image::{DynamicImage, RgbImage};
use ndarray::Array4;
use ort::environment::Environment;
use ort::session::Session;
use ort::value::Tensor;
use unicode_normalization::UnicodeNormalization as _;
use zunpdf_core::{OcrTextBlock, PdfRect, ZunError, ZunResult};

use crate::addon::{resolve_addons_root, resolve_ort_library_path};
use crate::preprocess::{TileWindow, map_oriented_px_to_media_pt};

static ORT_ENV_INIT: OnceLock<Result<Environment, String>> = OnceLock::new();

/// Initialize ONNX Runtime dynamically from the optional add-on directory (zero static binary bloat).
pub fn ensure_ort_initialized() -> ZunResult<&'static Environment> {
    let status = ORT_ENV_INIT.get_or_init(|| {
        let Some(lib_path) = resolve_ort_library_path() else {
            return Err(
                "Chưa cài gói OCR cục bộ (thiếu thư viện onnxruntime). Hãy cài gói OCR trong Cài đặt > Gói mở rộng."
                    .to_string(),
            );
        };
        let builder = ort::init_from(&lib_path)
            .map_err(|e| format!("Không nạp được ONNX Runtime ({}): {e}", lib_path.display()))?;
        builder
            .with_name("zunpdf-ocr")
            .build()
            .map_err(|e| format!("ONNX Runtime env build failed: {e}"))
    });

    match status {
        Ok(env) => Ok(env),
        Err(msg) => Err(ZunError::InvalidArgument(msg.clone())),
    }
}

/// Greedy CTC decoder converting raw class logits `[T, C]` into normalized Unicode `NFC` Vietnamese strings.
#[must_use]
pub fn ctc_greedy_decode(logits: &[f32], num_classes: usize, dict: &[String]) -> (String, f32) {
    if num_classes == 0 || logits.is_empty() {
        return (String::new(), 0.0);
    }
    let steps = logits.len() / num_classes;
    let mut prev_idx: Option<usize> = None;
    let mut text = String::new();
    let mut prob_sum = 0.0_f32;
    let mut char_count = 0_usize;

    for t in 0..steps {
        let row = &logits[t * num_classes..(t + 1) * num_classes];
        let (mut best_idx, mut best_val) = (0_usize, f32::NEG_INFINITY);
        for (c, &val) in row.iter().enumerate() {
            if val > best_val {
                best_val = val;
                best_idx = c;
            }
        }
        // Index 0 is CTC blank token in PaddleOCR / PP-OCRv5 dictionaries.
        if best_idx > 0
            && prev_idx != Some(best_idx)
            && let Some(sym) = dict.get(best_idx - 1)
        {
            text.push_str(sym);
            prob_sum += best_val.clamp(0.0, 1.0);
            char_count += 1;
        }
        prev_idx = Some(best_idx);
    }

    let nfc: String = text.trim().nfc().collect();
    let mean_conf = if char_count > 0 {
        prob_sum / char_count as f32
    } else {
        0.0
    };
    (nfc, mean_conf)
}

fn load_ctc_dict(dict_path: &Path) -> ZunResult<Vec<String>> {
    let raw = std::fs::read_to_string(dict_path)?;
    Ok(raw
        .lines()
        .map(|l| l.trim_end_matches(&['\r', '\n'][..]).to_string())
        .collect())
}

fn image_to_nchw_tensor(rgb: &RgbImage) -> ZunResult<Tensor<f32>> {
    let (w, h) = rgb.dimensions();
    let mut arr = Array4::<f32>::zeros((1, 3, h as usize, w as usize));
    for y in 0..h {
        for x in 0..w {
            let p = rgb.get_pixel(x, y).0;
            arr[[0, 0, y as usize, x as usize]] = (f32::from(p[0]) / 255.0 - 0.485) / 0.229;
            arr[[0, 1, y as usize, x as usize]] = (f32::from(p[1]) / 255.0 - 0.456) / 0.224;
            arr[[0, 2, y as usize, x as usize]] = (f32::from(p[2]) / 255.0 - 0.406) / 0.225;
        }
    }
    Tensor::from_array(arr)
        .map_err(|e| ZunError::InvalidArgument(format!("ONNX tensor alloc error: {e}")))
}

fn image_to_rec_nchw_tensor(rgb: &RgbImage) -> ZunResult<Tensor<f32>> {
    let (w, h) = rgb.dimensions();
    let mut arr = Array4::<f32>::zeros((1, 3, h as usize, w as usize));
    for y in 0..h {
        for x in 0..w {
            let p = rgb.get_pixel(x, y).0;
            arr[[0, 0, y as usize, x as usize]] = (f32::from(p[2]) / 255.0 - 0.5) / 0.5;
            arr[[0, 1, y as usize, x as usize]] = (f32::from(p[1]) / 255.0 - 0.5) / 0.5;
            arr[[0, 2, y as usize, x as usize]] = (f32::from(p[0]) / 255.0 - 0.5) / 0.5;
        }
    }
    Tensor::from_array(arr)
        .map_err(|e| ZunError::InvalidArgument(format!("ONNX rec tensor alloc error: {e}")))
}

fn extract_boxes_from_prob_map(
    prob: &[f32],
    w: usize,
    h: usize,
    threshold: f32,
) -> Vec<[usize; 4]> {
    let expected = w.saturating_mul(h);
    if expected == 0 || prob.len() < expected {
        return Vec::new();
    }
    let mut visited = vec![false; expected];
    let mut boxes = Vec::new();
    let mut stack = Vec::new();

    for y in 0..h {
        for x in 0..w {
            let idx = y * w + x;
            if visited[idx] || prob[idx] < threshold {
                continue;
            }
            visited[idx] = true;
            stack.push((x, y));
            let (mut min_x, mut min_y, mut max_x, mut max_y) = (x, y, x, y);
            while let Some((cx, cy)) = stack.pop() {
                min_x = min_x.min(cx);
                min_y = min_y.min(cy);
                max_x = max_x.max(cx);
                max_y = max_y.max(cy);
                for (nx, ny) in [
                    (cx.wrapping_sub(1), cy),
                    (cx + 1, cy),
                    (cx, cy.wrapping_sub(1)),
                    (cx, cy + 1),
                ] {
                    if nx < w && ny < h {
                        let nidx = ny * w + nx;
                        if !visited[nidx] && prob[nidx] >= threshold {
                            visited[nidx] = true;
                            stack.push((nx, ny));
                        }
                    }
                }
            }
            if max_x > min_x + 4 && max_y > min_y + 4 {
                boxes.push([min_x, min_y, max_x + 1, max_y + 1]);
            }
        }
    }
    boxes
}

/// Reusable ONNX Runtime sessions (`det.onnx`, `rec_vi.onnx`) and CTC dictionary loaded once per document.
pub struct OcrRuntimeSession {
    det_sess: Session,
    rec_sess: Session,
    dict: Vec<String>,
}

impl OcrRuntimeSession {
    /// Load `PP-OCRv5` ONNX detection/recognition models and dictionary from disk once.
    pub fn load() -> ZunResult<Self> {
        let ort_env = ensure_ort_initialized()?;
        let ocr_dir = resolve_addons_root().join("ocr");
        let det_path = ocr_dir.join("det.onnx");
        let rec_path = ocr_dir.join("rec_vi.onnx");
        let dict_path = ocr_dir.join("dict_vi.txt");
        if !det_path.is_file() || !rec_path.is_file() || !dict_path.is_file() {
            return Err(ZunError::InvalidArgument(
                "Thiếu mô hình OCR tiếng Việt (`det.onnx` / `rec_vi.onnx` / `dict_vi.txt`)"
                    .to_string(),
            ));
        }

        let dict = load_ctc_dict(&dict_path)?;
        let det_sess = Session::builder(ort_env)
            .and_then(|mut b| b.commit_from_file(&det_path))
            .map_err(|e| ZunError::InvalidArgument(format!("Det session error: {e}")))?;
        let rec_sess = Session::builder(ort_env)
            .and_then(|mut b| b.commit_from_file(&rec_path))
            .map_err(|e| ZunError::InvalidArgument(format!("Rec session error: {e}")))?;

        Ok(Self {
            det_sess,
            rec_sess,
            dict,
        })
    }

    /// Run inference across one sliding tile and project detections back into original `media_box`.
    pub fn infer_tile(
        &mut self,
        page_img: &DynamicImage,
        tile: TileWindow,
        rot_deg: u16,
        skew_deg: f32,
        media_box: PdfRect,
    ) -> ZunResult<Vec<OcrTextBlock>> {
        let crop = page_img.crop_imm(tile.x, tile.y, tile.width, tile.height);
        let det_w = (tile.width.div_ceil(32) * 32).min(960);
        let det_h = (tile.height.div_ceil(32) * 32).min(960);
        let det_rgb = crop
            .resize_exact(det_w, det_h, FilterType::Triangle)
            .to_rgb8();
        let det_in = image_to_nchw_tensor(&det_rgb)?;
        let det_out = self
            .det_sess
            .run(ort::inputs![det_in])
            .map_err(|e| ZunError::InvalidArgument(format!("Det inference error: {e}")))?;
        let (_, prob_slice) = det_out[0]
            .try_extract_tensor::<f32>()
            .map_err(|e| ZunError::InvalidArgument(format!("Det output extract error: {e}")))?;

        let raw_boxes =
            extract_boxes_from_prob_map(prob_slice, det_w as usize, det_h as usize, 0.30);
        let scale_x = tile.width as f32 / det_w as f32;
        let scale_y = tile.height as f32 / det_h as f32;
        let img_w = page_img.width().max(1) as f32;
        let img_h = page_img.height().max(1) as f32;

        let mut out_blocks = Vec::new();
        for b in raw_boxes {
            let px0 = tile.x + ((b[0] as f32 * scale_x) as u32);
            let py0 = tile.y + ((b[1] as f32 * scale_y) as u32);
            let px1 = (tile.x + ((b[2] as f32 * scale_x).ceil() as u32)).min(page_img.width());
            let py1 = (tile.y + ((b[3] as f32 * scale_y).ceil() as u32)).min(page_img.height());
            let cw = px1.saturating_sub(px0);
            let ch = py1.saturating_sub(py0);
            if cw < 6 || ch < 6 {
                continue;
            }
            let line_crop = page_img.crop_imm(px0, py0, cw, ch);
            let target_w = ((f32::from(cw as u16) * (48.0 / f32::from(ch as u16).max(1.0))) as u32)
                .clamp(32, 640);
            let rec_rgb = line_crop
                .resize_exact(target_w, 48, FilterType::Triangle)
                .to_rgb8();
            let rec_in = image_to_rec_nchw_tensor(&rec_rgb)?;
            let rec_out = self
                .rec_sess
                .run(ort::inputs![rec_in])
                .map_err(|e| ZunError::InvalidArgument(format!("Rec inference error: {e}")))?;
            let (shape, logits) = rec_out[0]
                .try_extract_tensor::<f32>()
                .map_err(|e| ZunError::InvalidArgument(format!("Rec output extract error: {e}")))?;
            let num_classes = shape.last().copied().unwrap_or(0).max(0) as usize;
            let (text, conf) = ctc_greedy_decode(logits, num_classes, &self.dict);
            if text.is_empty() {
                continue;
            }

            let bbox_pt = map_oriented_px_to_media_pt(
                [px0 as f32, py0 as f32, px1 as f32, py1 as f32],
                img_w,
                img_h,
                rot_deg,
                skew_deg,
                media_box,
            );
            out_blocks.push(OcrTextBlock {
                text,
                bbox_pt,
                confidence: conf,
            });
        }
        Ok(out_blocks)
    }
}

/// Run local `PP-OCRv5` ONNX text detection & recognition across one sliding window tile.
pub fn infer_tile_onnx(
    page_img: &DynamicImage,
    tile: TileWindow,
    page_width_pt: f32,
    page_height_pt: f32,
) -> ZunResult<Vec<OcrTextBlock>> {
    let mut sess = OcrRuntimeSession::load()?;
    sess.infer_tile(
        page_img,
        tile,
        0,
        0.0,
        PdfRect::new(0.0, 0.0, page_width_pt, page_height_pt),
    )
}
