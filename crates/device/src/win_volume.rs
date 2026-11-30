#![cfg(windows)]
#![allow(unsafe_code)]

//! Windows volume enumeration and safe ejection via Win32 storage and PnP APIs.

use std::ffi::c_void;
use std::io;
use std::mem;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr;

use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_DevNode_Status,
    CM_Get_Device_Interface_List_SizeW, CM_Get_Device_Interface_ListW,
    CM_Get_Device_Interface_PropertyW, CM_Get_Parent, CM_LOCATE_DEVNODE_NORMAL, CM_Locate_DevNodeW,
    CM_Request_Device_EjectW, CR_BUFFER_SMALL, CR_SUCCESS, DN_REMOVABLE, PNP_VETO_TYPE,
    PNP_VetoTypeUnknown,
};
use windows_sys::Win32::Devices::Properties::{
    DEVPKEY_Device_InstanceId, DEVPROP_TYPE_STRING, DEVPROPTYPE,
};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE, MAX_PATH};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, GetDriveTypeW, GetLogicalDrives,
    GetVolumeInformationW, GetVolumeNameForVolumeMountPointW, OPEN_EXISTING,
};
use windows_sys::Win32::System::Diagnostics::Debug::{
    SEM_FAILCRITICALERRORS, SetThreadErrorMode, THREAD_ERROR_MODE,
};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Ioctl::{
    GUID_DEVINTERFACE_DISK, IOCTL_STORAGE_GET_DEVICE_NUMBER, STORAGE_DEVICE_NUMBER,
};
use windows_sys::Win32::System::WindowsProgramming::{DRIVE_FIXED, DRIVE_REMOVABLE};

use crate::volumes::Volume;

const PATH_BUF_LEN: usize = (MAX_PATH as usize) + 1;

struct ErrorModeGuard {
    previous: THREAD_ERROR_MODE,
    active: bool,
}

impl ErrorModeGuard {
    fn suppress_critical_errors() -> Self {
        let mut previous: THREAD_ERROR_MODE = 0;
        // SAFETY: `previous` is a valid out-pointer for `SetThreadErrorMode`.
        let ok = unsafe { SetThreadErrorMode(SEM_FAILCRITICALERRORS, &raw mut previous) };
        Self {
            previous,
            active: ok != 0,
        }
    }
}

impl Drop for ErrorModeGuard {
    fn drop(&mut self) {
        if self.active {
            // SAFETY: restoring the thread error mode previously returned by Windows.
            unsafe {
                let _ = SetThreadErrorMode(self.previous, ptr::null_mut());
            }
        }
    }
}

struct OwnedHandle(HANDLE);

impl OwnedHandle {
    fn open(path_wide: &[u16]) -> io::Result<Self> {
        // SAFETY: `path_wide` is NUL-terminated UTF-16, optional pointers are
        // null, and the access/share/disposition constants are valid for `CreateFileW`.
        let handle = unsafe {
            CreateFileW(
                path_wide.as_ptr(),
                0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                ptr::null(),
                OPEN_EXISTING,
                0,
                ptr::null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE || handle.is_null() {
            Err(io::Error::last_os_error())
        } else {
            Ok(Self(handle))
        }
    }

    fn raw(&self) -> HANDLE {
        self.0
    }
}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        // SAFETY: `self.0` is an owned, valid Win32 handle opened by `CreateFileW`.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

fn system_drive_letter() -> Option<u8> {
    let value = std::env::var("SystemDrive").ok()?;
    let first = *value.as_bytes().first()?;
    first
        .is_ascii_alphabetic()
        .then(|| first.to_ascii_uppercase())
}

pub(crate) fn mounted_volumes() -> Vec<Volume> {
    let _error_mode = ErrorModeGuard::suppress_critical_errors();
    let system_drive = system_drive_letter();

    // SAFETY: `GetLogicalDrives` takes no arguments and returns a drive bitmask.
    let mask = unsafe { GetLogicalDrives() };
    let mut volumes = Vec::new();

    for bit in 0u8..26 {
        if (mask & (1u32 << bit)) == 0 {
            continue;
        }
        let letter_byte = b'A' + bit;
        let root_wide = [u16::from(letter_byte), u16::from(b':'), u16::from(b'\\'), 0];

        // SAFETY: `root_wide` is a NUL-terminated UTF-16 drive root path.
        let drive_type = unsafe { GetDriveTypeW(root_wide.as_ptr()) };
        let is_candidate = drive_type == DRIVE_REMOVABLE
            || (drive_type == DRIVE_FIXED && Some(letter_byte) != system_drive);
        if !is_candidate {
            continue;
        }

        let mut label_buf = [0u16; PATH_BUF_LEN];
        // SAFETY: `root_wide` is NUL-terminated and `label_buf` holds `label_buf.len()` UTF-16 units.
        let ok = unsafe {
            GetVolumeInformationW(
                root_wide.as_ptr(),
                label_buf.as_mut_ptr(),
                u32::try_from(label_buf.len()).unwrap_or(u32::MAX),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                0,
            )
        };
        if ok == 0 {
            // Drive is not ready (e.g. an empty card reader slot) or inaccessible.
            continue;
        }

        let label_len = label_buf
            .iter()
            .position(|&ch| ch == 0)
            .unwrap_or(label_buf.len());
        let label_text = String::from_utf16_lossy(&label_buf[..label_len]);
        let label = if label_text.is_empty() {
            None
        } else {
            Some(label_text)
        };

        let letter = char::from(letter_byte);
        volumes.push(Volume {
            mount: PathBuf::from(format!("{letter}:\\")),
            label,
        });
    }

    volumes
}

fn query_device_number(handle: HANDLE) -> Option<STORAGE_DEVICE_NUMBER> {
    let mut device_number = STORAGE_DEVICE_NUMBER::default();
    let mut returned: u32 = 0;
    // SAFETY: `device_number` is a valid mutable `STORAGE_DEVICE_NUMBER` buffer
    // of its exact byte size.
    let ok = unsafe {
        DeviceIoControl(
            handle,
            IOCTL_STORAGE_GET_DEVICE_NUMBER,
            ptr::null(),
            0,
            (&raw mut device_number).cast::<c_void>(),
            u32::try_from(mem::size_of::<STORAGE_DEVICE_NUMBER>()).unwrap_or(0),
            &raw mut returned,
            ptr::null_mut(),
        )
    };
    (ok != 0).then_some(device_number)
}

/// Gets the volume mounted at this exact drive root or folder mount point.
pub(crate) fn volume_name(mount: &Path) -> io::Result<Vec<u16>> {
    if !mount.is_absolute() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Expected an absolute volume mount point.",
        ));
    }
    let mut path: Vec<u16> = mount
        .as_os_str()
        .encode_wide()
        .map(|ch| {
            if ch == u16::from(b'/') {
                u16::from(b'\\')
            } else {
                ch
            }
        })
        .collect();
    if path.contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "The volume mount point contains a NUL.",
        ));
    }
    if path.last() != Some(&u16::from(b'\\')) {
        path.push(u16::from(b'\\'));
    }
    path.push(0);

    let mut volume = [0u16; PATH_BUF_LEN];
    // SAFETY: path is NUL-terminated and volume has the specified capacity.
    let ok = unsafe {
        GetVolumeNameForVolumeMountPointW(
            path.as_ptr(),
            volume.as_mut_ptr(),
            u32::try_from(volume.len()).unwrap_or(u32::MAX),
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    let end = volume
        .iter()
        .position(|&ch| ch == 0)
        .ok_or_else(|| io::Error::other("Windows returned an unterminated volume name."))?;
    Ok(volume[..end].to_vec())
}

pub(crate) fn eject_volume(mount: &Path) -> io::Result<()> {
    let mut volume = volume_name(mount)?;
    // Open the volume itself, with no read/write access, just to query its disk number.
    if volume.pop() != Some(u16::from(b'\\')) {
        return Err(io::Error::other("Windows returned an invalid volume name."));
    }
    volume.push(0);
    let handle = OwnedHandle::open(&volume)?;
    let target = query_device_number(handle.raw())
        .ok_or_else(|| io::Error::other("Could not identify the disk for this volume."))?;
    drop(handle);
    eject_disk(target)
}

fn pnp_result(code: u32, action: &str) -> io::Result<()> {
    if code == CR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "{action} (Windows device status {code:#x})."
        )))
    }
}

fn eject_disk(target: STORAGE_DEVICE_NUMBER) -> io::Result<()> {
    let disk_guid = GUID_DEVINTERFACE_DISK;
    let mut list_len: u32 = 0;
    // SAFETY: `list_len` is a valid out-pointer and `disk_guid` is a valid GUID.
    let cr = unsafe {
        CM_Get_Device_Interface_List_SizeW(
            &raw mut list_len,
            &raw const disk_guid,
            ptr::null(),
            CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
        )
    };
    pnp_result(cr, "Could not count disk interfaces")?;

    let buf_len = usize::try_from(list_len).map_err(io::Error::other)?;
    let mut list_buf = vec![0u16; buf_len];
    // SAFETY: `list_buf` has `list_len` UTF-16 code units as reported by Windows.
    let cr = unsafe {
        CM_Get_Device_Interface_ListW(
            &raw const disk_guid,
            ptr::null(),
            list_buf.as_mut_ptr(),
            list_len,
            CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
        )
    };
    pnp_result(cr, "Could not list disk interfaces")?;

    let mut offset = 0;
    while offset < list_buf.len() && list_buf[offset] != 0 {
        let Some(rel_end) = list_buf[offset..].iter().position(|&ch| ch == 0) else {
            break;
        };
        let end = offset + rel_end;
        let iface_with_nul = &list_buf[offset..=end];
        offset = end + 1;

        let Ok(disk_handle) = OwnedHandle::open(iface_with_nul) else {
            continue;
        };
        let disk_number = query_device_number(disk_handle.raw());
        // Close the disk handle immediately before requesting PnP ejection.
        drop(disk_handle);

        let Some(disk_number) = disk_number else {
            continue;
        };
        if disk_number.DeviceType != target.DeviceType
            || disk_number.DeviceNumber != target.DeviceNumber
        {
            continue;
        }

        return eject_disk_interface(iface_with_nul);
    }
    Err(io::Error::other("Could not find the device to eject."))
}

fn eject_disk_interface(iface_with_nul: &[u16]) -> io::Result<()> {
    let instance_key = DEVPKEY_Device_InstanceId;
    let mut prop_type: DEVPROPTYPE = 0;
    let mut prop_bytes: u32 = 0;
    // SAFETY: querying the required buffer size for `DEVPKEY_Device_InstanceId`.
    let cr = unsafe {
        CM_Get_Device_Interface_PropertyW(
            iface_with_nul.as_ptr(),
            &raw const instance_key,
            &raw mut prop_type,
            ptr::null_mut(),
            &raw mut prop_bytes,
            0,
        )
    };
    if cr != CR_BUFFER_SMALL {
        pnp_result(cr, "Could not read the disk device identifier")?;
    }
    if prop_bytes < 2 {
        return Err(io::Error::other(
            "Windows returned an empty disk device identifier.",
        ));
    }

    let byte_len = usize::try_from(prop_bytes).map_err(io::Error::other)?;
    let mut instance_id = vec![0u16; byte_len.div_ceil(2) + 1];
    let mut buf_bytes = u32::try_from(instance_id.len() * 2).unwrap_or(u32::MAX);
    // SAFETY: `instance_id` is aligned for `u16` and has `buf_bytes` bytes available.
    let cr = unsafe {
        CM_Get_Device_Interface_PropertyW(
            iface_with_nul.as_ptr(),
            &raw const instance_key,
            &raw mut prop_type,
            instance_id.as_mut_ptr().cast::<u8>(),
            &raw mut buf_bytes,
            0,
        )
    };
    pnp_result(cr, "Could not read the disk device identifier")?;
    if prop_type != DEVPROP_TYPE_STRING {
        return Err(io::Error::other(
            "Windows returned an invalid disk device identifier.",
        ));
    }

    let mut dev_inst: u32 = 0;
    // SAFETY: `instance_id` is a NUL-terminated UTF-16 device instance ID.
    let cr = unsafe {
        CM_Locate_DevNodeW(
            &raw mut dev_inst,
            instance_id.as_ptr(),
            CM_LOCATE_DEVNODE_NORMAL,
        )
    };
    pnp_result(cr, "Could not locate the disk device")?;

    let eject_target = removable_ancestor(dev_inst)?;

    let mut veto_type: PNP_VETO_TYPE = 0;
    let mut veto_name = [0u16; PATH_BUF_LEN];
    // SAFETY: eject_target is a valid devnode and veto_name has the specified capacity.
    let cr = unsafe {
        CM_Request_Device_EjectW(
            eject_target,
            &raw mut veto_type,
            veto_name.as_mut_ptr(),
            u32::try_from(veto_name.len()).unwrap_or(u32::MAX),
            0,
        )
    };
    // Windows can report CR_SUCCESS and still fill in a veto, so the device
    // is only safe to unplug when nothing vetoed the removal.
    if cr == CR_SUCCESS && veto_type == PNP_VetoTypeUnknown {
        return Ok(());
    }
    let end = veto_name
        .iter()
        .position(|&ch| ch == 0)
        .unwrap_or(veto_name.len());
    let name = String::from_utf16_lossy(&veto_name[..end]);
    let detail = if name.is_empty() {
        String::new()
    } else {
        format!(" by {name}")
    };
    Err(io::Error::other(format!(
        "Windows could not safely remove the device (status {cr:#x}, veto {veto_type}{detail})."
    )))
}

/// How many devnodes above the disk to search for the removable device. UASP
/// enclosures put a SCSI adapter between the disk and the USB device.
const MAX_EJECT_DEPTH: usize = 4;

/// The disk itself or the nearest ancestor Windows marks as removable, which
/// is the devnode that safe removal ejects.
fn removable_ancestor(disk: u32) -> io::Result<u32> {
    let mut device = disk;
    for _ in 0..=MAX_EJECT_DEPTH {
        if removable(device)? {
            return Ok(device);
        }
        let mut parent = 0;
        // SAFETY: device is a devnode from CM_Locate_DevNodeW or CM_Get_Parent
        // and parent is writable.
        let cr = unsafe { CM_Get_Parent(&raw mut parent, device, 0) };
        if cr != CR_SUCCESS {
            break;
        }
        device = parent;
    }
    Err(io::Error::other(
        "Windows does not mark this device as removable.",
    ))
}

fn removable(device: u32) -> io::Result<bool> {
    let mut status = 0;
    let mut problem = 0;
    // SAFETY: device is a valid devnode and both output pointers are writable.
    let cr = unsafe { CM_Get_DevNode_Status(&raw mut status, &raw mut problem, device, 0) };
    pnp_result(cr, "Could not check whether the disk device is removable")?;
    Ok(status & DN_REMOVABLE != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_directory_is_not_a_volume_mount_point() {
        let dir = tempfile::tempdir().unwrap();
        assert!(volume_name(dir.path()).is_err());
    }
}
