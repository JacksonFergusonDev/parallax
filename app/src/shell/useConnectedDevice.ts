// The Kobo or Kindle that's connected, if any.
import { useCallback, useEffect, useState } from "react";
import type { DeviceInfo } from "../api/bindings";
import { listDevices } from "../api/devices";

const DEVICE_POLL_MS = 2000;

/** `device` is the same object for as long as one connection lasts, so it also
 * tells an answer about this connection from one about an earlier one. */
export function useConnectedDevice() {
  const [device, setDevice] = useState<DeviceInfo | null>(null);
  /** The first look for a device has finished, whatever it found. */
  const [detected, setDetected] = useState(false);

  // Poll for a connected Kobo without queuing work behind slow USB reads.
  useEffect(() => {
    let alive = true;
    let pending = false;
    const poll = () => {
      if (pending || !alive) return;
      pending = true;
      listDevices()
        .then((devices) =>
          setDevice((prev) => {
            const next = devices[0] ?? null;
            return alive &&
              (prev?.mount !== next?.mount || prev?.serial !== next?.serial)
              ? next && { ...next }
              : prev;
          }),
        )
        .catch(() => alive && setDevice(null))
        .finally(() => {
          pending = false;
          if (alive) setDetected(true);
        });
    };
    poll();
    const timer = setInterval(poll, DEVICE_POLL_MS);
    return () => {
      alive = false;
      clearInterval(timer);
    };
  }, []);

  /** It was ejected: don't wait for the next look to say so. */
  const disconnect = useCallback(() => setDevice(null), []);

  return { device, detected, disconnect };
}
