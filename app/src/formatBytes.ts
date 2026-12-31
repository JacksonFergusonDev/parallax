const MB = 1_000_000;

/** A size on disk, as Finder would write it. */
export function formatBytes(bytes: number): string {
  if (bytes >= 1000 * MB) return `${+(bytes / (1000 * MB)).toFixed(1)} GB`;
  if (bytes >= MB) return `${+(bytes / MB).toFixed(1)} MB`;
  if (bytes >= 1000) return `${Math.round(bytes / 1000)} KB`;
  return bytes === 0 ? "Nothing" : `${bytes} bytes`;
}
