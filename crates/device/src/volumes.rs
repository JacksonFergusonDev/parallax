//! Cross-platform enumeration, free-space queries, and safe ejection for
//! mounted volumes (USB mass-storage e-readers).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// A mounted filesystem volume that may hold an e-reader.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Volume {
    pub mount: PathBuf,
    pub label: Option<String>,
}

/// Lists mounted removable (and candidate external) volumes on this computer,
/// sorted by mount path.
pub fn mounted_volumes() -> Vec<Volume> {
    platform::mounted_volumes()
}

/// Lists immediate non-symlink directory children of `root`, sorted by mount
/// path. Used on macOS (`/Volumes`) and in tests with temporary directories.
pub fn volumes_in_dir(root: &Path) -> Vec<Volume> {
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut volumes = Vec::new();
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        // `DirEntry::file_type` does not follow symlinks, so `is_dir()` skips
        // both files and directory symlinks such as `/Volumes/Macintosh HD -> /`.
        if !file_type.is_dir() {
            continue;
        }
        let label = entry.file_name().to_string_lossy().into_owned();
        volumes.push(Volume {
            mount: entry.path(),
            label: Some(label),
        });
    }
    volumes.sort_by(|a, b| a.mount.cmp(&b.mount));
    volumes
}

/// Bytes available to non-privileged callers on the filesystem containing
/// `path`.
pub fn available_space(path: &Path) -> io::Result<u64> {
    if !path.exists() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("path does not exist: {}", path.display()),
        ));
    }
    fs4::available_space(path)
}

/// Safely unmounts and ejects the volume mounted at `mount`.
pub fn eject_volume(mount: &Path) -> io::Result<()> {
    platform::eject_volume(mount)
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn command_error_message(command: &str, output: &std::process::Output) -> String {
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    if !stderr.is_empty() {
        return stderr;
    }
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if !stdout.is_empty() {
        return stdout;
    }
    format!("{command} failed with status {}", output.status)
}

#[cfg(any(target_os = "linux", test))]
fn is_octal_digit(b: u8) -> bool {
    (b'0'..=b'7').contains(&b)
}

/// Unescapes `/proc/self/mounts` octal escape sequences (`\040`, `\011`,
/// `\012`, `\134`, `\043`, etc.) into raw bytes.
#[cfg(any(target_os = "linux", test))]
fn unescape_proc_mount_bytes(field: &str) -> Vec<u8> {
    let bytes = field.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\'
            && i + 3 < bytes.len()
            && is_octal_digit(bytes[i + 1])
            && is_octal_digit(bytes[i + 2])
            && is_octal_digit(bytes[i + 3])
        {
            let value = u16::from(bytes[i + 1] - b'0') * 64
                + u16::from(bytes[i + 2] - b'0') * 8
                + u16::from(bytes[i + 3] - b'0');
            if let Ok(byte) = u8::try_from(value) {
                out.push(byte);
                i += 4;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

#[cfg(any(target_os = "linux", test))]
fn bytes_to_path_buf(bytes: Vec<u8>) -> PathBuf {
    #[cfg(unix)]
    {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;
        PathBuf::from(OsString::from_vec(bytes))
    }
    #[cfg(not(unix))]
    {
        let text = String::from_utf8(bytes)
            .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned());
        PathBuf::from(text)
    }
}

/// Parses `/proc/self/mounts` into `(source, mount_point, fstype)` tuples,
/// unescaping kernel octal escapes.
#[cfg(any(target_os = "linux", test))]
fn parse_proc_mounts(contents: &str) -> Vec<(String, PathBuf, String)> {
    let mut out = Vec::new();
    for line in contents.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut fields = trimmed.split_ascii_whitespace();
        let (Some(raw_source), Some(raw_mount), Some(raw_fstype)) =
            (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let source = String::from_utf8_lossy(&unescape_proc_mount_bytes(raw_source)).into_owned();
        let mount = bytes_to_path_buf(unescape_proc_mount_bytes(raw_mount));
        let fstype = String::from_utf8_lossy(&unescape_proc_mount_bytes(raw_fstype)).into_owned();
        out.push((source, mount, fstype));
    }
    out
}

/// Whether a `/proc/self/mounts` entry could be a removable/external volume.
#[cfg(any(target_os = "linux", test))]
fn is_candidate_linux_mount(source: &str, mount: &Path, fstype: &str) -> bool {
    if !source.starts_with("/dev/") {
        return false;
    }
    if source.starts_with("/dev/loop") || source.starts_with("/dev/zram") {
        return false;
    }
    if fstype == "squashfs" {
        return false;
    }
    if matches!(
        mount.to_str(),
        Some("/" | "/boot" | "/home" | "/var" | "/usr" | "/tmp" | "/etc" | "/opt")
    ) {
        return false;
    }
    if mount.starts_with("/boot") || mount.starts_with("/snap") || mount.starts_with("/nix") {
        return false;
    }
    true
}

#[cfg(any(target_os = "linux", test))]
fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Unescapes udev `\xNN` hex sequences used in `/dev/disk/by-label/` symlink
/// names.
#[cfg(any(target_os = "linux", test))]
fn unescape_udev_label(name: &str) -> String {
    let bytes = name.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\'
            && i + 3 < bytes.len()
            && bytes[i + 1] == b'x'
            && let (Some(hi), Some(lo)) = (hex_nibble(bytes[i + 2]), hex_nibble(bytes[i + 3]))
        {
            out.push((hi << 4) | lo);
            i += 4;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Extracts an uppercase Windows drive letter byte (`b'A'..=b'Z'`) from a mount
/// path such as `E:\`, `e:`, or `\\?\E:\`.
#[cfg(any(windows, test))]
pub(crate) fn parse_windows_drive_letter(mount: &Path) -> Option<u8> {
    let raw = mount.to_string_lossy();
    let rest = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    let bytes = rest.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        Some(bytes[0].to_ascii_uppercase())
    } else {
        None
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use std::io;
    use std::path::Path;
    use std::process::Command;

    use super::{Volume, command_error_message, volumes_in_dir};

    pub fn mounted_volumes() -> Vec<Volume> {
        volumes_in_dir(Path::new("/Volumes"))
    }

    pub fn eject_volume(mount: &Path) -> io::Result<()> {
        let out = Command::new("/usr/sbin/diskutil")
            .arg("eject")
            .arg(mount)
            .output()?;
        if out.status.success() {
            Ok(())
        } else {
            Err(io::Error::other(command_error_message(
                "diskutil eject",
                &out,
            )))
        }
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use std::collections::{HashMap, HashSet};
    use std::fs;
    use std::io;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use super::{
        Volume, command_error_message, is_candidate_linux_mount, parse_proc_mounts,
        unescape_udev_label,
    };

    fn disk_labels_by_device() -> HashMap<PathBuf, String> {
        let mut labels = HashMap::new();
        let Ok(entries) = fs::read_dir("/dev/disk/by-label") else {
            return labels;
        };
        for entry in entries.flatten() {
            let Ok(target) = fs::canonicalize(entry.path()) else {
                continue;
            };
            let label = unescape_udev_label(&entry.file_name().to_string_lossy());
            if !label.is_empty() {
                labels.insert(target, label);
            }
        }
        labels
    }

    pub fn mounted_volumes() -> Vec<Volume> {
        let Ok(contents) = fs::read_to_string("/proc/self/mounts") else {
            return Vec::new();
        };
        let labels = disk_labels_by_device();
        let mut seen = HashSet::new();
        let mut volumes = Vec::new();
        for (source, mount, fstype) in parse_proc_mounts(&contents) {
            if !is_candidate_linux_mount(&source, &mount, &fstype) {
                continue;
            }
            if !seen.insert(mount.clone()) {
                continue;
            }
            let canonical_dev =
                fs::canonicalize(&source).unwrap_or_else(|_| PathBuf::from(&source));
            let label = labels.get(&canonical_dev).cloned().or_else(|| {
                mount
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
            });
            volumes.push(Volume { mount, label });
        }
        volumes.sort_by(|a, b| a.mount.cmp(&b.mount));
        volumes
    }

    fn device_for_mount(mount: &Path) -> Option<String> {
        let contents = fs::read_to_string("/proc/self/mounts").ok()?;
        let entries = parse_proc_mounts(&contents);
        if let Some((source, _, _)) = entries
            .iter()
            .rev()
            .find(|(source, entry_mount, _)| source.starts_with("/dev/") && entry_mount == mount)
        {
            return Some(source.clone());
        }
        let canonical = fs::canonicalize(mount).ok()?;
        entries
            .into_iter()
            .rev()
            .find(|(source, entry_mount, _)| {
                source.starts_with("/dev/")
                    && fs::canonicalize(entry_mount).ok().as_deref() == Some(canonical.as_path())
            })
            .map(|(source, _, _)| source)
    }

    pub fn eject_volume(mount: &Path) -> io::Result<()> {
        if let Some(device) = device_for_mount(mount) {
            match Command::new("udisksctl")
                .args(["unmount", "-b", &device])
                .output()
            {
                Ok(out) if out.status.success() => {
                    // Powering off completes safe removal for USB mass-storage
                    // readers; treat failure as best-effort since the volume is
                    // already cleanly unmounted.
                    let _ = Command::new("udisksctl")
                        .args(["power-off", "-b", &device])
                        .output();
                    return Ok(());
                }
                Ok(out) => {
                    return Err(io::Error::other(command_error_message(
                        "udisksctl unmount",
                        &out,
                    )));
                }
                Err(err) if err.kind() == io::ErrorKind::NotFound => {}
                Err(err) => return Err(err),
            }
        }

        match Command::new("gio")
            .args(["mount", "-e"])
            .arg(mount)
            .output()
        {
            Ok(out) if out.status.success() => return Ok(()),
            Ok(_) => {
                match Command::new("gio")
                    .args(["mount", "-u"])
                    .arg(mount)
                    .output()
                {
                    Ok(out) if out.status.success() => return Ok(()),
                    Ok(_) => {}
                    Err(err) if err.kind() == io::ErrorKind::NotFound => {}
                    Err(err) => return Err(err),
                }
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(err),
        }

        let out = Command::new("umount").arg(mount).output()?;
        if out.status.success() {
            Ok(())
        } else {
            Err(io::Error::other(command_error_message("umount", &out)))
        }
    }
}

#[cfg(windows)]
mod platform {
    use std::io;
    use std::path::Path;

    use super::Volume;

    pub fn mounted_volumes() -> Vec<Volume> {
        crate::win_volume::mounted_volumes()
    }

    pub fn eject_volume(mount: &Path) -> io::Result<()> {
        crate::win_volume::eject_volume(mount)
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
mod platform {
    use std::io;
    use std::path::Path;

    use super::Volume;

    pub fn mounted_volumes() -> Vec<Volume> {
        Vec::new()
    }

    pub fn eject_volume(_mount: &Path) -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "ejecting volumes is not supported on this platform",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unescapes_proc_mount_octal_sequences() {
        assert_eq!(
            unescape_proc_mount_bytes(r"/media/user/My\040Kobo\011Drive\012Line\134Slash\043Hash"),
            b"/media/user/My Kobo\tDrive\nLine\\Slash#Hash"
        );
        // Incomplete or out-of-range octal escapes stay literal.
        assert_eq!(
            unescape_proc_mount_bytes(r"/mnt/plain\999\777\04"),
            b"/mnt/plain\\999\\777\\04"
        );
    }

    #[test]
    fn unescapes_udev_hex_labels() {
        assert_eq!(unescape_udev_label(r"KOBO\x20eReader"), "KOBO eReader");
        assert_eq!(
            unescape_udev_label(r"Books\x2f2026\x5cVol1"),
            r"Books/2026\Vol1"
        );
        assert_eq!(unescape_udev_label(r"Caf\xc3\xa9"), "Café");
        assert_eq!(unescape_udev_label(r"literal\xZZ\x2"), r"literal\xZZ\x2");
    }

    #[test]
    fn parses_and_filters_proc_mounts() {
        let sample = "\
# comment line
sysfs /sys sysfs rw,nosuid,nodev,noexec,relatime 0 0
proc /proc proc rw,nosuid,nodev,noexec,relatime 0 0
/dev/nvme0n1p2 / ext4 rw,relatime 0 0
/dev/nvme0n1p1 /boot/efi vfat rw,relatime 0 0
/dev/nvme0n1p3 /boot ext4 rw,relatime 0 0
/dev/nvme0n1p4 /home ext4 rw,relatime 0 0
/dev/nvme0n1p5 /var ext4 rw,relatime 0 0
/dev/nvme0n1p6 /usr ext4 rw,relatime 0 0
/dev/nvme0n1p7 /tmp ext4 rw,relatime 0 0
/dev/nvme0n1p8 /etc ext4 rw,relatime 0 0
/dev/nvme0n1p9 /opt ext4 rw,relatime 0 0
/dev/loop0 /snap/core22/123 squashfs ro,nodev,relatime 0 0
/dev/sda9 /snap/other ext4 ro 0 0
/dev/sda10 /nix/store ext4 ro 0 0
/dev/zram0 /mnt/zram ext4 rw 0 0
/dev/sdb2 /mnt/sq squashfs ro 0 0
/dev/sdb1 /run/media/alice/KOBO\\040eReader vfat rw,nosuid,nodev 0 0
/dev/sdc1 /media/alice/Kindle\\0431 vfat rw 0 0
/dev/sdd1 /var/run/media/alice/Libra vfat rw 0 0
";

        let parsed = parse_proc_mounts(sample);
        assert_eq!(parsed.len(), 19);

        let candidates: Vec<_> = parsed
            .into_iter()
            .filter(|(source, mount, fstype)| is_candidate_linux_mount(source, mount, fstype))
            .collect();

        assert_eq!(
            candidates,
            vec![
                (
                    "/dev/sdb1".to_owned(),
                    PathBuf::from("/run/media/alice/KOBO eReader"),
                    "vfat".to_owned(),
                ),
                (
                    "/dev/sdc1".to_owned(),
                    PathBuf::from("/media/alice/Kindle#1"),
                    "vfat".to_owned(),
                ),
                (
                    "/dev/sdd1".to_owned(),
                    PathBuf::from("/var/run/media/alice/Libra"),
                    "vfat".to_owned(),
                ),
            ]
        );
    }

    #[test]
    fn volumes_in_dir_lists_only_real_directories_sorted() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("KOBOeReader")).unwrap();
        fs::create_dir(dir.path().join("Alpha")).unwrap();
        fs::write(dir.path().join("not-a-dir.txt"), b"hello").unwrap();

        #[cfg(unix)]
        {
            let target = tempfile::tempdir().unwrap();
            std::os::unix::fs::symlink(target.path(), dir.path().join("Macintosh HD")).unwrap();
        }

        let volumes = volumes_in_dir(dir.path());
        assert_eq!(
            volumes,
            vec![
                Volume {
                    mount: dir.path().join("Alpha"),
                    label: Some("Alpha".to_owned()),
                },
                Volume {
                    mount: dir.path().join("KOBOeReader"),
                    label: Some("KOBOeReader".to_owned()),
                },
            ]
        );
    }

    #[test]
    fn volumes_in_dir_returns_empty_for_missing_root() {
        let dir = tempfile::tempdir().unwrap();
        assert!(volumes_in_dir(&dir.path().join("does-not-exist")).is_empty());
    }

    #[test]
    fn available_space_reports_bytes_and_not_found() {
        let dir = tempfile::tempdir().unwrap();
        assert!(available_space(dir.path()).unwrap() > 0);

        let missing = dir.path().join("missing");
        let err = available_space(&missing).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn parses_windows_drive_letters() {
        assert_eq!(parse_windows_drive_letter(Path::new(r"E:\")), Some(b'E'));
        assert_eq!(parse_windows_drive_letter(Path::new("e:")), Some(b'E'));
        assert_eq!(
            parse_windows_drive_letter(Path::new(r"\\?\f:\sub")),
            Some(b'F')
        );
        assert_eq!(parse_windows_drive_letter(Path::new("/Volumes/Kobo")), None);
        assert_eq!(
            parse_windows_drive_letter(Path::new(r"\\server\share")),
            None
        );
    }
}
