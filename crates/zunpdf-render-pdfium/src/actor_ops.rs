//! Phase 2 actor task definitions and execution handlers kept separate from core `actor.rs`.

use std::path::PathBuf;
use std::sync::mpsc;

use pdfium_render::prelude::Pdfium;
use zunpdf_core::{
    CompareReport, CompressOptions, CompressReport, PageNumberOptions, PageOpSpec,
    RedactionReceipt, RedactionRegion, RenderPriority, RgbaFrame, SafetyPolicy, StampPlacement,
    WatermarkOptions, ZunResult,
};

use crate::actor::{ActorTask, PdfiumActor};
use crate::compress::compress_pdf_safe;
use crate::office_ops::{
    CompareSide, apply_page_numbers, apply_stamp_image, apply_watermark, compare_documents,
    compare_documents_summary, compare_page_diff, images_to_pdf, organize_pages,
};
use crate::redact::apply_redactions;

pub(crate) type CompareReplyPayload = (CompareReport, Vec<(u32, RgbaFrame)>);

pub(crate) enum OfficeTask {
    Compress {
        input: PathBuf,
        password: Option<String>,
        options: CompressOptions,
        output: PathBuf,
        reply: mpsc::SyncSender<ZunResult<CompressReport>>,
    },
    Redact {
        input: PathBuf,
        password: Option<String>,
        regions: Vec<RedactionRegion>,
        output: PathBuf,
        reply: mpsc::SyncSender<ZunResult<RedactionReceipt>>,
    },
    Organize {
        input: PathBuf,
        password: Option<String>,
        ops: Vec<PageOpSpec>,
        output: PathBuf,
        reply: mpsc::SyncSender<ZunResult<u32>>,
    },
    ImagesToPdf {
        images: Vec<PathBuf>,
        output: PathBuf,
        reply: mpsc::SyncSender<ZunResult<u32>>,
    },
    ApplyStamp {
        input: PathBuf,
        password: Option<String>,
        stamp_bytes: Vec<u8>,
        placement: StampPlacement,
        output: PathBuf,
        reply: mpsc::SyncSender<ZunResult<()>>,
    },
    ApplyWatermark {
        input: PathBuf,
        password: Option<String>,
        options: WatermarkOptions,
        output: PathBuf,
        reply: mpsc::SyncSender<ZunResult<u32>>,
    },
    ApplyPageNumbers {
        input: PathBuf,
        password: Option<String>,
        options: PageNumberOptions,
        output: PathBuf,
        reply: mpsc::SyncSender<ZunResult<u32>>,
    },
    Compare {
        left_path: PathBuf,
        right_path: PathBuf,
        dpi: f32,
        reply: mpsc::SyncSender<ZunResult<CompareReplyPayload>>,
    },
    CompareSummary {
        left_path: PathBuf,
        left_password: Option<String>,
        right_path: PathBuf,
        right_password: Option<String>,
        dpi: f32,
        reply: mpsc::SyncSender<ZunResult<CompareReport>>,
    },
    ComparePageDiff {
        left_path: PathBuf,
        left_password: Option<String>,
        right_path: PathBuf,
        right_password: Option<String>,
        page_index: u32,
        dpi: f32,
        reply: mpsc::SyncSender<ZunResult<RgbaFrame>>,
    },
}

pub(crate) fn execute_office_task(pdfium: &Pdfium, policy: &SafetyPolicy, task: OfficeTask) {
    match task {
        OfficeTask::Compress {
            input,
            password,
            options,
            output,
            reply,
        } => {
            let _ = reply.send(compress_pdf_safe(
                pdfium,
                &input,
                password.as_deref(),
                &options,
                &output,
            ));
        }
        OfficeTask::Redact {
            input,
            password,
            regions,
            output,
            reply,
        } => {
            let _ = reply.send(apply_redactions(
                pdfium,
                &input,
                password.as_deref(),
                &regions,
                &output,
            ));
        }
        OfficeTask::Organize {
            input,
            password,
            ops,
            output,
            reply,
        } => {
            let _ = reply.send(organize_pages(
                pdfium,
                &input,
                password.as_deref(),
                &ops,
                &output,
            ));
        }
        OfficeTask::ImagesToPdf {
            images,
            output,
            reply,
        } => {
            let _ = reply.send(images_to_pdf(pdfium, &images, &output));
        }
        other => execute_stamp_and_compare_task(pdfium, policy, other),
    }
}

fn execute_stamp_and_compare_task(pdfium: &Pdfium, policy: &SafetyPolicy, task: OfficeTask) {
    match task {
        OfficeTask::ApplyStamp {
            input,
            password,
            stamp_bytes,
            placement,
            output,
            reply,
        } => {
            let _ = reply.send(apply_stamp_image(
                pdfium,
                &input,
                password.as_deref(),
                &stamp_bytes,
                &placement,
                &output,
            ));
        }
        OfficeTask::ApplyWatermark {
            input,
            password,
            options,
            output,
            reply,
        } => {
            let _ = reply.send(apply_watermark(
                pdfium,
                &input,
                password.as_deref(),
                &options,
                &output,
            ));
        }
        OfficeTask::ApplyPageNumbers {
            input,
            password,
            options,
            output,
            reply,
        } => {
            let _ = reply.send(apply_page_numbers(
                pdfium,
                &input,
                password.as_deref(),
                &options,
                &output,
            ));
        }
        other => execute_compare_task(pdfium, policy, other),
    }
}

fn execute_compare_task(pdfium: &Pdfium, policy: &SafetyPolicy, task: OfficeTask) {
    match task {
        OfficeTask::Compare {
            left_path,
            right_path,
            dpi,
            reply,
        } => {
            let _ = reply.send(compare_documents(
                pdfium,
                &left_path,
                &right_path,
                dpi,
                policy,
            ));
        }
        OfficeTask::CompareSummary {
            left_path,
            left_password,
            right_path,
            right_password,
            dpi,
            reply,
        } => {
            let _ = reply.send(compare_documents_summary(
                pdfium,
                CompareSide {
                    path: &left_path,
                    password: left_password.as_deref(),
                },
                CompareSide {
                    path: &right_path,
                    password: right_password.as_deref(),
                },
                dpi,
                policy,
            ));
        }
        OfficeTask::ComparePageDiff {
            left_path,
            left_password,
            right_path,
            right_password,
            page_index,
            dpi,
            reply,
        } => {
            let _ = reply.send(compare_page_diff(
                pdfium,
                CompareSide {
                    path: &left_path,
                    password: left_password.as_deref(),
                },
                CompareSide {
                    path: &right_path,
                    password: right_password.as_deref(),
                },
                page_index,
                dpi,
                policy,
            ));
        }
        _ => {}
    }
}

impl PdfiumActor {
    /// Compress a PDF using CAD Indexed Flate strip stitching and structural optimization.
    pub fn compress_file(
        &self,
        input: PathBuf,
        password: Option<String>,
        options: CompressOptions,
        output: PathBuf,
    ) -> ZunResult<CompressReport> {
        self.request(RenderPriority::VisibleViewport, None, |reply| {
            ActorTask::Office(OfficeTask::Compress {
                input,
                password,
                options,
                output,
                reply,
            })
        })
    }

    /// Permanently redact text/images in regions and run fail-closed triple verification.
    pub fn redact_file(
        &self,
        input: PathBuf,
        password: Option<String>,
        regions: Vec<RedactionRegion>,
        output: PathBuf,
    ) -> ZunResult<RedactionReceipt> {
        self.request(RenderPriority::VisibleViewport, None, |reply| {
            ActorTask::Office(OfficeTask::Redact {
                input,
                password,
                regions,
                output,
                reply,
            })
        })
    }

    /// Reorder, rotate, delete, or insert pages across PDFs cleanly.
    pub fn organize_file(
        &self,
        input: PathBuf,
        password: Option<String>,
        ops: Vec<PageOpSpec>,
        output: PathBuf,
    ) -> ZunResult<u32> {
        self.request(RenderPriority::VisibleViewport, None, |reply| {
            ActorTask::Office(OfficeTask::Organize {
                input,
                password,
                ops,
                output,
                reply,
            })
        })
    }

    /// Assemble raster images into a crisp multi-page PDF.
    pub fn images_to_pdf(&self, images: Vec<PathBuf>, output: PathBuf) -> ZunResult<u32> {
        self.request(RenderPriority::VisibleViewport, None, |reply| {
            ActorTask::Office(OfficeTask::ImagesToPdf {
                images,
                output,
                reply,
            })
        })
    }

    /// Stamp a visual signature or red seal image onto a target PDF page.
    pub fn apply_stamp_file(
        &self,
        input: PathBuf,
        password: Option<String>,
        stamp_bytes: Vec<u8>,
        placement: StampPlacement,
        output: PathBuf,
    ) -> ZunResult<()> {
        self.request(RenderPriority::VisibleViewport, None, |reply| {
            ActorTask::Office(OfficeTask::ApplyStamp {
                input,
                password,
                stamp_bytes,
                placement,
                output,
                reply,
            })
        })
    }

    /// Apply centered translucent watermark text across selected pages.
    pub fn apply_watermark_file(
        &self,
        input: PathBuf,
        password: Option<String>,
        options: WatermarkOptions,
        output: PathBuf,
    ) -> ZunResult<u32> {
        self.request(RenderPriority::VisibleViewport, None, |reply| {
            ActorTask::Office(OfficeTask::ApplyWatermark {
                input,
                password,
                options,
                output,
                reply,
            })
        })
    }

    /// Add sequential page/Bates numbers across selected pages.
    pub fn apply_page_numbers_file(
        &self,
        input: PathBuf,
        password: Option<String>,
        options: PageNumberOptions,
        output: PathBuf,
    ) -> ZunResult<u32> {
        self.request(RenderPriority::VisibleViewport, None, |reply| {
            ActorTask::Office(OfficeTask::ApplyPageNumbers {
                input,
                password,
                options,
                output,
                reply,
            })
        })
    }

    /// Compare two PDFs page-by-page returning text diffs and rendered diff overlays.
    pub fn compare_files(
        &self,
        left_path: PathBuf,
        right_path: PathBuf,
        dpi: f32,
    ) -> ZunResult<(CompareReport, Vec<(u32, RgbaFrame)>)> {
        self.request(RenderPriority::VisibleViewport, None, |reply| {
            ActorTask::Office(OfficeTask::Compare {
                left_path,
                right_path,
                dpi,
                reply,
            })
        })
    }

    /// Compare two PDFs page-by-page returning summary metrics without storing full diff bitmaps.
    pub fn compare_summary(
        &self,
        left_path: PathBuf,
        left_password: Option<String>,
        right_path: PathBuf,
        right_password: Option<String>,
        dpi: f32,
    ) -> ZunResult<CompareReport> {
        self.request(RenderPriority::VisibleViewport, None, |reply| {
            ActorTask::Office(OfficeTask::CompareSummary {
                left_path,
                left_password,
                right_path,
                right_password,
                dpi,
                reply,
            })
        })
    }

    /// Render a single page's visual diff overlay between two PDFs.
    pub fn compare_page_diff(
        &self,
        left_path: PathBuf,
        left_password: Option<String>,
        right_path: PathBuf,
        right_password: Option<String>,
        page_index: u32,
        dpi: f32,
    ) -> ZunResult<RgbaFrame> {
        self.request(RenderPriority::VisibleViewport, None, |reply| {
            ActorTask::Office(OfficeTask::ComparePageDiff {
                left_path,
                left_password,
                right_path,
                right_password,
                page_index,
                dpi,
                reply,
            })
        })
    }
}
