//! Supervisor CLI running all 122 corpus samples inside killable worker subprocesses.

pub mod report;
pub mod worker;

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use clap::Parser;
use serde::{Deserialize, Serialize};
use zunpdf_core::{OracleTier, SafetyPolicy};

use crate::report::write_oracle_report;
use crate::worker::{SampleOracleResult, execute_worker_one};

#[derive(Parser, Debug)]
#[command(
    name = "zunpdf-oracle",
    about = "ZunPDF 122-sample differential benchmark"
)]
struct CliArgs {
    /// Path to samples/manifest.json.
    #[arg(long, default_value = "samples/manifest.json")]
    corpus: PathBuf,

    /// Output path for Markdown oracle report.
    #[arg(long, default_value = "docs/benchmarks/oracle-report.md")]
    out: PathBuf,

    /// Internal: run a single PDF probe inside an isolated worker subprocess.
    #[arg(long)]
    worker_one: Option<PathBuf>,

    /// Internal metadata passed to `--worker-one`.
    #[arg(long)]
    meta_json: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ManifestEntry {
    relative_path: String,
    category: String,
    filename: String,
    size_mb: f64,
    #[serde(default)]
    known_passwords: Vec<String>,
    unlocked_with: Option<String>,
    #[serde(default)]
    allow_malformed: bool,
}

fn classify_tier(entry: &ManifestEntry) -> OracleTier {
    if entry.filename == "evil-xrefs.pdf" {
        OracleTier::MustRejectGracefully
    } else if entry.allow_malformed || entry.category.starts_with("12-") {
        OracleTier::BestEffortRecover
    } else {
        OracleTier::MustRender
    }
}

fn build_password_list(entry: &ManifestEntry) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(ref pw) = entry.unlocked_with {
        out.push(pw.clone());
    }
    for pw in &entry.known_passwords {
        if !out.contains(pw) {
            out.push(pw.clone());
        }
    }
    for fallback in ["", "foo", "view", "openpassword", "attachment"] {
        let s = fallback.to_string();
        if !out.contains(&s) {
            out.push(s);
        }
    }
    out
}

fn timeout_for_entry(entry: &ManifestEntry, policy: &SafetyPolicy) -> Duration {
    if entry.allow_malformed || entry.category.starts_with("12-") {
        Duration::from_millis(policy.per_doc_timeout_ms)
    } else {
        Duration::from_secs(15)
    }
}

fn run_one_in_subprocess(
    exe: &Path,
    corpus_root: &Path,
    entry: &ManifestEntry,
    policy: &SafetyPolicy,
) -> SampleOracleResult {
    let pdf_path = corpus_root.join(&entry.relative_path);
    let tier = classify_tier(entry);
    let meta_json = serde_json::to_string(entry).unwrap_or_default();
    let timeout = timeout_for_entry(entry, policy);

    let mut child = match Command::new(exe)
        .arg("--worker-one")
        .arg(&pdf_path)
        .arg("--meta-json")
        .arg(&meta_json)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(c) => c,
        Err(err) => {
            return failed_stub(entry, tier, false, true, format!("spawn error: {err}"));
        }
    };

    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return failed_stub(
                        entry,
                        tier,
                        true,
                        false,
                        format!("killed after {} ms timeout", timeout.as_millis()),
                    );
                }
                thread::sleep(Duration::from_millis(15));
            }
            Err(err) => {
                return failed_stub(entry, tier, false, true, format!("wait error: {err}"));
            }
        }
    }

    match child.wait_with_output() {
        Ok(out) if out.status.success() => {
            serde_json::from_slice(&out.stdout).unwrap_or_else(|e| {
                failed_stub(entry, tier, false, true, format!("worker JSON decode: {e}"))
            })
        }
        Ok(out) => failed_stub(
            entry,
            tier,
            false,
            true,
            format!("worker exited with status {}", out.status),
        ),
        Err(err) => failed_stub(entry, tier, false, true, format!("output read: {err}")),
    }
}

fn failed_stub(
    entry: &ManifestEntry,
    tier: OracleTier,
    timed_out: bool,
    crashed: bool,
    reason: String,
) -> SampleOracleResult {
    SampleOracleResult {
        relative_path: entry.relative_path.clone(),
        category: entry.category.clone(),
        filename: entry.filename.clone(),
        size_mb: entry.size_mb,
        tier,
        pdfium_open_ok: false,
        pdfium_open_ms: 0.0,
        pdfium_page_count: 0,
        pdfium_render_150_ok: false,
        pdfium_render_150_ms: 0.0,
        pdfium_proxy_72_ms: None,
        pdfium_text_chars: 0,
        pdfium_text_snippet: String::new(),
        pdfium_toc_count: 0,
        union_img_coverage: 0.0,
        is_strip_sliced: false,
        pdfium_error: Some(reason.clone()),
        struct_ok: false,
        struct_ms: 0.0,
        effective_version: None,
        is_encrypted: false,
        ocg_count: 0,
        attachment_count: 0,
        signature_classes: Vec::new(),
        struct_error: Some(reason),
        peak_rss_mb: 0.0,
        timed_out,
        crashed,
    }
}

fn run_worker_mode(pdf_path: &Path, meta_json: &str) -> Result<(), Box<dyn std::error::Error>> {
    let entry: ManifestEntry = serde_json::from_str(meta_json)?;
    let tier = classify_tier(&entry);
    let passwords = build_password_list(&entry);
    let res = execute_worker_one(
        pdf_path,
        entry.relative_path,
        entry.category,
        entry.filename,
        entry.size_mb,
        tier,
        &passwords,
    );
    println!("{}", serde_json::to_string(&res)?);
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = CliArgs::parse();
    if let Some(pdf_path) = args.worker_one {
        let meta = args.meta_json.as_deref().unwrap_or("{}");
        return run_worker_mode(&pdf_path, meta);
    }

    let manifest_raw = std::fs::read_to_string(&args.corpus)?;
    let entries: Vec<ManifestEntry> = serde_json::from_str(&manifest_raw)?;
    let corpus_root = args
        .corpus
        .parent()
        .and_then(Path::parent)
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf();
    let exe = std::env::current_exe()?;
    let policy = SafetyPolicy::default();

    let queue = Arc::new(Mutex::new(VecDeque::from(entries)));
    let results = Arc::new(Mutex::new(Vec::new()));
    let workers = thread::available_parallelism().map_or(2, |n| (n.get() / 2).clamp(2, 4));

    let mut handles = Vec::with_capacity(workers);
    for _ in 0..workers {
        let q = Arc::clone(&queue);
        let out = Arc::clone(&results);
        let exe_c = exe.clone();
        let root_c = corpus_root.clone();
        handles.push(thread::spawn(move || {
            loop {
                let next = q.lock().ok().and_then(|mut g| g.pop_front());
                let Some(entry) = next else { break };
                let res = run_one_in_subprocess(&exe_c, &root_c, &entry, &policy);
                if let Ok(mut guard) = out.lock() {
                    guard.push(res);
                }
            }
        }));
    }
    for h in handles {
        let _ = h.join();
    }

    let mut final_results = results.lock().map(|g| g.clone()).unwrap_or_default();
    final_results.sort_by(|a, b| a.relative_path.cmp(&b.relative_path));

    let passed = write_oracle_report(&args.out, &final_results)?;
    println!(
        "Oracle finished {} samples -> {} (passed={passed})",
        final_results.len(),
        args.out.display()
    );
    if !passed {
        return Err("One or more MustRender / zero-crash Oracle assertions failed".into());
    }
    Ok(())
}
