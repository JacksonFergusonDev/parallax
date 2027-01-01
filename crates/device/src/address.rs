use std::fmt;
use std::path::{Path, PathBuf};

use parallax_types::DeviceSerial;
use serde::{Deserialize, Serialize};

const MTP_PREFIX: &str = "mtp:";

/// Where to reach a connected device. Written as text it's the mount point, or
/// `mtp:` and the serial number for a device that isn't a drive.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub enum DeviceAddress {
    /// Where its storage is mounted on this computer.
    Drive(PathBuf),
    /// An MTP device, which has no mount point.
    Mtp(DeviceSerial),
}

impl fmt::Display for DeviceAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Drive(mount) => mount.display().fmt(f),
            Self::Mtp(serial) => write!(f, "{MTP_PREFIX}{serial}"),
        }
    }
}

impl From<String> for DeviceAddress {
    fn from(text: String) -> Self {
        match text.strip_prefix(MTP_PREFIX) {
            Some(serial) => Self::Mtp(serial.into()),
            None => Self::Drive(text.into()),
        }
    }
}

impl From<DeviceAddress> for String {
    fn from(address: DeviceAddress) -> Self {
        address.to_string()
    }
}

impl From<&Path> for DeviceAddress {
    fn from(mount: &Path) -> Self {
        Self::Drive(mount.to_path_buf())
    }
}

// As it's sent: text. Derived, this would describe the variants.
#[cfg(feature = "bindings")]
impl specta::Type for DeviceAddress {
    fn definition(types: &mut specta::Types) -> specta::datatype::DataType {
        /// Where to reach a connected device: its mount point, or `mtp:` and
        /// its serial number.
        #[derive(Serialize, specta::Type)]
        #[serde(transparent, rename = "DeviceAddress")]
        struct Text(String);

        Text::definition(types)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_reads_back_as_it_was_written() {
        for (text, address) in [
            (
                "/Volumes/KOBOeReader",
                DeviceAddress::Drive("/Volumes/KOBOeReader".into()),
            ),
            (r"E:\", DeviceAddress::Drive(r"E:\".into())),
            ("mtp:G000", DeviceAddress::Mtp("G000".into())),
        ] {
            assert_eq!(DeviceAddress::from(text.to_owned()), address);
            assert_eq!(address.to_string(), text);
        }
    }
}
