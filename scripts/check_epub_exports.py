"""Run EPUB export conformance tests with the pinned W3C EPUBCheck release."""

import os
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory
from zipfile import ZipFile

from download import download_verified

VERSION = "5.4.0"
# SHA-256 from the official release asset metadata.
SHA256 = "33350c61038e71dfb3d45a76aed04bf5481e6d5500cb780f6e98db8bbd15a28c"
ROOT = Path(__file__).resolve().parents[1]


def main() -> None:
    release = f"epubcheck-{VERSION}"
    with TemporaryDirectory(prefix="parallax-epubcheck-") as directory:
        work = Path(directory)
        archive = work / f"{release}.zip"
        download_verified(
            f"https://github.com/w3c/epubcheck/releases/download/v{VERSION}/{archive.name}",
            archive,
            SHA256,
            refresh_expired_redirect=True,
        )
        with ZipFile(archive) as zipped:
            zipped.extractall(work)
        subprocess.run(
            [
                "cargo",
                "test",
                "--locked",
                "-p",
                "parallax-library",
                "--test",
                "epubcheck",
                "--",
                "--ignored",
            ],
            cwd=ROOT,
            env={**os.environ, "EPUBCHECK_JAR": str(work / release / "epubcheck.jar")},
            check=True,
        )


if __name__ == "__main__":
    main()
