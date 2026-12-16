//! Palette quantization helpers for CAD indexed PNG-Up compression (`compress.rs`).

use std::collections::HashSet;

pub(crate) fn rgb_dist_sq(a: [u8; 3], b: [u8; 3]) -> u32 {
    let dr = i32::from(a[0]) - i32::from(b[0]);
    let dg = i32::from(a[1]) - i32::from(b[1]);
    let db = i32::from(a[2]) - i32::from(b[2]);
    (dr * dr + dg * dg + db * db) as u32
}

/// Fast exact-color fast path when unique RGB count `<= max_colors` (`<= 256`).
pub(crate) fn try_exact_palette(pixels: &[u8], max_colors: usize) -> Option<(Vec<u8>, Vec<u8>)> {
    let mut lut: HashSet<[u8; 3]> = HashSet::with_capacity(max_colors.min(256));
    let mut palette_entries: Vec<[u8; 3]> = Vec::new();
    for px in pixels.chunks_exact(4) {
        let rgb = [px[0], px[1], px[2]];
        if lut.insert(rgb) {
            if lut.len() > max_colors {
                return None;
            }
            palette_entries.push(rgb);
        }
    }
    if palette_entries.is_empty() {
        palette_entries.push([255, 255, 255]);
    }
    let mut palette_rgb = Vec::with_capacity(palette_entries.len() * 3);
    for c in &palette_entries {
        palette_rgb.extend_from_slice(c);
    }
    let mut color_map = std::collections::HashMap::with_capacity(palette_entries.len());
    for (idx, c) in palette_entries.iter().enumerate() {
        color_map.insert(*c, idx as u8);
    }
    let indices: Vec<u8> = pixels
        .chunks_exact(4)
        .map(|px| *color_map.get(&[px[0], px[1], px[2]]).unwrap_or(&0))
        .collect();
    Some((palette_rgb, indices))
}

pub(crate) fn collect_salient_cad_colors(pixels: &[u8]) -> Vec<[u8; 3]> {
    let mut best_red: Option<(i16, [u8; 3])> = None;
    let mut best_blue: Option<(i16, [u8; 3])> = None;
    let mut best_green: Option<(i16, [u8; 3])> = None;
    for px in pixels.chunks_exact(4) {
        let (r, g, b) = (i16::from(px[0]), i16::from(px[1]), i16::from(px[2]));
        let red_score = r - g.max(b);
        if r > 150 && red_score > 45 && best_red.is_none_or(|(s, _)| red_score > s) {
            best_red = Some((red_score, [px[0], px[1], px[2]]));
        }
        let blue_score = b - r.max(g);
        if b > 130 && blue_score > 30 && best_blue.is_none_or(|(s, _)| blue_score > s) {
            best_blue = Some((blue_score, [px[0], px[1], px[2]]));
        }
        let green_score = g - r.max(b);
        if g > 130 && green_score > 35 && best_green.is_none_or(|(s, _)| green_score > s) {
            best_green = Some((green_score, [px[0], px[1], px[2]]));
        }
    }
    let mut accents = vec![[255, 255, 255], [0, 0, 0]];
    for item in [best_red, best_blue, best_green].into_iter().flatten() {
        accents.push(item.1);
    }
    accents
}

pub(crate) fn deduplicate_palette(entries: &[[u8; 3]], limit: usize) -> Vec<[u8; 3]> {
    let mut out = Vec::with_capacity(limit);
    for &c in entries {
        if out.len() >= limit {
            break;
        }
        if !out.contains(&c) {
            out.push(c);
        }
    }
    if out.is_empty() {
        out.push([255, 255, 255]);
    }
    out
}

fn nearest_palette_index(rgb: [u8; 3], palette: &[[u8; 3]]) -> u8 {
    let mut best_idx = 0_usize;
    let mut best_dist = u32::MAX;
    for (idx, &entry) in palette.iter().enumerate() {
        let dist = rgb_dist_sq(rgb, entry);
        if dist < best_dist {
            best_dist = dist;
            best_idx = idx;
            if dist == 0 {
                break;
            }
        }
    }
    best_idx as u8
}

pub(crate) fn build_neutral_gray_ramp(levels: usize) -> (Vec<[u8; 3]>, [u8; 256]) {
    let count = levels.clamp(2, 128);
    let mut ramp = Vec::with_capacity(count);
    ramp.push([255, 255, 255]); // Index 0 locked pure white for CAD paper background
    ramp.push([0, 0, 0]);
    for i in 1..(count - 1) {
        let v = ((i * 255 + (count - 1) / 2) / (count - 1)) as u8;
        ramp.push([v, v, v]);
    }
    let mut gray_lut = [0u8; 256];
    for (luma, slot) in gray_lut.iter_mut().enumerate() {
        let mut best_idx = 0_usize;
        let mut best_diff = 256_i32;
        for (idx, &[v, _, _]) in ramp.iter().enumerate() {
            let diff = (i32::try_from(luma).unwrap_or(255) - i32::from(v)).abs();
            if diff < best_diff {
                best_diff = diff;
                best_idx = idx;
            }
        }
        *slot = best_idx as u8;
    }
    (ramp, gray_lut)
}

pub(crate) fn collect_chromatic_sample(pixels: &[u8], cap_pixels: usize) -> Vec<u8> {
    let mut sample = Vec::with_capacity(cap_pixels.min(16_384) * 4);
    let total_px = pixels.len() / 4;
    let stride = (total_px / (cap_pixels.max(1) * 4)).max(1);
    for px in pixels.chunks_exact(4).step_by(stride) {
        let max_c = px[0].max(px[1]).max(px[2]);
        let min_c = px[0].min(px[1]).min(px[2]);
        if max_c - min_c >= 18 {
            sample.extend_from_slice(px);
            if sample.len() >= cap_pixels * 4 {
                break;
            }
        }
    }
    sample
}

pub(crate) fn build_five_bit_lut(palette: &[[u8; 3]]) -> Vec<u8> {
    let mut lut = vec![0u8; 32 * 32 * 32];
    for r5 in 0..32_usize {
        for g5 in 0..32_usize {
            for b5 in 0..32_usize {
                let sample = [
                    ((r5 * 255 + 15) / 31) as u8,
                    ((g5 * 255 + 15) / 31) as u8,
                    ((b5 * 255 + 15) / 31) as u8,
                ];
                let slot = (r5 << 10) | (g5 << 5) | b5;
                lut[slot] = nearest_palette_index(sample, palette);
            }
        }
    }
    lut
}
