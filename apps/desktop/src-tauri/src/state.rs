//! Shared application state linking the Tauri window to the single-threaded `PDFium` actor.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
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

    /// Resolve an open `DocumentId` explicitly or by matching an open document's path.
    #[must_use]
    pub fn resolve_open_doc_id(
        &self,
        doc_id: Option<u64>,
        path: Option<&Path>,
    ) -> Option<DocumentId> {
        if let Some(id) = doc_id {
            return Some(DocumentId(id));
        }
        let target = path?;
        let target_canon = target.canonicalize().ok();
        let docs = self.docs.lock().ok()?;
        docs.iter()
            .find(|(_, meta)| {
                meta.path == target
                    || (target_canon.is_some() && meta.path.canonicalize().ok() == target_canon)
            })
            .map(|(id, _)| *id)
    }
}
