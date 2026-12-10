//! Local ONNX Runtime (`ort` dynamic loading) & CTC Vietnamese NFC text decoder.

use std::path::Path;
use std::sync::OnceLock;

use image::imageops::FilterType;
use image::{DynamicImage, Rgb, RgbImage};
use ndarray::Array4;
use ort::environment::Environment;
use ort::session::Session;
use ort::value::Tensor;
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization as _;
use zunpdf_core::{OcrTextBlock, PdfRect, ZunError, ZunResult};

use crate::addon::{resolve_addons_root, resolve_ort_library_path};
use crate::preprocess::{TileWindow, map_oriented_px_to_media_pt};

static ORT_ENV_INIT: OnceLock<Result<Environment, String>> = OnceLock::new();

/// Runtime metadata describing recognition input height, max width, channel order, and logit format.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct OcrModelMeta {
    pub rec_height: u32,
    #[serde(default)]
    pub max_rec_width: Option<u32>,
    pub color_order: String,
    pub use_space_char: bool,
    pub log_probs: bool,
}

impl Default for OcrModelMeta {
    fn default() -> Self {
        Self {
            rec_height: 48,
            max_rec_width: None,
            color_order: "bgr".to_string(),
            use_space_char: true,
            log_probs: false,
        }
    }
}

impl OcrModelMeta {
    /// Effective maximum recognition width (`<= 1024 px` default keeps `AsterNet` frames `<= 256`).
    #[must_use]
    pub fn effective_max_rec_width(&self) -> u32 {
        self.max_rec_width.map_or(1024, |w| w.clamp(256, 4096))
    }
}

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

fn step_confidence(row: &[f32], best_val: f32, is_log_probs: bool) -> f32 {
    if is_log_probs && best_val <= 0.0 {
        return best_val.exp().clamp(0.0, 1.0);
    }
    let min_v = row.iter().copied().fold(f32::INFINITY, f32::min);
    let max_v = row.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    if (0.0..=1.005).contains(&min_v) && (0.0..=1.005).contains(&max_v) {
        return best_val.clamp(0.0, 1.0);
    }
    let sum_exp: f32 = row.iter().map(|&v| (v - best_val).exp()).sum();
    if sum_exp > 0.0 {
        (1.0 / sum_exp).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Greedy CTC decoder converting raw logits/log-probs `[T, C]` into normalized Unicode `NFC` Vietnamese strings.
#[must_use]
pub fn ctc_greedy_decode(logits: &[f32], num_classes: usize, dict: &[String]) -> (String, f32) {
    ctc_greedy_decode_with_options(logits, num_classes, dict, true, false)
}

/// Parameterized CTC decoder supporting explicit space class (`PaddleOCR` `use_space_char`) and `log_probs`.
#[must_use]
pub fn ctc_greedy_decode_with_options(
    logits: &[f32],
    num_classes: usize,
    dict: &[String],
    use_space_char: bool,
    is_log_probs: bool,
) -> (String, f32) {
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
        if best_idx > 0 && prev_idx != Some(best_idx) {
            let token = if let Some(sym) = dict.get(best_idx - 1) {
                Some(sym.as_str())
            } else if use_space_char && best_idx == dict.len() + 1 {
                Some(" ")
            } else {
                None
            };
            if let Some(sym) = token {
                text.push_str(sym);
                prob_sum += step_confidence(row, best_val, is_log_probs);
                char_count += 1;
            }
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

fn load_model_meta(ocr_dir: &Path, dict_len: usize) -> OcrModelMeta {
    let meta_path = ocr_dir.join("model_meta.json");
    if let Ok(raw) = std::fs::read_to_string(meta_path)
        && let Ok(parsed) = serde_json::from_str::<OcrModelMeta>(&raw)
    {
        return parsed;
    }
    if dict_len == 226 {
        return OcrModelMeta {
            rec_height: 32,
            max_rec_width: Some(1024),
            color_order: "rgb".to_string(),
            use_space_char: false,
            log_probs: true,
        };
    }
    OcrModelMeta::default()
}

/// Convert cropped tile RGB image to `det.onnx` NCHW BGR tensor normalized with `ImageNet` mean/std.
#[must_use]
pub fn image_to_det_nchw_tensor_array(rgb: &RgbImage) -> Array4<f32> {
    let (w, h) = rgb.dimensions();
    let mut arr = Array4::<f32>::zeros((1, 3, h as usize, w as usize));
    for y in 0..h {
        for x in 0..w {
            let p = rgb.get_pixel(x, y).0;
            // PaddleOCR PP-OCRv5 DBNet expects BGR channel order with ImageNet normalization.
            arr[[0, 0, y as usize, x as usize]] = (f32::from(p[2]) / 255.0 - 0.485) / 0.229;
            arr[[0, 1, y as usize, x as usize]] = (f32::from(p[1]) / 255.0 - 0.456) / 0.224;
            arr[[0, 2, y as usize, x as usize]] = (f32::from(p[0]) / 255.0 - 0.406) / 0.225;
        }
    }
    arr
}

fn image_to_det_nchw_tensor(rgb: &RgbImage) -> ZunResult<Tensor<f32>> {
    Tensor::from_array(image_to_det_nchw_tensor_array(rgb))
        .map_err(|e| ZunError::InvalidArgument(format!("ONNX tensor alloc error: {e}")))
}

fn image_to_rec_nchw_tensor(rgb: &RgbImage, bgr_order: bool) -> ZunResult<Tensor<f32>> {
    let (w, h) = rgb.dimensions();
    let mut arr = Array4::<f32>::zeros((1, 3, h as usize, w as usize));
    for y in 0..h {
        for x in 0..w {
            let p = rgb.get_pixel(x, y).0;
            let (c0, c1, c2) = if bgr_order {
                (p[2], p[1], p[0])
            } else {
                (p[0], p[1], p[2])
            };
            arr[[0, 0, y as usize, x as usize]] = (f32::from(c0) / 255.0 - 0.5) / 0.5;
            arr[[0, 1, y as usize, x as usize]] = (f32::from(c1) / 255.0 - 0.5) / 0.5;
            arr[[0, 2, y as usize, x as usize]] = (f32::from(c2) / 255.0 - 0.5) / 0.5;
        }
    }
    Tensor::from_array(arr)
        .map_err(|e| ZunError::InvalidArgument(format!("ONNX rec tensor alloc error: {e}")))
}

/// Compute aspect-preserving `det.onnx` input dimensions (multiples of 32 up to `limit_side_len`).
#[must_use]
pub fn compute_det_target_size(src_w: u32, src_h: u32, limit_side_len: u32) -> (u32, u32) {
    let max_dim = src_w.max(src_h).max(1) as f32;
    let ratio = if max_dim > limit_side_len as f32 {
        limit_side_len as f32 / max_dim
    } else {
        1.0
    };
    let rw = (((src_w as f32 * ratio) / 32.0).round() as u32 * 32).max(32);
    let rh = (((src_h as f32 * ratio) / 32.0).round() as u32 * 32).max(32);
    (rw, rh)
}

/// Apply `DBNet` unclip expansion on raw connected component box `(x0, y0, x1, y1)` in `[0..w, 0..h]`.
fn unclip_prob_box(
    min_x: usize,
    min_y: usize,
    max_x: usize,
    max_y: usize,
    w: usize,
    h: usize,
) -> [usize; 4] {
    let raw_w = (max_x - min_x + 1) as f32;
    let raw_h = (max_y - min_y + 1) as f32;
    let area = raw_w * raw_h;
    let perim = (2.0 * (raw_w + raw_h)).max(1.0);
    // Keep tighter vertical expansion on micro-lines to prevent merging adjacent footnote rows.
    let unclip_ratio = if raw_h <= 12.0 { 1.32 } else { 1.55 };
    let dist = (area * unclip_ratio / perim).max(1.0);
    let pad_x = dist.round().max(2.0) as usize;
    let pad_y = (dist * 0.85).max(raw_h * 0.25).round().max(2.0) as usize;
    [
        min_x.saturating_sub(pad_x),
        min_y.saturating_sub(pad_y),
        (max_x + 1 + pad_x).min(w),
        (max_y + 1 + pad_y).min(h),
    ]
}

/// Extract unclipped text line boxes from `DBNet` probability map using `thresh` + `box_thresh` mean score.
#[must_use]
pub fn extract_boxes_from_prob_map(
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
    let box_thresh = (threshold + 0.22).min(0.65);

    for y in 0..h {
        for x in 0..w {
            let idx = y * w + x;
            if visited[idx] || prob[idx] < threshold {
                continue;
            }
            visited[idx] = true;
            stack.push((x, y));
            let (mut min_x, mut min_y, mut max_x, mut max_y) = (x, y, x, y);
            let mut sum_p = 0.0_f32;
            let mut count_p = 0_usize;
            while let Some((cx, cy)) = stack.pop() {
                min_x = min_x.min(cx);
                min_y = min_y.min(cy);
                max_x = max_x.max(cx);
                max_y = max_y.max(cy);
                sum_p += prob[cy * w + cx];
                count_p += 1;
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
            let mean_p = if count_p > 0 {
                sum_p / count_p as f32
            } else {
                0.0
            };
            if max_x > min_x && max_y > min_y && mean_p >= box_thresh {
                boxes.push(unclip_prob_box(min_x, min_y, max_x, max_y, w, h));
            }
        }
    }
    boxes
}

/// Prepared horizontal line chunk bounded by the recognition model's maximum sequence width.
#[derive(Debug, Clone)]
pub struct RecLineChunk {
    pub image: RgbImage,
    pub clean_cut_before: bool,
}

fn auto_invert_if_dark_border(img: &mut RgbImage) {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return;
    }
    let (mut border_sum, mut border_cnt) = (0_u64, 0_u64);
    for x in 0..w {
        let p_top = img.get_pixel(x, 0).0;
        let p_bot = img.get_pixel(x, h - 1).0;
        border_sum += u64::from(p_top[0]) + u64::from(p_top[1]) + u64::from(p_top[2]);
        border_sum += u64::from(p_bot[0]) + u64::from(p_bot[1]) + u64::from(p_bot[2]);
        border_cnt += 6;
    }
    let border_luma = border_sum.checked_div(border_cnt).map_or(255, |v| v as u8);
    if border_luma < 110 {
        for px in img.pixels_mut() {
            px.0[0] = 255_u8.saturating_sub(px.0[0]);
            px.0[1] = 255_u8.saturating_sub(px.0[1]);
            px.0[2] = 255_u8.saturating_sub(px.0[2]);
        }
    }
}

fn pad_chunk_rgb(src: &RgbImage, x0: u32, x1: u32, max_rec_width: u32) -> RgbImage {
    let (src_w, h) = src.dimensions();
    let max_w = max_rec_width.max(32);
    let end_x = x1.min(src_w);
    let raw_w = end_x.saturating_sub(x0).min(max_w);
    let pad_w = raw_w.clamp(32, max_w);
    let mut padded = RgbImage::from_pixel(pad_w, h, Rgb([255, 255, 255]));
    for y in 0..h {
        for x in 0..raw_w {
            padded.put_pixel(x, y, *src.get_pixel(x0 + x, y));
        }
    }
    padded
}

fn find_best_word_gap_x(img: &RgbImage, win_lo: u32, win_hi: u32, ideal_x: u32) -> Option<u32> {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 || win_lo > win_hi {
        return None;
    }
    let lo = win_lo.min(w - 1);
    let hi = win_hi.max(lo).min(w - 1);
    let mut best: Option<(u32, u32, u8)> = None;
    for x in lo..=hi {
        let bx0 = x.saturating_sub(1);
        let bx1 = (x + 1).min(w - 1);
        let (mut sum, mut cnt) = (0_u64, 0_u64);
        for y in 0..h {
            for bx in bx0..=bx1 {
                let p = img.get_pixel(bx, y).0;
                sum += u64::from(p[0]) + u64::from(p[1]) + u64::from(p[2]);
                cnt += 3;
            }
        }
        let mean_luma = sum.checked_div(cnt).map_or(0, |v| v as u8);
        if mean_luma >= 235 {
            let dist = x.abs_diff(ideal_x);
            let better = match best {
                None => true,
                Some((b_dist, _, b_luma)) => {
                    dist < b_dist || (dist == b_dist && mean_luma > b_luma)
                }
            };
            if better {
                best = Some((dist, x, mean_luma));
            }
        }
    }
    best.map(|(_, x, _)| x)
}

/// Resize a cropped text line to `rec_height` and split into chunks guaranteed `<= max_rec_width`.
#[must_use]
pub fn prepare_rec_chunks(
    line_crop: &DynamicImage,
    rec_height: u32,
    max_rec_width: u32,
) -> Vec<RecLineChunk> {
    let max_w = max_rec_width.max(256);
    let cw = line_crop.width().max(1);
    let ch = line_crop.height().max(1);
    let scaled_w = (((cw as f32) * (rec_height as f32 / ch as f32)).ceil() as u32).clamp(8, 8192);
    let mut resized = line_crop
        .resize_exact(scaled_w, rec_height, FilterType::CatmullRom)
        .to_rgb8();
    // Auto-invert once across the full line so light-on-dark badges stay uniform across chunks.
    auto_invert_if_dark_border(&mut resized);

    if scaled_w <= max_w {
        return vec![RecLineChunk {
            image: pad_chunk_rgb(&resized, 0, scaled_w, max_w),
            clean_cut_before: false,
        }];
    }

    let chunk_target = max_w.clamp(128, 960);
    let overlap = (chunk_target / 15).clamp(32, 64);
    let mut chunks = Vec::new();
    let mut x0 = 0_u32;
    let mut next_clean = false;

    while x0 < scaled_w {
        let rem = scaled_w - x0;
        if rem <= max_w {
            chunks.push(RecLineChunk {
                image: pad_chunk_rgb(&resized, x0, scaled_w, max_w),
                clean_cut_before: next_clean,
            });
            break;
        }
        let rem_chunks = rem.div_ceil(chunk_target).max(2);
        let step = rem.div_ceil(rem_chunks).min(chunk_target);
        let ideal = (x0 + step).min(x0 + max_w);
        let win_lo = (x0 + step / 2).max(x0 + 64);
        let win_hi = (x0 + max_w).min(scaled_w.saturating_sub(1));

        if let Some(gap_x) = find_best_word_gap_x(&resized, win_lo, win_hi, ideal) {
            let x1 = gap_x.clamp(x0 + 32, (x0 + max_w).min(scaled_w));
            chunks.push(RecLineChunk {
                image: pad_chunk_rgb(&resized, x0, x1, max_w),
                clean_cut_before: next_clean,
            });
            x0 = x1;
            next_clean = true;
        } else {
            let x1 = (ideal + overlap / 2).min(x0 + max_w).min(scaled_w);
            chunks.push(RecLineChunk {
                image: pad_chunk_rgb(&resized, x0, x1, max_w),
                clean_cut_before: next_clean,
            });
            x0 = x1.saturating_sub(overlap).max(x0 + 32);
            next_clean = false;
        }
    }
    chunks
}

fn overlap_prefix_chars(prev: &str, next: &str) -> usize {
    let prev_chars: Vec<char> = prev.chars().collect();
    let next_chars: Vec<char> = next.chars().take(24).collect();
    let tail_start = prev_chars.len().saturating_sub(24);
    let tail = &prev_chars[tail_start..];
    let max_k = tail.len().min(next_chars.len());
    for k in (2..=max_k).rev() {
        if tail[tail.len() - k..] == next_chars[..k] {
            return k;
        }
    }
    0
}

/// Stitch decoded OCR chunks for a single line, respecting clean word cuts and overlapping joins.
#[must_use]
pub fn stitch_ocr_chunks(parts: &[(String, f32, bool)]) -> (String, f32) {
    let mut acc = String::new();
    let mut weighted_conf = 0.0_f32;
    let mut total_chars = 0_usize;

    for (raw_text, conf, clean_cut_before) in parts {
        let txt = raw_text.trim();
        if txt.is_empty() || *conf < 0.20 {
            continue;
        }
        let char_len = txt.chars().count();
        weighted_conf += conf * char_len as f32;
        total_chars += char_len;

        if acc.is_empty() {
            acc.push_str(txt);
            continue;
        }
        let skip_chars = if *clean_cut_before {
            0
        } else {
            overlap_prefix_chars(&acc, txt)
        };
        if skip_chars >= 2 {
            for ch in txt.chars().skip(skip_chars) {
                acc.push(ch);
            }
        } else {
            if !acc.ends_with(' ') && !txt.starts_with(' ') {
                acc.push(' ');
            }
            acc.push_str(txt);
        }
    }

    let nfc: String = acc.trim().nfc().collect();
    let mean_conf = if total_chars > 0 {
        weighted_conf / total_chars as f32
    } else {
        0.0
    };
    (nfc, mean_conf)
}

/// Reusable ONNX Runtime sessions (`det.onnx`, `rec_vi.onnx`), metadata, and CTC dictionary.
pub struct OcrRuntimeSession {
    det_sess: Session,
    rec_sess: Session,
    dict: Vec<String>,
    meta: OcrModelMeta,
}

impl OcrRuntimeSession {
    /// Load ONNX detection/recognition models, metadata, and CTC dictionary from disk once.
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
        let meta = load_model_meta(&ocr_dir, dict.len());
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
            meta,
        })
    }

    /// Recognize a single cropped line, chunking wide aspect ratios cleanly within model limits.
    pub fn recognize_line(&mut self, line_crop: &DynamicImage) -> ZunResult<(String, f32)> {
        let rec_height = self.meta.rec_height.clamp(24, 64);
        let max_rec_width = self.meta.effective_max_rec_width();
        let bgr_rec = self.meta.color_order.eq_ignore_ascii_case("bgr");
        let chunks = prepare_rec_chunks(line_crop, rec_height, max_rec_width);
        let mut decoded = Vec::with_capacity(chunks.len());

        for chunk in chunks {
            if chunk.image.width() > max_rec_width {
                return Err(ZunError::InvalidArgument(format!(
                    "OCR chunk width {} exceeds model limit {max_rec_width}",
                    chunk.image.width()
                )));
            }
            let rec_in = image_to_rec_nchw_tensor(&chunk.image, bgr_rec)?;
            let rec_out = self
                .rec_sess
                .run(ort::inputs![rec_in])
                .map_err(|e| ZunError::InvalidArgument(format!("Rec inference error: {e}")))?;
            let rec_tensor = rec_out.values().next().ok_or_else(|| {
                ZunError::InvalidArgument("Rec inference returned no outputs".into())
            })?;
            let (shape, logits) = rec_tensor
                .try_extract_tensor::<f32>()
                .map_err(|e| ZunError::InvalidArgument(format!("Rec output extract error: {e}")))?;
            let num_classes = shape.last().copied().unwrap_or(0).max(0) as usize;
            let (text, conf) = ctc_greedy_decode_with_options(
                logits,
                num_classes,
                &self.dict,
                self.meta.use_space_char,
                self.meta.log_probs,
            );
            decoded.push((text, conf, chunk.clean_cut_before));
        }

        Ok(stitch_ocr_chunks(&decoded))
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
        let (det_w, det_h) = compute_det_target_size(tile.width, tile.height, 1280);
        let det_rgb = if det_w == tile.width && det_h == tile.height {
            crop.to_rgb8()
        } else {
            crop.resize_exact(det_w, det_h, FilterType::CatmullRom)
                .to_rgb8()
        };
        let det_in = image_to_det_nchw_tensor(&det_rgb)?;
        let det_out = self
            .det_sess
            .run(ort::inputs![det_in])
            .map_err(|e| ZunError::InvalidArgument(format!("Det inference error: {e}")))?;
        let det_tensor = det_out
            .values()
            .next()
            .ok_or_else(|| ZunError::InvalidArgument("Det inference returned no outputs".into()))?;
        let (_, prob_slice) = det_tensor
            .try_extract_tensor::<f32>()
            .map_err(|e| ZunError::InvalidArgument(format!("Det output extract error: {e}")))?;
        let expected_len = (det_w as usize).saturating_mul(det_h as usize);
        if prob_slice.len() < expected_len {
            return Err(ZunError::InvalidArgument(format!(
                "Det output length {} smaller than expected {} ({det_w}x{det_h})",
                prob_slice.len(),
                expected_len
            )));
        }

        let raw_boxes =
            extract_boxes_from_prob_map(prob_slice, det_w as usize, det_h as usize, 0.25);
        drop(det_out);
        let scale_x = tile.width as f32 / det_w as f32;
        let scale_y = tile.height as f32 / det_h as f32;
        let img_w = page_img.width().max(1) as f32;
        let img_h = page_img.height().max(1) as f32;

        let mut out_blocks = Vec::new();
        for b in raw_boxes {
            let px0 = tile.x + ((b[0] as f32 * scale_x) as u32).saturating_sub(2);
            let py0 = tile.y + ((b[1] as f32 * scale_y) as u32).saturating_sub(2);
            let px1 = (tile.x + ((b[2] as f32 * scale_x).ceil() as u32) + 2).min(page_img.width());
            let py1 = (tile.y + ((b[3] as f32 * scale_y).ceil() as u32) + 2).min(page_img.height());
            let cw = px1.saturating_sub(px0);
            let ch = py1.saturating_sub(py0);
            if cw < 4 || ch < 4 {
                continue;
            }
            let line_crop = page_img.crop_imm(px0, py0, cw, ch);
            let (text, conf) = self.recognize_line(&line_crop)?;
            if text.is_empty() || conf < 0.30 {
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

/// Run local `ZunPDF` ONNX text detection & recognition across one sliding window tile.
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
