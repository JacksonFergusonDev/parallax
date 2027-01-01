import type { DeviceInfo } from "../api/bindings";
import { brand } from "../device";

/** A tiny e-reader whose screen lights up while one is connected. */
function ReaderIcon() {
  return (
    <svg
      className="reader-icon"
      viewBox="0 0 14 18"
      width="12"
      height="16"
      aria-hidden="true"
    >
      <rect
        x="0.75"
        y="0.75"
        width="12.5"
        height="16.5"
        rx="2.25"
        fill="none"
        stroke="currentColor"
        strokeWidth="1.5"
      />
      <rect
        className="reader-screen"
        x="3"
        y="3"
        width="8"
        height="10"
        rx="0.75"
      />
      <rect
        className="reader-line"
        x="4.5"
        y="5"
        width="5"
        height="1"
        rx="0.5"
      />
      <rect
        className="reader-line"
        x="4.5"
        y="7.5"
        width="5"
        height="1"
        rx="0.5"
      />
      <rect
        className="reader-line"
        x="4.5"
        y="10"
        width="3.5"
        height="1"
        rx="0.5"
      />
    </svg>
  );
}

export function DeviceBadge({
  device,
  onOpen,
}: {
  device: DeviceInfo | null;
  /** Show the details of the connected device. */
  onOpen: () => void;
}) {
  return device ? (
    <button
      className={`badge connected ${device.read_only ? "read-only" : ""}`}
      onClick={onOpen}
      title={[
        `About this ${brand(device)}.`,
        device.firmware && `Firmware ${device.firmware}.`,
        device.read_only && `Read-only: ${device.read_only}`,
      ]
        .filter(Boolean)
        .join(" ")}
    >
      <ReaderIcon />
      {device.model}
      {device.read_only && <span className="muted"> · read-only</span>}
      <span className="dot" />
    </button>
  ) : (
    <div
      className="badge"
      title="Connect your Kobo or Kindle with USB. On a Kobo, tap Connect on its screen."
    >
      <ReaderIcon />
      No device
    </div>
  );
}
