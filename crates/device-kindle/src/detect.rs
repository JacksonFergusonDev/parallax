//! Finding Kindles: as a mounted drive, or over MTP.
//!
//! calibre recognises a drive-mode Kindle by its USB ids (vendor 0x1949) and
//! an MTP one by its MTP interface (`devices/kindle/driver.py`,
//! `devices/mtp/driver.py`). Here a drive counts as a Kindle when it has the
//! Kindle's `documents` and `system` folders and is named Kindle or an
//! Amazon USB device is connected. Its serial number comes from USB.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex};

use nusb::MaybeFuture;
use parallax_device::{DeviceAddress, DeviceSerial, Volume};

use crate::mtp::{self, MtpStorage};
use crate::storage::{DriveStorage, Storage};
use crate::{AMAZON_VENDOR_ID, Error, KindleDevice, Result, models};

/// An Amazon device on USB.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsbKindle {
    pub serial: Option<DeviceSerial>,
    pub product_id: u16,
    pub product: Option<String>,
}

/// Amazon devices on USB, without opening any of them.
pub fn usb_kindles() -> Vec<UsbKindle> {
    let Ok(devices) = nusb::list_devices().wait() else {
        return Vec::new();
    };
    devices
        .filter(|d| d.vendor_id() == AMAZON_VENDOR_ID)
        .map(|d| UsbKindle {
            serial: d.serial_number().map(Into::into),
            product_id: d.product_id(),
            product: d.product_string().map(str::to_owned),
        })
        .collect()
}

/// Whether `root` looks like a Kindle's storage. `label` is the volume's
/// filesystem label when known (for example on Windows, where `root` is a drive
/// letter like `E:\`). `amazon_on_usb` says an Amazon USB device is connected,
/// for drives not named Kindle.
pub fn is_kindle_drive_named(root: &Path, label: Option<&str>, amazon_on_usb: bool) -> bool {
    let label_named = label.is_some_and(|l| l.to_lowercase().contains("kindle"));
    let path_named = root
        .file_name()
        .is_some_and(|n| n.to_string_lossy().to_lowercase().contains("kindle"));
    root.join("documents").is_dir()
        && root.join("system").is_dir()
        && (label_named || path_named || amazon_on_usb)
}

/// Whether `root` looks like a Kindle's storage. `amazon_on_usb` says an
/// Amazon USB device is connected, for drives not named Kindle.
pub fn is_kindle_drive(root: &Path, amazon_on_usb: bool) -> bool {
    is_kindle_drive_named(root, None, amazon_on_usb)
}

/// The firmware a drive-mode Kindle reports, when it says.
fn drive_firmware(storage: &DriveStorage) -> String {
    storage
        .read(&"system/version.txt".into())
        .ok()
        .and_then(|v| {
            String::from_utf8_lossy(&v)
                .lines()
                .next()
                .map(|l| l.trim().to_owned())
        })
        .unwrap_or_default()
}

/// Amazon USB devices that aren't offering MTP (drive-mode candidates).
fn drive_usb_kindles() -> Vec<UsbKindle> {
    let mtp_serials: HashSet<DeviceSerial> =
        mtp::candidates().into_iter().map(|c| c.serial).collect();
    // A drive-mode Kindle is the Amazon device that isn't offering MTP.
    usb_kindles()
        .into_iter()
        .filter(|u| u.serial.as_ref().is_none_or(|s| !mtp_serials.contains(s)))
        .collect()
}

/// Identify a drive even when the USB serial cannot be associated with it.
fn fallback_serial(root: &Path) -> DeviceSerial {
    #[cfg(windows)]
    if let Some(id) = parallax_device::windows_volume_id(root) {
        return format!("kindle-{id}").into();
    }

    // Preserve the existing identity for macOS volumes. Mount names within
    // /Volumes are unique. Elsewhere use the full path, not a shared label.
    let name = if cfg!(target_os = "macos") && root.parent() == Some(Path::new("/Volumes")) {
        root.file_name()
            .map_or_else(|| root.to_string_lossy(), std::ffi::OsStr::to_string_lossy)
    } else {
        root.to_string_lossy()
    };
    format!("kindle-{name}").into()
}

fn drive_device(root: &Path, usb: Option<&UsbKindle>) -> KindleDevice {
    let storage = DriveStorage::new(root);
    let serial = usb
        .and_then(|u| u.serial.clone())
        .unwrap_or_else(|| fallback_serial(root));
    let firmware = drive_firmware(&storage);
    KindleDevice::new(
        Arc::new(storage),
        root.into(),
        serial,
        firmware,
        usb.and_then(|u| u.product.as_deref()),
    )
}

/// Kindles among the given mounted `volumes`.
pub fn drives_in_volumes(volumes: &[Volume]) -> Vec<KindleDevice> {
    drives_for_usb(volumes, &drive_usb_kindles())
}

fn drives_for_usb(volumes: &[Volume], drive_usb: &[UsbKindle]) -> Vec<KindleDevice> {
    let mut matched: Vec<&Volume> = volumes
        .iter()
        .filter(|v| is_kindle_drive_named(&v.mount, v.label.as_deref(), !drive_usb.is_empty()))
        .collect();
    matched.sort_by(|a, b| a.mount.cmp(&b.mount));
    let only_usb = (matched.len() == 1 && drive_usb.len() == 1).then(|| &drive_usb[0]);
    matched
        .into_iter()
        .map(|vol| drive_device(&vol.mount, only_usb))
        .collect()
}

/// Kindles mounted on any volume on this computer.
pub fn mounted_drives() -> Vec<KindleDevice> {
    drives_in_volumes(&parallax_device::mounted_volumes())
}

/// Kindles mounted directly under `volumes_root` (for example `/Volumes` or a
/// test fixture directory).
pub fn drives(volumes_root: &Path) -> Vec<KindleDevice> {
    drives_in_volumes(&parallax_device::volumes_in_dir(volumes_root))
}

/// Opens a drive-mode Kindle directly at `root`.
pub fn open_drive(root: &Path) -> Result<KindleDevice> {
    if !is_kindle_drive(root, true) {
        return Err(Error::NotAKindle(root.display().to_string()));
    }
    // Use precisely the same serial association as discovery, even when
    // several mounts are candidates for the same Amazon USB device.
    if let Some(device) = mounted_drives()
        .into_iter()
        .find(|device| device.address() == &DeviceAddress::from(root))
    {
        return Ok(device);
    }
    Ok(drive_device(root, None))
}

/// Whether the drive at `root` can still be the Kindle with this serial.
pub(crate) fn is_still(root: &Path, serial: &DeviceSerial) -> bool {
    open_drive(root).is_ok_and(|now| same_kindle(serial, now.serial(), &fallback_serial(root)))
}

/// `fallback` stands in for a USB serial that isn't known, so it can't tell two
/// Kindles apart.
fn same_kindle(before: &DeviceSerial, now: &DeviceSerial, fallback: &DeviceSerial) -> bool {
    before == now || before == fallback || now == fallback
}

/// Why an MTP Kindle couldn't be opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unavailable {
    pub serial: DeviceSerial,
    pub product: Option<String>,
    pub reason: String,
}

/// MTP connections to Kindles. MTP allows one connection per device, so the
/// app keeps them here while the Kindles stay plugged in.
#[derive(Default)]
pub struct Connections {
    open: Mutex<HashMap<DeviceSerial, Arc<MtpStorage>>>,
    /// Ejected but still plugged in: not reopened until unplugged.
    ejected: Mutex<HashSet<DeviceSerial>>,
}

/// The message for a Kindle another program is holding.
#[cfg(target_os = "macos")]
pub const BUSY: &str = "Another app is using your Kindle. Quit Amazon's Send to Kindle, Android File Transfer or OpenMTP, then unplug your Kindle and plug it in again.";
/// The message for a Kindle another program is holding.
#[cfg(target_os = "linux")]
pub const BUSY: &str = "Another app is using your Kindle. Unmount your Kindle in your file manager (such as Files or Dolphin) and close any other app using it, then unplug your Kindle and plug it in again.";
/// The message for a Kindle another program is holding.
#[cfg(windows)]
pub const BUSY: &str = "Another app is using your Kindle. Close any File Explorer windows showing your Kindle or quit Amazon's Send to Kindle, then unplug your Kindle and plug it in again.";
/// The message for a Kindle another program is holding.
#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub const BUSY: &str = "Another app is using your Kindle. Close any app using it, then unplug your Kindle and plug it in again.";
/// The same when macOS's photo import service holds it and Parallax may not stop it.
pub const BUSY_CAMERA: &str = "macOS's photo import service is using your Kindle. Turn on Settings › Kindle › Free your Kindle from photo import, or quit other apps that use your Kindle, then plug it in again.";
/// The message when the OS denies USB access to an MTP Kindle.
pub const PERMISSION_DENIED: &str = r#"Parallax doesn't have permission to open your Kindle over USB. On Linux, add a udev rule for Amazon vendor ID 1949 (SUBSYSTEM=="usb", ATTR{idVendor}=="1949", TAG+="uaccess"), reload udev rules, then unplug your Kindle and plug it in again."#;

impl Connections {
    fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
        m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Opens newly connected MTP Kindles and forgets unplugged ones. When
    /// `stop_camera_daemon` is set and macOS's `ptpcamerad` has claimed a
    /// Kindle, stops it so Parallax can open the Kindle.
    pub fn refresh(&self, stop_camera_daemon: bool) -> (Vec<KindleDevice>, Vec<Unavailable>) {
        let candidates = mtp::candidates();
        let present: HashSet<&DeviceSerial> = candidates.iter().map(|c| &c.serial).collect();
        Self::lock(&self.open).retain(|serial, _| present.contains(serial));
        Self::lock(&self.ejected).retain(|serial| present.contains(serial));
        let mut devices = Vec::new();
        let mut unavailable = Vec::new();
        for candidate in &candidates {
            if Self::lock(&self.ejected).contains(&candidate.serial) {
                continue;
            }
            let existing = Self::lock(&self.open).get(&candidate.serial).cloned();
            let storage = match existing {
                Some(storage) => storage,
                None => match open_mtp(candidate.location_id, stop_camera_daemon) {
                    Ok(storage) => {
                        let storage = Arc::new(storage);
                        Self::lock(&self.open).insert(candidate.serial.clone(), storage.clone());
                        storage
                    }
                    Err(e) => {
                        unavailable.push(Unavailable {
                            serial: candidate.serial.clone(),
                            product: candidate.product.clone(),
                            reason: match e {
                                Error::MtpBusy
                                    if stop_camera_daemon || !cfg!(target_os = "macos") =>
                                {
                                    BUSY.to_owned()
                                }
                                Error::MtpBusy => BUSY_CAMERA.to_owned(),
                                Error::MtpPermission => PERMISSION_DENIED.to_owned(),
                                other => other.to_string(),
                            },
                        });
                        continue;
                    }
                },
            };
            devices.push(mtp_device(&candidate.serial, storage));
        }
        (devices, unavailable)
    }

    /// The open Kindle with this serial, without touching USB.
    pub fn get(&self, serial: &DeviceSerial) -> Option<KindleDevice> {
        Self::lock(&self.open)
            .get(serial)
            .cloned()
            .map(|storage| mtp_device(serial, storage))
    }

    /// Closes the connection so the Kindle can be unplugged, and leaves it
    /// closed until it is.
    pub fn eject(&self, serial: &DeviceSerial) -> Result<()> {
        Self::lock(&self.ejected).insert(serial.clone());
        // Taken out first, so closing it doesn't keep other Kindles waiting.
        let storage = Self::lock(&self.open).remove(serial);
        if let Some(storage) = storage {
            // Other holders finish their operation first; the session closes
            // when the last one lets go.
            if let Ok(storage) = Arc::try_unwrap(storage) {
                storage.close()?;
            }
        }
        Ok(())
    }
}

fn mtp_device(serial: &DeviceSerial, storage: Arc<MtpStorage>) -> KindleDevice {
    let identity = storage.identity().clone();
    let product = (!identity.model.is_empty()).then(|| identity.model.clone());
    // Key by the candidate's USB serial so `KindleDevice::address` always matches
    // `Connections::open` and `Connections::ejected`, even if a platform
    // backend (such as Windows WPD) formats `device_info().serial_number`
    // differently.
    let device_serial = if serial.as_str().is_empty() {
        identity.serial
    } else {
        serial.clone()
    };
    KindleDevice::new(
        storage,
        DeviceAddress::Mtp(serial.clone()),
        device_serial,
        identity.device_version,
        product.as_deref(),
    )
}

fn open_mtp(location_id: u64, stop_camera_daemon: bool) -> Result<MtpStorage> {
    match MtpStorage::open_at(location_id) {
        Err(Error::MtpBusy) if stop_camera_daemon && cfg!(target_os = "macos") => {
            // ptpcamerad claims MTP devices as they connect, and launchd
            // restarts it on demand, so stop it and open straight away; mtp-rs
            // documents the same workaround.
            for _ in 0..10 {
                stop_ptpcamerad();
                std::thread::sleep(std::time::Duration::from_millis(150));
                match MtpStorage::open_at(location_id) {
                    Err(Error::MtpBusy) => {}
                    other => return other,
                }
            }
            Err(Error::MtpBusy)
        }
        other => other,
    }
}

/// Stops macOS's photo import daemon, which runs as the user. It restarts the
/// next time something needs it.
#[cfg(target_os = "macos")]
fn stop_ptpcamerad() {
    let _ = std::process::Command::new("/usr/bin/pkill")
        .args(["-x", "ptpcamerad"])
        .status();
}

#[cfg(not(target_os = "macos"))]
fn stop_ptpcamerad() {}

/// The model to show for a Kindle, from its serial or what USB calls it.
pub fn model_for(serial: &DeviceSerial, product: Option<&str>) -> (models::Model, String) {
    if let Some(model) = models::from_serial(serial) {
        return (model, model.name.to_owned());
    }
    let name = product
        .filter(|p| p.to_lowercase().contains("kindle"))
        .unwrap_or("Kindle")
        .to_owned();
    (models::UNKNOWN, name)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use parallax_device::Transport;

    use super::*;

    #[test]
    fn a_kindle_is_another_if_both_serials_are_known_and_differ() {
        let [one, two, fallback] = ["G1", "G2", "kindle-Kindle"].map(DeviceSerial::from);
        assert!(same_kindle(&one, &one, &fallback));
        assert!(!same_kindle(&one, &two, &fallback));
        assert!(same_kindle(&one, &fallback, &fallback));
        assert!(same_kindle(&fallback, &two, &fallback));

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Kindle");
        std::fs::create_dir_all(root.join("documents")).unwrap();
        std::fs::create_dir_all(root.join("system")).unwrap();
        assert!(is_still(&root, &"G1".into()));
        std::fs::remove_dir_all(&root).unwrap();
        assert!(!is_still(&root, &"G1".into()));
    }

    #[test]
    fn recognises_kindle_drives() {
        let dir = tempfile::tempdir().unwrap();
        let kindle = dir.path().join("Kindle");
        fs::create_dir_all(kindle.join("documents")).unwrap();
        fs::create_dir_all(kindle.join("system")).unwrap();
        let other = dir.path().join("BACKUP");
        fs::create_dir_all(other.join("documents")).unwrap();
        fs::create_dir_all(other.join("system")).unwrap();
        let usb = dir.path().join("USB");
        fs::create_dir_all(usb.join("documents")).unwrap();

        assert!(is_kindle_drive(&kindle, false));
        assert!(!is_kindle_drive(&other, false));
        assert!(is_kindle_drive(&other, true));
        assert!(is_kindle_drive_named(&other, Some("Kindle"), false));
        assert!(is_kindle_drive_named(&other, Some("KINDLE"), false));
        assert!(!is_kindle_drive_named(&other, Some("BACKUP"), false));
        assert!(!is_kindle_drive(&usb, true));
    }

    #[test]
    fn drives_in_volumes_uses_volume_label() {
        let dir = tempfile::tempdir().unwrap();
        let mount = dir.path().join("DRIVE_E");
        fs::create_dir_all(mount.join("documents")).unwrap();
        fs::create_dir_all(mount.join("system")).unwrap();
        fs::write(mount.join("system/version.txt"), "Kindle 5.16.2\n").unwrap();

        let volumes = [Volume {
            mount: mount.clone(),
            label: Some("Kindle".to_owned()),
        }];
        let found = drives_in_volumes(&volumes);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].address(), &DeviceAddress::Drive(mount));
        assert_eq!(found[0].info().firmware, "Kindle 5.16.2");
        if found[0].serial().as_str().starts_with("kindle-") {
            assert_eq!(found[0].serial(), &fallback_serial(&volumes[0].mount));
        }
    }

    #[test]
    fn open_drive_works_directly_on_custom_path() {
        let dir = tempfile::tempdir().unwrap();
        let custom = dir.path().join("E_DRIVE");
        fs::create_dir_all(custom.join("documents")).unwrap();
        fs::create_dir_all(custom.join("system")).unwrap();
        fs::write(custom.join("system/version.txt"), "Kindle 5.15.1\n").unwrap();

        let device = open_drive(&custom).unwrap();
        assert_eq!(device.address(), &DeviceAddress::from(custom.as_path()));
        assert_eq!(device.transport(), Transport::Drive);
        assert_eq!(device.info().firmware, "Kindle 5.15.1");
        if device.serial().as_str().starts_with("kindle-") {
            assert_eq!(device.serial(), &fallback_serial(&custom));
        }

        let missing = dir.path().join("NotAKindle");
        fs::create_dir_all(missing.join("documents")).unwrap();
        assert!(matches!(open_drive(&missing), Err(Error::NotAKindle(_))));
    }

    #[test]
    fn shared_labels_and_a_single_usb_candidate_do_not_share_an_identity() {
        let dir = tempfile::tempdir().unwrap();
        let volumes = ["first", "second"].map(|name| {
            let mount = dir.path().join(name);
            fs::create_dir_all(mount.join("documents")).unwrap();
            fs::create_dir_all(mount.join("system")).unwrap();
            Volume {
                mount,
                label: Some("Kindle".to_owned()),
            }
        });
        let usb = [UsbKindle {
            serial: Some("real-usb-serial".into()),
            product_id: 0,
            product: None,
        }];
        let found = drives_for_usb(&volumes, &usb);
        assert_eq!(found.len(), 2);
        assert_ne!(found[0].serial(), found[1].serial());
        assert!(
            found
                .iter()
                .all(|device| device.serial().as_str().starts_with("kindle-"))
        );
    }

    #[test]
    fn models_fall_back_to_usb_name() {
        assert_eq!(
            model_for(&"G003H20000000000".into(), None).1,
            "Kindle Colorsoft"
        );
        assert_eq!(
            model_for(&"XYZ".into(), Some("Kindle Paperwhite Signature Edition")).1,
            "Kindle Paperwhite Signature Edition"
        );
        assert_eq!(model_for(&"XYZ".into(), Some("MTP Device")).1, "Kindle");
    }
}
