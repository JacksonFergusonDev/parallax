//! The device at a mount.

use std::path::Path;

use parallax_device_kindle::KindleDevice;
use parallax_device_kobo::KoboDevice;

use crate::error::{CmdResult, err};
use crate::kindle::{self, Kindles};

/// A connected device. The two work too differently to share more than this:
/// commands that take either match on it.
pub enum Connected {
    Kobo(KoboDevice),
    Kindle(KindleDevice),
}

impl Connected {
    /// Opens the device at `mount`, a drive or a Kindle's `mtp:` key. Anything
    /// that isn't a Kindle has to be a Kobo.
    pub fn open(kindles: &Kindles, mount: &Path) -> CmdResult<Self> {
        if let Some(kindle) = kindle::open(kindles, mount) {
            return Ok(Self::Kindle(kindle));
        }
        KoboDevice::open(mount).map(Self::Kobo).map_err(err)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn a_mount_is_a_kindle_a_kobo_or_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let mount = dir.path().join("KINDLE");
        fs::create_dir_all(mount.join("documents")).unwrap();
        fs::create_dir_all(mount.join("system")).unwrap();
        let kindles = Kindles::default();
        let open = |mount: &Path| Connected::open(&kindles, mount);
        assert!(matches!(open(&mount), Ok(Connected::Kindle(_))));

        // A Kobo can hold folders with those names too.
        fs::create_dir(mount.join(".kobo")).unwrap();
        fs::write(
            mount.join(".kobo/version"),
            "N0000000000000,4.1.15,4.45.23697,4.1.15,4.1.15,00000000-0000-0000-0000-000000000388",
        )
        .unwrap();
        assert!(matches!(open(&mount), Ok(Connected::Kobo(_))));

        let other = open(dir.path()).err().unwrap();
        assert!(
            other.ends_with("is not a Kobo (no .kobo/version)"),
            "{other}"
        );
        assert!(open(Path::new("mtp:unplugged")).is_err());
    }
}
