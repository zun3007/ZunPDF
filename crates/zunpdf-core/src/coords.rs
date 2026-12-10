//! Canonical PDF coordinate geometry (`MediaBox`, `CropBox`, `Rotate`, `UserUnit`, DPI).

use serde::{Deserialize, Serialize};

/// Axis-aligned rectangle in PDF user-space points (`72 pt = 1 inch`, +Y upwards).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PdfRect {
    pub left: f32,
    pub bottom: f32,
    pub right: f32,
    pub top: f32,
}

impl PdfRect {
    /// Construct a normalized rectangle (swapping inverted bounds if needed).
    #[must_use]
    pub fn new(x0: f32, y0: f32, x1: f32, y1: f32) -> Self {
        Self {
            left: x0.min(x1),
            bottom: y0.min(y1),
            right: x0.max(x1),
            top: y0.max(y1),
        }
    }

    /// Rectangle width in points (`>= 0.0`).
    #[must_use]
    pub fn width(self) -> f32 {
        (self.right - self.left).max(0.0)
    }

    /// Rectangle height in points (`>= 0.0`).
    #[must_use]
    pub fn height(self) -> f32 {
        (self.top - self.bottom).max(0.0)
    }

    /// Rectangle area in square points.
    #[must_use]
    pub fn area(self) -> f32 {
        self.width() * self.height()
    }

    /// Intersection of two PDF rectangles, or `None` if disjoint/empty.
    #[must_use]
    pub fn intersect(self, other: Self) -> Option<Self> {
        let left = self.left.max(other.left);
        let bottom = self.bottom.max(other.bottom);
        let right = self.right.min(other.right);
        let top = self.top.min(other.top);
        if right > left && top > bottom {
            Some(Self {
                left,
                bottom,
                right,
                top,
            })
        } else {
            None
        }
    }
}

/// 2D point in either PDF user space or raster pixel space.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point2D {
    pub x: f32,
    pub y: f32,
}

/// Pixel-space axis-aligned rectangle (+Y downwards from top-left).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PxRect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

/// Clockwise page rotation in 90-degree increments per ISO 32000 `/Rotate`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum PageRotation {
    #[default]
    Deg0 = 0,
    Deg90 = 90,
    Deg180 = 180,
    Deg270 = 270,
}

impl PageRotation {
    /// Normalize any integer degree value to the nearest valid PDF clockwise quadrant.
    #[must_use]
    pub const fn from_degrees(deg: i32) -> Self {
        match deg.rem_euclid(360) {
            90 => Self::Deg90,
            180 => Self::Deg180,
            270 => Self::Deg270,
            _ => Self::Deg0,
        }
    }

    /// Return clockwise degrees as `0 | 90 | 180 | 270`.
    #[must_use]
    pub const fn as_degrees(self) -> i32 {
        self as i32
    }

    /// Combine two rotations clockwise modulo 360.
    #[must_use]
    pub const fn add(self, other: Self) -> Self {
        Self::from_degrees(self.as_degrees() + other.as_degrees())
    }
}

/// Unified coordinate transform shared by tile rendering, text selection, redaction, and portals.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PageTransform {
    pub media_box: PdfRect,
    pub crop_box: PdfRect,
    pub rotation: PageRotation,
    pub user_unit: f32,
    pub dpi: f32,
}

impl PageTransform {
    /// Construct a transform, clamping degenerate `user_unit` and `dpi` to safe positives.
    #[must_use]
    pub fn new(
        media_box: PdfRect,
        crop_box: PdfRect,
        rotation: PageRotation,
        user_unit: f32,
        dpi: f32,
    ) -> Self {
        Self {
            media_box,
            crop_box,
            rotation,
            user_unit: if user_unit.is_finite() && user_unit > 0.0 {
                user_unit
            } else {
                1.0
            },
            dpi: if dpi.is_finite() && dpi > 0.0 {
                dpi
            } else {
                72.0
            },
        }
    }

    /// Effective visible PDF box (`MediaBox ∩ CropBox`, falling back to `media_box`).
    #[must_use]
    pub fn visible_box(self) -> PdfRect {
        self.media_box
            .intersect(self.crop_box)
            .unwrap_or(self.media_box)
    }

    /// Pixels-per-PDF-point scale factor (`user_unit * dpi / 72.0`).
    #[must_use]
    pub fn scale(self) -> f32 {
        (self.user_unit * self.dpi) / 72.0
    }

    /// Rendered raster dimensions `(width_px, height_px)` accounting for page rotation.
    #[must_use]
    pub fn viewport_size_px(self) -> (u32, u32) {
        let vb = self.visible_box();
        let s = self.scale();
        let raw_w = (vb.width() * s).round().max(1.0) as u32;
        let raw_h = (vb.height() * s).round().max(1.0) as u32;
        match self.rotation {
            PageRotation::Deg0 | PageRotation::Deg180 => (raw_w, raw_h),
            PageRotation::Deg90 | PageRotation::Deg270 => (raw_h, raw_w),
        }
    }

    /// Convert a PDF user-space point into raster pixel coordinates.
    #[must_use]
    pub fn pdf_point_to_px(self, pt: Point2D) -> Point2D {
        let vb = self.visible_box();
        let s = self.scale();
        match self.rotation {
            PageRotation::Deg0 => Point2D {
                x: (pt.x - vb.left) * s,
                y: (vb.top - pt.y) * s,
            },
            PageRotation::Deg90 => Point2D {
                x: (pt.y - vb.bottom) * s,
                y: (pt.x - vb.left) * s,
            },
            PageRotation::Deg180 => Point2D {
                x: (vb.right - pt.x) * s,
                y: (pt.y - vb.bottom) * s,
            },
            PageRotation::Deg270 => Point2D {
                x: (vb.top - pt.y) * s,
                y: (vb.right - pt.x) * s,
            },
        }
    }

    /// Convert raster pixel coordinates back into PDF user-space points.
    #[must_use]
    pub fn px_to_pdf_point(self, px: Point2D) -> Point2D {
        let vb = self.visible_box();
        let inv_s = 1.0 / self.scale();
        match self.rotation {
            PageRotation::Deg0 => Point2D {
                x: vb.left + px.x * inv_s,
                y: vb.top - px.y * inv_s,
            },
            PageRotation::Deg90 => Point2D {
                x: vb.left + px.y * inv_s,
                y: vb.bottom + px.x * inv_s,
            },
            PageRotation::Deg180 => Point2D {
                x: vb.right - px.x * inv_s,
                y: vb.bottom + px.y * inv_s,
            },
            PageRotation::Deg270 => Point2D {
                x: vb.right - px.y * inv_s,
                y: vb.top - px.x * inv_s,
            },
        }
    }

    /// Convert a PDF rectangle into raster pixel space.
    #[must_use]
    pub fn pdf_rect_to_px(self, rect: PdfRect) -> PxRect {
        let p0 = self.pdf_point_to_px(Point2D {
            x: rect.left,
            y: rect.bottom,
        });
        let p1 = self.pdf_point_to_px(Point2D {
            x: rect.right,
            y: rect.top,
        });
        PxRect {
            left: p0.x.min(p1.x),
            top: p0.y.min(p1.y),
            right: p0.x.max(p1.x),
            bottom: p0.y.max(p1.y),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transform_round_trip_all_rotations_and_nonzero_origins() {
        let media = PdfRect::new(12.0, 12.0, 612.0, 732.0);
        let crop = PdfRect::new(132.0, 108.0, 516.0, 612.0);
        let sample_pt = Point2D {
            x: 245.5,
            y: 410.25,
        };

        for rot in [
            PageRotation::Deg0,
            PageRotation::Deg90,
            PageRotation::Deg180,
            PageRotation::Deg270,
        ] {
            let tx = PageTransform::new(media, crop, rot, 2.0, 144.0);
            let px = tx.pdf_point_to_px(sample_pt);
            let back = tx.px_to_pdf_point(px);
            assert!((back.x - sample_pt.x).abs() < 1e-3, "rot={rot:?}");
            assert!((back.y - sample_pt.y).abs() < 1e-3, "rot={rot:?}");
        }
    }

    #[test]
    fn viewport_dimensions_swap_on_quarter_rotations() {
        let media = PdfRect::new(0.0, 0.0, 100.0, 200.0);
        let t0 = PageTransform::new(media, media, PageRotation::Deg0, 1.0, 72.0);
        let t90 = PageTransform::new(media, media, PageRotation::Deg90, 1.0, 72.0);
        assert_eq!(t0.viewport_size_px(), (100, 200));
        assert_eq!(t90.viewport_size_px(), (200, 100));
    }

    #[test]
    fn non_finite_or_non_positive_user_unit_and_dpi_fall_back() {
        let media = PdfRect::new(0.0, 0.0, 100.0, 200.0);
        for (bad_unit, bad_dpi) in [
            (f32::NAN, f32::NAN),
            (f32::INFINITY, f32::NEG_INFINITY),
            (0.0, -72.0),
            (-1.5, 0.0),
        ] {
            let tx = PageTransform::new(media, media, PageRotation::Deg0, bad_unit, bad_dpi);
            assert!((tx.user_unit - 1.0).abs() < f32::EPSILON);
            assert!((tx.dpi - 72.0).abs() < f32::EPSILON);
        }
    }
}
