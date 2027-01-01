// Connected devices: what's on them, and looking after them.
import { readCache } from "../readCache";
import type {
  ContentId,
  DeviceAddress,
  DeviceInfo,
  DeviceSerial,
} from "./bindings";
import { deviceTag, peek, read, write } from "./cached";
import { call, progressArgs, type ReportBookProgress } from "./ipc";

let connectedDevices = new Map<DeviceAddress, DeviceSerial>();

/** Detection is always live; cached device data never crosses a USB session. */
export async function listDevices(): Promise<DeviceInfo[]> {
  let devices: DeviceInfo[];
  try {
    // Coalesce concurrent detections without reusing a completed result.
    devices = await readCache.get(
      ["list_devices"],
      () => call("list_devices"),
      [],
      0,
    );
  } catch (e) {
    // Detection failure makes the USB session uncertain, just like disconnect.
    for (const mount of connectedDevices.keys())
      readCache.invalidate(deviceTag(mount));
    connectedDevices.clear();
    throw e;
  }
  const next = new Map(devices.map((d) => [d.mount, d.serial]));
  for (const mount of new Set([...connectedDevices.keys(), ...next.keys()])) {
    if (connectedDevices.get(mount) !== next.get(mount)) {
      readCache.invalidate(deviceTag(mount));
    }
  }
  connectedDevices = next;
  return devices;
}
export const booksOnDevice = (mount: DeviceAddress, refresh = false) => {
  if (refresh) readCache.invalidate(deviceTag(mount));
  return read("books_on_device", { mount }, [deviceTag(mount), "library"]);
};
/** The copies read last, if nothing has changed them since. Doesn't wait for
 * the device. */
export const knownBooksOnDevice = (mount: DeviceAddress) =>
  peek("books_on_device", { mount });
export const deviceBooks = (mount: DeviceAddress) =>
  read("device_books", { mount }, [deviceTag(mount), "library"]);
export const removeFromDevice = (
  mount: DeviceAddress,
  contentIds: ContentId[],
  report?: ReportBookProgress,
  expectedSerial?: DeviceSerial,
) =>
  write(
    "remove_from_device",
    { mount, contentIds, expectedSerial, ...progressArgs(report) },
    [deviceTag(mount)],
  );
export const deviceBackups = (mount: DeviceAddress) =>
  call("device_backups", { mount });
export const deviceRestore = (mount: DeviceAddress, file: string) =>
  write("device_restore", { mount, file }, [deviceTag(mount)]);
export const deviceHistory = (mount: DeviceAddress) =>
  read("device_history", { mount }, [deviceTag(mount)]);
export async function reconcileDevice(mount: DeviceAddress) {
  try {
    const result = await call("reconcile_device", { mount });
    if (
      result.series ||
      result.grouped ||
      result.positions ||
      result.layout ||
      result.places.to_kobo
    )
      readCache.invalidate(deviceTag(mount));
    if (result.reading || result.annotations) readCache.invalidate("library");
    return result;
  } catch (e) {
    readCache.invalidate(deviceTag(mount));
    throw e;
  }
}
export const koboHealth = (mount: DeviceAddress) =>
  read("kobo_health", { mount }, [deviceTag(mount)]);
/** Deletes leftover cover images; returns [files, bytes]. */
export const cleanImages = (mount: DeviceAddress) =>
  write("clean_images", { mount }, [deviceTag(mount)]);
export const tidyDevice = (mount: DeviceAddress) =>
  write("tidy_device", { mount }, [deviceTag(mount)]);
/** Saves a device report for adding support for new Kobos. Only reads. */
export const saveDeviceReport = (mount: DeviceAddress, path: string) =>
  call("device_report", { mount, path });
/** Asks Kobo about newer software, if Settings allows it. */
export const checkKoboFirmware = (mount: DeviceAddress) =>
  call("kobo_firmware_check", { mount });
export const ejectDevice = (mount: DeviceAddress) =>
  write("eject_device", { mount }, [deviceTag(mount)]);
