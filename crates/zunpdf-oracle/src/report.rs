//! Markdown scorecard generator for the 122-sample `ZunPDF` differential Oracle.

use std::fmt::Write as _;
use std::path::Path;

use zunpdf_core::{OracleTier, ZunResult};

use crate::worker::SampleOracleResult;

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() - 1) as f64 * p).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

fn tier_passed(r: &SampleOracleResult) -> bool {
    match r.tier {
        OracleTier::MustRender => {
            !r.timed_out
                && !r.crashed
                && r.pdfium_open_ok
                && (r.pdfium_page_count == 0 || r.pdfium_render_150_ok)
        }
        OracleTier::BestEffortRecover | OracleTier::MustRejectGracefully => {
            !r.crashed && !r.timed_out
        }
    }
}

fn append_summary_table(out: &mut String, results: &[SampleOracleResult]) {
    let total_mb: f64 = results.iter().map(|r| r.size_mb).sum();
    let must_render: Vec<_> = results
        .iter()
        .filter(|r| r.tier == OracleTier::MustRender)
        .collect();
    let best_effort: Vec<_> = results
        .iter()
        .filter(|r| r.tier == OracleTier::BestEffortRecover)
        .collect();
    let must_reject: Vec<_> = results
        .iter()
        .filter(|r| r.tier == OracleTier::MustRejectGracefully)
        .collect();

    let must_ok = must_render.iter().filter(|r| tier_passed(r)).count();
    let best_ok = best_effort.iter().filter(|r| tier_passed(r)).count();
    let reject_ok = must_reject.iter().filter(|r| tier_passed(r)).count();
    let crashes = results.iter().filter(|r| r.crashed || r.timed_out).count();

    let _ = writeln!(out, "# ZunPDF 122-Sample Differential Oracle Report\n");
    let _ = writeln!(
        out,
        "- **Total Samples:** `{}` (`{total_mb:.2} MB`)",
        results.len()
    );
    let _ = writeln!(
        out,
        "- **MustRender Tier:** `{must_ok}/{}`",
        must_render.len()
    );
    let _ = writeln!(
        out,
        "- **BestEffortRecover Tier:** `{best_ok}/{}`",
        best_effort.len()
    );
    let _ = writeln!(
        out,
        "- **MustRejectGracefully Tier:** `{reject_ok}/{}`",
        must_reject.len()
    );
    let _ = writeln!(out, "- **Crashes / Uncaught Timeouts:** `{crashes}`\n");
}

fn append_latency_and_rss(out: &mut String, results: &[SampleOracleResult]) {
    let mut open_ms: Vec<f64> = results
        .iter()
        .filter(|r| r.pdfium_open_ok)
        .map(|r| r.pdfium_open_ms)
        .collect();
    let mut ren_ms: Vec<f64> = results
        .iter()
        .filter(|r| r.pdfium_render_150_ok)
        .map(|r| r.pdfium_render_150_ms)
        .collect();
    let mut rss_mb: Vec<f64> = results
        .iter()
        .filter(|r| r.peak_rss_mb > 0.0)
        .map(|r| r.peak_rss_mb)
        .collect();
    open_ms.sort_by(f64::total_cmp);
    ren_ms.sort_by(f64::total_cmp);
    rss_mb.sort_by(f64::total_cmp);

    let _ = writeln!(out, "## 1. PDFium Performance & Memory Distribution\n");
    let _ = writeln!(out, "| Metric | p50 (Median) | p95 | Max |");
    let _ = writeln!(out, "|---|---:|---:|---:|");
    let _ = writeln!(
        out,
        "| Open Latency (ms) | {:.1} ms | {:.1} ms | {:.1} ms |",
        percentile(&open_ms, 0.50),
        percentile(&open_ms, 0.95),
        percentile(&open_ms, 1.0)
    );
    let _ = writeln!(
        out,
        "| Render p.1 @150 DPI (ms) | {:.1} ms | {:.1} ms | {:.1} ms |",
        percentile(&ren_ms, 0.50),
        percentile(&ren_ms, 0.95),
        percentile(&ren_ms, 1.0)
    );
    let _ = writeln!(
        out,
        "| Worker Peak RSS (MB) | {:.1} MB | {:.1} MB | {:.1} MB |\n",
        percentile(&rss_mb, 0.50),
        percentile(&rss_mb, 0.95),
        percentile(&rss_mb, 1.0)
    );

    let mut slowest: Vec<&SampleOracleResult> = results.iter().collect();
    slowest.sort_by(|a, b| b.pdfium_render_150_ms.total_cmp(&a.pdfium_render_150_ms));
    let _ = writeln!(out, "### Top 10 Slowest / Heaviest Samples\n");
    let _ = writeln!(
        out,
        "| Sample | Size | Pages | Open | Render @150 DPI | Proxy @72 DPI | Peak RSS |"
    );
    let _ = writeln!(out, "|---|---:|---:|---:|---:|---:|---:|");
    for r in slowest.into_iter().take(10) {
        let proxy = r
            .pdfium_proxy_72_ms
            .map_or_else(|| "-".to_string(), |v| format!("{v:.1} ms"));
        let _ = writeln!(
            out,
            "| `{}` | {:.2} MB | {} | {:.1} ms | {:.1} ms | {proxy} | {:.1} MB |",
            r.filename,
            r.size_mb,
            r.pdfium_page_count,
            r.pdfium_open_ms,
            r.pdfium_render_150_ms,
            r.peak_rss_mb
        );
    }
    let _ = writeln!(out);
}

fn append_lopdf_gate(out: &mut String, results: &[SampleOracleResult]) {
    let normal: Vec<&SampleOracleResult> = results
        .iter()
        .filter(|r| r.tier == OracleTier::MustRender)
        .collect();
    let struct_ok = normal.iter().filter(|r| r.struct_ok).count();
    let failures: Vec<&&SampleOracleResult> = normal.iter().filter(|r| !r.struct_ok).collect();
    let fail_pct = if normal.is_empty() {
        0.0
    } else {
        (failures.len() as f64 / normal.len() as f64) * 100.0
    };
    let decision = if fail_pct > 5.0 {
        "ACTIVATE QPDF FALLBACK IN PHASE 2 (> 5% failure rate on MustRender samples)"
    } else {
        "PURE-RUST lopdf 0.48.0 CLEARED GATE (<= 5% failure rate on MustRender samples; keep QPDF optional)"
    };

    let _ = writeln!(
        out,
        "## 2. `lopdf 0.48.0` Structural Pass Rate & Empirical QPDF Gate\n"
    );
    let _ = writeln!(
        out,
        "- **MustRender Structural Pass:** `{struct_ok}/{}` ({:.1}% failure rate)",
        normal.len(),
        fail_pct
    );
    let _ = writeln!(out, "- **Gate Ruling:** **{decision}**\n");
    if !failures.is_empty() {
        let _ = writeln!(out, "| MustRender Sample | Size | Structural Error |");
        let _ = writeln!(out, "|---|---:|---|");
        for r in failures {
            let err = r.struct_error.as_deref().unwrap_or("unknown");
            let _ = writeln!(out, "| `{}` | {:.2} MB | `{err}` |", r.filename, r.size_mb);
        }
        let _ = writeln!(out);
    }
}

fn append_special_checks(out: &mut String, results: &[SampleOracleResult]) {
    let _ = writeln!(out, "## 3. Special Corpus Assertions\n");
    let _ = writeln!(out, "| Check | Observed Evidence | Status |");
    let _ = writeln!(out, "|---|---|---|");

    let enc_count = results.iter().filter(|r| r.is_encrypted).count();
    let _ = writeln!(
        out,
        "| Encrypted detection (`trailer /Encrypt`) | `{enc_count}` files detected | {} |",
        if enc_count >= 8 { "PASS" } else { "WARN" }
    );

    if let Some(vn) = results
        .iter()
        .find(|r| r.filename == "vietnamese-lshort-vi.pdf")
    {
        let ok = vn.pdfium_text_snippet.contains("Lời mở");
        let _ = writeln!(
            out,
            "| Vietnamese Unicode extraction | `{}` | {} |",
            vn.pdfium_text_snippet.replace(['\r', '\n'], " "),
            if ok { "PASS" } else { "FAIL" }
        );
    }
    if let Some(cad) = results
        .iter()
        .find(|r| r.filename == "pharmedic-cad-a3-27p-strips.pdf")
    {
        let proxy = cad
            .pdfium_proxy_72_ms
            .map_or_else(|| "-".to_string(), |v| format!("{v:.1} ms"));
        let ok = cad.is_strip_sliced && cad.union_img_coverage >= 0.95;
        let _ = writeln!(
            out,
            "| User A3 CAD strips (`PHARMEDIC-261205`) | `strip_sliced={}`, `union_cov={:.2}%`, `72dpi={proxy}`, `150dpi={:.1} ms` | {} |",
            cad.is_strip_sliced,
            cad.union_img_coverage * 100.0,
            cad.pdfium_render_150_ms,
            if ok { "PASS" } else { "FAIL" }
        );
    }
    if let Some(att) = results
        .iter()
        .find(|r| r.filename == "deeply-embedded-attachments.pdf")
    {
        let _ = writeln!(
            out,
            "| Recursive `/Kids` attachments | `{} attachments` | {} |",
            att.attachment_count,
            if att.attachment_count >= 10 {
                "PASS"
            } else {
                "FAIL"
            }
        );
    }
    if let Some(ocg) = results.iter().find(|r| r.filename == "ocg-map-layers.pdf") {
        let _ = writeln!(
            out,
            "| OCG CAD/map layers | `{} layers` | {} |",
            ocg.ocg_count,
            if ocg.ocg_count == 6 { "PASS" } else { "FAIL" }
        );
    }
}

/// Write the complete Markdown report to `out_path` and verify all `MustRender` items passed.
pub fn write_oracle_report(out_path: &Path, results: &[SampleOracleResult]) -> ZunResult<bool> {
    if let Some(parent) = out_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut md = String::new();
    append_summary_table(&mut md, results);
    append_latency_and_rss(&mut md, results);
    append_lopdf_gate(&mut md, results);
    append_special_checks(&mut md, results);
    std::fs::write(out_path, md)?;

    let all_must_render_ok = results
        .iter()
        .filter(|r| r.tier == OracleTier::MustRender)
        .all(tier_passed);
    let zero_crashes = results.iter().all(|r| !r.crashed && !r.timed_out);
    Ok(all_must_render_ok && zero_crashes)
}
