//! Shared application state linking the Tauri window to the single-threaded `PDFium` actor.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use tauri::Wry;
use tauri::menu::CheckMenuItem;
use zunpdf_core::{DocumentId, OcgLayer, SafetyPolicy, ZunResult};
use zunpdf_render_pdfium::PdfiumActor;

pub struct OpenDocMeta {
    pub path: PathBuf,
    pub password: Option<String>,
    pub ocg_overrides: HashMap<(u32, u16), bool>,
    pub layers: Vec<OcgLayer>,
    pub ocg_lock: Arc<Mutex<()>>,
    pub ocg_seq: u64,
}

pub struct AppState {
    pub actor: Arc<PdfiumActor>,
    pub docs: Arc<Mutex<HashMap<DocumentId, OpenDocMeta>>>,
    pub keep_warm_in_tray: AtomicBool,
    pub explicit_quit: AtomicBool,
    pub initial_files: Mutex<Vec<PathBuf>>,
    pub tray_warm_item: Mutex<Option<CheckMenuItem<Wry>>>,
}

impl AppState {
    pub fn new(initial_files: Vec<PathBuf>) -> ZunResult<Self> {
        let actor = PdfiumActor::spawn(SafetyPolicy::default(), None)?;
        Ok(Self {
            actor: Arc::new(actor),
            docs: Arc::new(Mutex::new(HashMap::new())),
            keep_warm_in_tray: AtomicBool::new(true),
            explicit_quit: AtomicBool::new(false),
            initial_files: Mutex::new(initial_files),
            tray_warm_item: Mutex::new(None),
        })
    }
}
