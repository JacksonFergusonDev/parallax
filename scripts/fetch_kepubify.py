"""Install the native kepubify binary with the sidecar name Tauri expects.

With no arguments, fetches kepubify for the host Rust target. `--target`
fetches another, and `--target universal-apple-darwin` joins the two Mac
builds with `lipo`, as a universal app build needs.
"""

import argparse
import subprocess
import sys
from pathlib import Path

from download import download_verified

VERSION = "v5.0.0"
ROOT = Path(__file__).resolve().parents[1]
DESTINATION = ROOT / "app/src-tauri/binaries"
UNIVERSAL = "universal-apple-darwin"
MAC_TARGETS = ("aarch64-apple-darwin", "x86_64-apple-darwin")

# SHA-256 digests from the upstream GitHub release assets.
RELEASES = {
    "aarch64-apple-darwin": (
        "kepubify-darwin-arm64",
        "bd9e40cb074d84c3081b3548656eb7e17117e29e577dc805252e931aa9aae5e6",
    ),
    "x86_64-apple-darwin": (
        "kepubify-darwin-64bit",
        "c007999e56f5135bd01fbb40ba888a17b08c16db9b098c7a8bfa8a1275df392d",
    ),
    "aarch64-unknown-linux-gnu": (
        "kepubify-linux-arm64",
        "6d6b44725f3161f3fa9f364c3c7cabd810a67e90420e18c84fe9f366c80d6782",
    ),
    "x86_64-unknown-linux-gnu": (
        "kepubify-linux-64bit",
        "cb77fe364f780feea8de4586600f7160c7516586c21d9a80b1504c6630389069",
    ),
    "aarch64-pc-windows-msvc": (
        "kepubify-windows-arm64.exe",
        "e53dc4e79813b64eb8b4d095a85944bcffe8c9bddb1c7913438bf11e6f8d3c66",
    ),
    "x86_64-pc-windows-msvc": (
        "kepubify-windows-64bit.exe",
        "3b833ee3caceb42894cc7e44a132c29a416de180666b0e49ebf8bca42fe6995d",
    ),
}


def host_target() -> str:
    version = subprocess.check_output(["rustc", "-vV"], text=True)
    target = next(
        (
            line.removeprefix("host: ").strip()
            for line in version.splitlines()
            if line.startswith("host: ")
        ),
        "",
    )
    if not target:
        raise ValueError("rustc did not report a host target")
    return target


def sidecar(target: str) -> Path:
    """Where Tauri looks for the sidecar built for `target`."""
    suffix = ".exe" if target.endswith("-windows-msvc") else ""
    return DESTINATION / f"kepubify-{target}{suffix}"


def fetch(target: str) -> Path:
    if target not in RELEASES:
        raise ValueError(f"kepubify has no configured sidecar for {target}")
    asset, sha256 = RELEASES[target]
    url = f"https://github.com/pgaskin/kepubify/releases/download/{VERSION}/{asset}"
    destination = sidecar(target)
    if download_verified(
        url, destination, sha256, executable=True, refresh_expired_redirect=True
    ):
        print(f"fetched kepubify {VERSION} for {target}")
    return destination


def fetch_universal() -> Path:
    parts = [fetch(target) for target in MAC_TARGETS]
    destination = sidecar(UNIVERSAL)
    subprocess.run(
        ["lipo", "-create", "-output", str(destination), *map(str, parts)],
        check=True,
    )
    print(f"joined kepubify {VERSION} into {destination.name}")
    return destination


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--target", help="Rust target (default: the host's)")
    parser.add_argument(
        "--cache-info",
        action="store_true",
        help="Print the native GitHub Actions cache inputs",
    )
    args = parser.parse_args(argv)
    try:
        target = args.target or host_target()
        if args.cache_info:
            if target not in RELEASES:
                raise ValueError(
                    f"kepubify has no configured native cache for {target}"
                )
            _, sha256 = RELEASES[target]
            path = sidecar(target).relative_to(ROOT).as_posix()
            print(f"path={path}")
            print(f"key=kepubify-{VERSION}-{target}-{sha256}")
        elif target == UNIVERSAL:
            fetch_universal()
        else:
            fetch(target)
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
