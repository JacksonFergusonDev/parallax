//! The device at a mount, one operation at a time.
//!
//! Every command that opens a device does it here, in that device's turn, so
//! two never overlap: a Kobo's database is read without locks, which is only
//! sound while nothing writes to it, and ejecting mustn't cut a copy short. A
//! second operation waits. Where a turn comes among the app's other locks is
//! in [`shared_library`](crate::shared_library).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError};

use parallax_device::{DeviceAddress, DeviceInfo, DeviceSerial};
use parallax_device_kindle::KindleDevice;
use parallax_device_kobo::KoboDevice;

use crate::error::{CmdResult, err};
use crate::kindle::{self, Kindles};

const KOBO_ONLY: &str = "This only works with a Kobo, and the connected device is a Kindle.";

/// A connected device. The two work too differently to share more than this:
/// commands that take either match on it.
pub enum Connected {
    Kobo(KoboDevice),
    Kindle(KindleDevice),
}

impl Connected {
    /// Opens the device at `mount`. A drive that isn't a Kindle has to be a Kobo.
    fn open(kindles: &Kindles, mount: &DeviceAddress) -> CmdResult<Self> {
        if let Some(kindle) = kindle::open(kindles, mount) {
            return Ok(Self::Kindle(kindle));
        }
        open_kobo(mount).map(Self::Kobo)
    }

    fn serial(&self) -> &DeviceSerial {
        match self {
            Self::Kobo(kobo) => &kobo.version().serial,
            Self::Kindle(kindle) => kindle.serial(),
        }
    }
}

fn open_kobo(address: &DeviceAddress) -> CmdResult<KoboDevice> {
    match address {
        DeviceAddress::Drive(mount) => KoboDevice::open(mount).map_err(err),
        DeviceAddress::Mtp(_) => {
            Err("That Kindle isn't connected any more. Plug it in and try again.".into())
        }
    }
}

/// Connected devices, and whose turn it is on each.
#[derive(Default)]
pub struct Devices {
    pub kindles: Kindles,
    turns: Mutex<HashMap<DeviceAddress, Arc<Turn>>>,
}

#[derive(Default)]
struct Turn {
    /// Held for as long as an operation uses the device.
    running: Mutex<()>,
    /// What the device last said about itself, for while it's busy.
    seen: Mutex<Option<DeviceInfo>>,
}

/// A panic mid-operation ends its turn. Each operation opens the device
/// afresh, so nothing it left in memory is carried over.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Devices {
    fn turn(&self, mount: &DeviceAddress) -> Arc<Turn> {
        lock(&self.turns).entry(mount.clone()).or_default().clone()
    }

    /// Waits for the device at `mount` to be free, opens it and keeps it for
    /// `work`. Another device can take the same mount meanwhile, and what you
    /// chose for the first isn't meant for it, so that's refused. Call it where
    /// waiting is fine, never while holding the library.
    pub fn with<T>(
        &self,
        mount: &DeviceAddress,
        work: impl FnOnce(Connected) -> CmdResult<T>,
    ) -> CmdResult<T> {
        // Only says which device it is, so it can be asked while it's busy. Not
        // kept: a Kindle's connection closes once nothing else has it.
        let meant = Connected::open(&self.kindles, mount)?.serial().clone();
        let turn = self.turn(mount);
        let _running = lock(&turn.running);
        let device = Connected::open(&self.kindles, mount)?;
        if *device.serial() != meant {
            return Err(
                "A different device was connected before this could start. Nothing on it was changed. Check it's the one you want, then try again."
                    .into(),
            );
        }
        work(device)
    }

    /// [`Devices::with`] for what only a Kobo can do.
    pub fn with_kobo<T>(
        &self,
        mount: &DeviceAddress,
        work: impl FnOnce(&KoboDevice) -> CmdResult<T>,
    ) -> CmdResult<T> {
        self.with(mount, |device| match device {
            Connected::Kobo(kobo) => work(&kobo),
            Connected::Kindle(_) => Err(KOBO_ONLY.into()),
        })
    }

    /// [`Devices::with_kobo`] for work that can do without one, as it does when
    /// the device is a Kindle.
    pub fn with_any_kobo<T>(
        &self,
        mount: Option<&DeviceAddress>,
        work: impl FnOnce(Option<&KoboDevice>) -> CmdResult<T>,
    ) -> CmdResult<T> {
        match mount {
            Some(mount) => self.with(mount, |device| match device {
                Connected::Kobo(kobo) => work(Some(&kobo)),
                Connected::Kindle(_) => work(None),
            }),
            None => work(None),
        }
    }

    /// Every connected device, without waiting for any. One that's busy is
    /// described as it last was rather than read halfway through a change, and
    /// one that's new at a busy mount is left out until that's free.
    pub fn list(&self, free_from_photos: bool) -> Vec<DeviceInfo> {
        let mut found: Vec<DeviceInfo> = KoboDevice::detect_mounted()
            .iter()
            .filter_map(|kobo| {
                self.describe(&kobo.mount().into(), &kobo.version().serial, || kobo.info())
            })
            .collect();
        // Nothing is read from a Kindle that's already open.
        found.extend(kindle::detect(&self.kindles, free_from_photos));
        found
    }

    fn describe(
        &self,
        mount: &DeviceAddress,
        serial: &DeviceSerial,
        read: impl FnOnce() -> DeviceInfo,
    ) -> Option<DeviceInfo> {
        let turn = self.turn(mount);
        let _running = match turn.running.try_lock() {
            Ok(running) => running,
            Err(TryLockError::Poisoned(error)) => error.into_inner(),
            Err(TryLockError::WouldBlock) => {
                return lock(&turn.seen)
                    .clone()
                    .filter(|info| info.serial == *serial);
            }
        };
        let info = read();
        *lock(&turn.seen) = Some(info.clone());
        Some(info)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    use super::*;

    fn kobo(mount: &Path) {
        kobo_with_serial(mount, "N0000000000000");
    }

    fn kobo_with_serial(mount: &Path, serial: &str) {
        fs::create_dir_all(mount.join(".kobo")).unwrap();
        fs::write(
            mount.join(".kobo/version"),
            format!(
                "{serial},4.1.15,4.45.23697,4.1.15,4.1.15,00000000-0000-0000-0000-000000000388"
            ),
        )
        .unwrap();
    }

    #[test]
    fn a_mount_is_a_kindle_a_kobo_or_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let mount = dir.path().join("KINDLE");
        fs::create_dir_all(mount.join("documents")).unwrap();
        fs::create_dir_all(mount.join("system")).unwrap();
        let devices = Devices::default();
        let open = |mount: &Path| devices.with(&mount.into(), Ok);
        assert!(matches!(open(&mount), Ok(Connected::Kindle(_))));
        let address = DeviceAddress::from(mount.as_path());
        assert_eq!(
            devices.with_kobo(&address, |_| Ok(())),
            Err(KOBO_ONLY.to_owned())
        );
        let without = devices.with_any_kobo(Some(&address), |kobo| Ok(kobo.is_none()));
        assert_eq!(without, Ok(true));

        // A Kobo can hold folders with those names too.
        kobo(&mount);
        assert!(matches!(open(&mount), Ok(Connected::Kobo(_))));

        let other = open(dir.path()).err().unwrap();
        assert!(
            other.ends_with("is not a Kobo (no .kobo/version)"),
            "{other}"
        );
        let unplugged = devices
            .with(&DeviceAddress::from("mtp:unplugged".to_owned()), Ok)
            .err()
            .unwrap();
        assert!(
            unplugged.contains("isn't connected any more"),
            "{unplugged}"
        );
    }

    #[test]
    fn one_device_does_one_thing_at_a_time_and_others_carry_on() {
        let dir = tempfile::tempdir().unwrap();
        let (one, other) = (dir.path().join("one"), dir.path().join("other"));
        kobo(&one);
        kobo(&other);
        let devices = Devices::default();
        let events = Mutex::new(Vec::new());
        let note = |event| events.lock().unwrap().push(event);
        let (started, has_started) = mpsc::channel();
        let (finish, may_finish) = mpsc::channel::<()>();
        thread::scope(|s| {
            let (devices, one, note) = (&devices, &one, &note);
            s.spawn(move || {
                devices.with_kobo(&one.as_path().into(), |_| {
                    note("copy starts");
                    started.send(()).unwrap();
                    may_finish.recv().unwrap();
                    note("copy ends");
                    Ok(())
                })
            });
            has_started.recv().unwrap();
            let eject = s.spawn(move || {
                devices.with(&one.as_path().into(), |_| {
                    note("eject");
                    Ok(())
                })
            });
            devices
                .with_kobo(&other.as_path().into(), |_| {
                    note("other device");
                    Ok(())
                })
                .unwrap();
            // The map, the copy and the eject each hold the turn, so the eject
            // has asked for it.
            while Arc::strong_count(&lock(&devices.turns)[&one.as_path().into()]) < 3 {
                thread::yield_now();
            }
            finish.send(()).unwrap();
            eject.join().unwrap().unwrap();
        });
        assert_eq!(
            events.into_inner().unwrap(),
            ["copy starts", "other device", "copy ends", "eject"]
        );
    }

    #[test]
    fn a_busy_device_is_described_as_it_last_was() {
        // Listing that waited would wait for this very thread.
        let (done, is_done) = mpsc::channel();
        let listing = thread::spawn(move || {
            describe_while_busy();
            let _ = done.send(());
        });
        let waited = is_done.recv_timeout(Duration::from_mins(1));
        assert_ne!(waited, Err(mpsc::RecvTimeoutError::Timeout), "it waited");
        listing.join().unwrap();
    }

    fn describe_while_busy() {
        let dir = tempfile::tempdir().unwrap();
        kobo(dir.path());
        let devices = Devices::default();
        let device = KoboDevice::open(dir.path()).unwrap();
        let serial = device.version().serial.clone();
        let seen = devices.describe(&dir.path().into(), &serial, || device.info());
        let seen = seen.unwrap();
        let busy = devices
            .with_kobo(&dir.path().into(), |_| {
                Ok(devices.describe(&dir.path().into(), &serial, || panic!("read while busy")))
            })
            .unwrap();
        let busy = busy.unwrap();
        assert_eq!(busy.serial, seen.serial);
        assert_eq!(busy.mount, seen.mount);

        // Another device at a busy mount isn't waited for either.
        let other = devices.with_kobo(&dir.path().into(), |_| {
            Ok(
                devices.describe(&dir.path().into(), &"N0000000000009".into(), || {
                    panic!("read while busy")
                }),
            )
        });
        assert!(other.unwrap().is_none());
    }

    #[test]
    fn what_was_meant_for_one_device_is_not_done_to_the_next_at_its_mount() {
        let dir = tempfile::tempdir().unwrap();
        kobo(dir.path());
        let devices = Devices::default();
        thread::scope(|s| {
            let (started, has_started) = mpsc::channel();
            let (finish, may_finish) = mpsc::channel::<()>();
            let (devices, mount) = (&devices, dir.path());
            s.spawn(move || {
                devices.with_kobo(&mount.into(), |_| {
                    started.send(()).unwrap();
                    may_finish.recv().unwrap();
                    Ok(())
                })
            });
            has_started.recv().unwrap();
            let send = s.spawn(move || devices.with(&mount.into(), |_| Ok(())));
            let layout = s.spawn(move || devices.with_kobo(&mount.into(), |_| Ok(())));
            // Both know which device they're for by the time they ask for a turn.
            while Arc::strong_count(&lock(&devices.turns)[&mount.into()]) < 4 {
                thread::yield_now();
            }
            kobo_with_serial(mount, "N0000000000009");
            finish.send(()).unwrap();
            for queued in [send, layout] {
                let refused = queued.join().unwrap().unwrap_err();
                assert!(refused.starts_with("A different device"), "{refused}");
            }
        });
        assert_eq!(devices.with(&dir.path().into(), |_| Ok(1)), Ok(1));
    }

    #[test]
    fn a_panic_ends_its_turn() {
        let dir = tempfile::tempdir().unwrap();
        kobo(dir.path());
        let devices = Devices::default();
        let panicked = thread::scope(|s| {
            s.spawn(|| {
                devices.with_kobo(&dir.path().into(), |_| -> CmdResult<()> {
                    panic!("mid-copy")
                })
            })
            .join()
        });
        assert!(panicked.is_err());
        assert_eq!(devices.with_kobo(&dir.path().into(), |_| Ok(1)), Ok(1));
    }
}
