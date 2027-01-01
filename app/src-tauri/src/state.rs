//! What the app keeps for as long as it runs.

use std::path::PathBuf;
use std::sync::Arc;

use crate::connected::Devices;
use crate::shared_library::SharedLibrary;
use crate::upscale::Upscaler;

pub struct AppState {
    pub library: SharedLibrary,
    /// Pre-change backups of device databases.
    pub backup_root: PathBuf,
    pub upscaler: Arc<Upscaler>,
    pub devices: Arc<Devices>,
}
