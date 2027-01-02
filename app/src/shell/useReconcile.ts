// What Parallax does to a device each time one connects: applies series to
// books it has imported since they were sent (Nickel ignores series in
// sideloaded EPUBs), puts back places and reads progress, as Settings allows.
import { useEffect, useRef } from "react";
import type {
  DeviceAddress,
  DeviceInfo,
  FirmwareUpdate,
  Reconciled,
} from "../api/bindings";
import { checkKoboFirmware, reconcileDevice } from "../api/devices";
import { brand, isKindle } from "../device";
import type { Notify } from "./notice";
import type { DeviceContents } from "./useDeviceContents";

const books = (n: number) => `${n} ${n === 1 ? "book" : "books"}`;

/** "a", "a and b", "a, b and c". */
function joinList(parts: string[]) {
  return parts.length < 2
    ? (parts[0] ?? "")
    : `${parts.slice(0, -1).join(", ")} and ${parts[parts.length - 1]}`;
}

/** What was changed on the device, or null if nothing was. */
export function reconciledMessage(
  { places, layout, positions, series, grouped }: Reconciled,
  name: string,
): string | null {
  const parts = [];
  if (places.to_kobo)
    parts.push(
      `moved your place in ${books(places.to_kobo)} to where you stopped reading in Parallax`,
    );
  if (layout) parts.push(`set your reading layout on ${books(layout)}`);
  if (positions)
    parts.push(`put back your place in ${books(positions)} you sent again`);
  if (series) parts.push(`added series details to ${books(series)}`);
  if (grouped) parts.push(`filed ${books(grouped)} into collections`);
  return parts.length
    ? `Parallax ${joinList(parts)} on your ${name}. Eject to see the changes.`
    : null;
}

function firmwareMessage(update: FirmwareUpdate) {
  const caveat = update.beyond_support
    ? " Parallax hasn't been tested with it yet, so it won't change books on your Kobo after you update."
    : "";
  return `Kobo software ${update.available} is available for your Kobo, which has ${update.current}. To install it, connect your Kobo to Wi-Fi and sync.${caveat}`;
}

/** Call it after `useDeviceContents`, which starts reading the device first. */
export function useReconcile(
  device: DeviceInfo | null,
  { touch, refreshCollections }: DeviceContents,
  refreshLibrary: () => Promise<void>,
  notify: Notify,
) {
  /** Kobos asked about new software this session, by mount. */
  const firmwareAsked = useRef(new Set<DeviceAddress>());

  useEffect(() => {
    if (!device || device.unavailable) return;
    let alive = true;
    const { mount } = device;
    const firmware =
      isKindle(device) || firmwareAsked.current.has(mount)
        ? Promise.resolve(null)
        : checkKoboFirmware(mount).catch(() => null);
    firmwareAsked.current.add(mount);
    reconcileDevice(mount)
      .then(async (done) => {
        if (done.annotations) void refreshLibrary();
        const messages = [];
        const changed = reconciledMessage(done, brand(device));
        if (changed) {
          if (alive) {
            touch();
            void refreshCollections(device);
          }
          messages.push(changed);
        }
        const update = await firmware;
        if (update) messages.push(firmwareMessage(update));
        if (alive && messages.length)
          notify({ kind: "info", text: messages.join(" ") });
      })
      .catch((e) => {
        if (alive) {
          touch();
          notify({ kind: "error", text: String(e) });
        }
      });
    return () => {
      alive = false;
    };
  }, [device, touch, refreshCollections, refreshLibrary, notify]);
}
