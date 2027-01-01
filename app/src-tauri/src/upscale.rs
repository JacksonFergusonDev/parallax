//! Cover upscaling: the models, one job at a time for each, and the results
//! waiting for the user's decision.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use parallax_library::BookId;
use parallax_upscale::{CoreMl, Model};
use tauri::{AppHandle, Manager};

/// The compiled model, relative to the app's resources.
const UPSCALE_MODELS: &str = "models";

/// Cover upscaling. Each model does one cover at a time, and the two run
/// independently, so asking for a detailed result doesn't hold up the queue.
pub struct Upscaler {
    /// The folder holding the models, if this build has them.
    pub models: Option<PathBuf>,
    pub fast: UpscaleSlot,
    pub detailed: UpscaleSlot,
    /// Results waiting for the user's decision.
    pub previews: PathBuf,
    /// Numbers each result, so the webview never shows a cached earlier one.
    pub runs: AtomicU64,
}

#[derive(Default)]
pub struct UpscaleSlot {
    /// Loaded on first use, as it takes a while and a lot of memory.
    pub engine: Mutex<Option<CoreMl>>,
    /// Shared by the jobs asked for since the last cancel.
    cancelled: Mutex<Arc<AtomicBool>>,
}

impl UpscaleSlot {
    /// The flag a new job watches. Taken when the job is asked for, so a
    /// cancel reaches it even while it waits for the engine.
    pub fn token(&self) -> Arc<AtomicBool> {
        self.cancelled
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub fn cancel(&self) {
        let mut current = self
            .cancelled
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut *current).store(true, Ordering::Relaxed);
    }
}

impl Upscaler {
    pub fn new(models: Option<PathBuf>, previews: PathBuf) -> Self {
        // Anything here was left undecided when the app last closed.
        let _ = std::fs::remove_dir_all(&previews);
        Self {
            models,
            fast: UpscaleSlot::default(),
            detailed: UpscaleSlot::default(),
            previews,
            runs: AtomicU64::new(0),
        }
    }

    pub fn slot(&self, model: Model) -> &UpscaleSlot {
        match model {
            Model::Fast => &self.fast,
            Model::Detailed => &self.detailed,
        }
    }

    pub fn after_file(&self, id: BookId, run: u64) -> PathBuf {
        self.previews.join(format!("{id}-{run}-after.png"))
    }
}

/// The bundled models, or the ones `just upscale-model` built for development.
pub fn find_upscale_models(app: &AppHandle) -> Option<PathBuf> {
    let bundled = app.path().resource_dir().ok()?.join(UPSCALE_MODELS);
    let built =
        cfg!(debug_assertions).then(|| Path::new(env!("CARGO_MANIFEST_DIR")).join(UPSCALE_MODELS));
    [Some(bundled), built].into_iter().flatten().find(|folder| {
        [Model::Fast, Model::Detailed]
            .iter()
            .all(|model| folder.join(model.file_name()).is_dir())
    })
}
