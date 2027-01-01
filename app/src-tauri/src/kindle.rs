//! Kindle adapter: finds Kindles for `list_devices`, routes device commands
//! for a Kindle's mount (or `mtp:` key) to `parallax_core::kindle`. No
//! business logic here.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use parallax_core::kindle as core_kindle;
use parallax_core::settings::{KINDLE_PAGE_NUMBERS, is_on};
use parallax_core::transfer::{ChosenBooks, Progress, SendOutcome};
use parallax_device::{Capabilities, DeviceInfo, DeviceKind, Transport};
use parallax_device_kindle::detect::{self, Unavailable};
use parallax_device_kindle::{
    Connections, KindleBook, KindleDevice, MTP_PREFIX, MetaCache, models,
};
use parallax_library::LibraryHandle;
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager};

use crate::error::{CmdResult, err};
use crate::progress;
use crate::shared_library::SharedLibrary;

/// Kindles and what's been read from them this session.
#[derive(Default)]
pub struct Kindles {
    pub connections: Connections,
    /// Book headers by Kindle serial, so a scan only reads new files.
    cache: Mutex<HashMap<String, MetaCache>>,
}

impl Kindles {
    fn scan(&self, device: &KindleDevice) -> parallax_device_kindle::Result<Vec<KindleBook>> {
        self.with_cache(device, |cache| device.books(cache))
    }

    /// Lends `f` this Kindle's headers. They're taken out meanwhile, so a scan
    /// over a slow cable holds nothing another Kindle needs; this one's turn
    /// keeps anything else from missing them.
    fn with_cache<T>(&self, device: &KindleDevice, f: impl FnOnce(&mut MetaCache) -> T) -> T {
        let caches = || {
            self.cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
        };
        let mut cache = caches().remove(device.serial()).unwrap_or_default();
        let result = f(&mut cache);
        caches().insert(device.serial().to_owned(), cache);
        result
    }
}

/// The Kindle at `mount` (a drive) or `mtp:<serial>`, if that's what it is.
pub fn open(kindles: &Kindles, mount: &Path) -> Option<KindleDevice> {
    let key = mount.to_string_lossy();
    if key.starts_with(MTP_PREFIX) {
        return kindles.connections.get(&key);
    }
    if !mount.join(".kobo").is_dir() && detect::is_kindle_drive(mount, true) {
        return detect::open_drive(mount).ok();
    }
    None
}

/// Whether `mount` names a Kindle rather than a Kobo.
pub fn is_kindle(mount: &Path) -> bool {
    mount.to_string_lossy().starts_with(MTP_PREFIX)
        || (!mount.join(".kobo").is_dir() && detect::is_kindle_drive(mount, true))
}

fn unavailable_info(u: &Unavailable) -> DeviceInfo {
    let (model, name) = detect::model_for(&u.serial, u.product.as_deref());
    DeviceInfo {
        kind: DeviceKind::Kindle,
        model: name,
        firmware: String::new(),
        serial: u.serial.clone(),
        mount: PathBuf::from(format!("{MTP_PREFIX}{}", u.serial)),
        transport: Transport::Mtp,
        capabilities: Capabilities {
            native_collections: false,
            series: false,
            reading_progress: false,
            reading_time: false,
        },
        screen: if models::from_serial(&u.serial).is_some() {
            model.screen()
        } else {
            models::UNKNOWN.screen()
        },
        read_only: None,
        tested: false,
        unavailable: Some(u.reason.clone()),
    }
}

/// Kindles on mounted drives and over MTP.
pub fn detect(kindles: &Kindles, free_from_photos: bool) -> Vec<DeviceInfo> {
    let mut found: Vec<DeviceInfo> = detect::mounted_drives()
        .iter()
        .map(KindleDevice::info)
        .collect();
    let (devices, unavailable) = kindles.connections.refresh(free_from_photos);
    found.extend(devices.iter().map(KindleDevice::info));
    found.extend(unavailable.iter().map(unavailable_info));
    found
}

/// A book in the device view, with its cover cached on this computer.
#[derive(Serialize)]
pub struct KindleBookView {
    #[serde(flatten)]
    entry: parallax_core::device_books::CatalogBook,
    cover: Option<PathBuf>,
}

pub fn device_books(
    kindles: &Kindles,
    device: &KindleDevice,
    cover_cache: &Path,
) -> CmdResult<Vec<KindleBookView>> {
    let books = kindles.scan(device).map_err(err)?;
    let _ = std::fs::create_dir_all(cover_cache);
    Ok(books
        .iter()
        .zip(core_kindle::catalog(&books))
        .map(|(book, entry)| {
            let cover = book.thumbnail_name().and_then(|name| {
                let file = cover_cache.join(format!("kindle-{name}"));
                if file.is_file() {
                    return Some(file);
                }
                let jpeg = device.thumbnail(book)?;
                std::fs::write(&file, jpeg).ok()?;
                Some(file)
            });
            KindleBookView { entry, cover }
        })
        .collect())
}

pub fn books_on_device(
    kindles: &Kindles,
    library: &SharedLibrary,
    device: &KindleDevice,
) -> CmdResult<Vec<parallax_core::device_books::OnDevice>> {
    let books = kindles.scan(device).map_err(err)?;
    core_kindle::books_on_device(&mut library.clone(), device, &books).map_err(err)
}

fn converter() -> CmdResult<parallax_convert::amazon::ChildProcess> {
    Ok(parallax_convert::amazon::ChildProcess::current()
        .map_err(err)?
        .to_azw3())
}

pub fn send(
    library: &SharedLibrary,
    device: &KindleDevice,
    books: ChosenBooks,
    update: bool,
    progress: Option<&Channel<Progress>>,
) -> CmdResult<Vec<SendOutcome>> {
    let mut library = library.clone();
    let converter = converter()?;
    let options = core_kindle::SendOptions {
        converter: &converter,
        page_numbers: library.with(|lib| is_on(lib, KINDLE_PAGE_NUMBERS)),
    };
    let report = |event| {
        progress::send(progress, event);
    };
    Ok(if update {
        core_kindle::update_on_device(&mut library, device, &options, books, report)
    } else {
        core_kindle::send_library_books(&mut library, device, &options, books, report)
    })
}

pub fn remove(
    library: &SharedLibrary,
    device: &KindleDevice,
    paths: &[String],
    mut progress: impl FnMut(usize, usize),
) -> Vec<parallax_core::device_books::RemoveOutcome> {
    core_kindle::remove_from_device(Some(&mut library.clone()), device, paths, &mut progress)
}

pub fn import(
    kindles: &Kindles,
    library: &SharedLibrary,
    device: &KindleDevice,
    paths: Option<&[String]>,
    progress: impl FnMut(usize, usize, &str),
) -> CmdResult<Vec<parallax_core::device_books::DeviceImportOutcome>> {
    let books = kindles.scan(device).map_err(err)?;
    let converter = parallax_convert::amazon::ChildProcess::current().map_err(err)?;
    Ok(core_kindle::import_from_device(
        &mut library.clone(),
        device,
        &books,
        paths,
        &converter,
        progress,
    ))
}

pub fn reconcile(
    kindles: &Kindles,
    library: &SharedLibrary,
    device: &KindleDevice,
) -> CmdResult<core_kindle::Reconciled> {
    kindles
        .with_cache(device, |cache| {
            core_kindle::reconcile(&mut library.clone(), device, cache)
        })
        .map_err(err)
}

pub fn eject(kindles: &Kindles, device: &KindleDevice) -> CmdResult<()> {
    if device.transport() == Transport::Mtp {
        kindles.connections.eject(device.key()).map_err(err)
    } else {
        device.eject().map_err(err)
    }
}

pub fn report(kindles: &Kindles, device: &KindleDevice, path: &Path) -> CmdResult<()> {
    let books = kindles.scan(device).map_err(err)?;
    let report = core_kindle::report::report(device, &books);
    let json = serde_json::to_string_pretty(&report).map_err(err)?;
    std::fs::write(path, json + "\n").map_err(err)
}

/// Where Kindle covers are cached on this computer.
pub fn cover_cache(app: &AppHandle) -> CmdResult<PathBuf> {
    Ok(app
        .path()
        .app_cache_dir()
        .map_err(err)?
        .join("device-covers"))
}
