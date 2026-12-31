"""Build the Core ML cover upscalers on Apple Silicon when the cache is stale."""

import os
import platform
import shutil
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from typing import NamedTuple

from download import download_verified

SCRIPTS = Path(__file__).resolve().parent
ROOT = SCRIPTS.parent
DESTINATION = ROOT / "app/src-tauri/models"
WORK = ROOT / "target/upscale-model"


class Model(NamedTuple):
    """A pinned upscaler. crates/upscale names the same files."""

    name: str
    version: str
    url: str
    sha256: str
    description: str


MODELS = (
    Model(
        name="cover-upscaler",
        version="realesr-general-x4v3-288-v1",
        url="https://github.com/xinntao/Real-ESRGAN/releases/download/v0.2.5.0/realesr-general-x4v3.pth",
        sha256="8dc7edb9ac80ccdc30c3a5dca6616509367f05fbc184ad95b731f05bece96292",
        description="realesr-general-x4v3 from Real-ESRGAN by Xintao Wang and others, BSD-3-Clause",
    ),
    Model(
        name="cover-upscaler-detailed",
        version="dat2-288-v1",
        url="https://huggingface.co/Phips/4xBHI_dat2_real/resolve/main/4xBHI_dat2_real.safetensors",
        sha256="1f651fe8e2b7ad978eee0db9c8de89b7bbfd9d2d671ffababb9baf6e2d5b38f6",
        description="4xBHI_dat2_real by Philip Hofmann, CC BY 4.0",
    ),
)


def paths(model: Model) -> tuple[Path, Path]:
    """The compiled model and the stamp saying which build it is."""
    return (
        DESTINATION / f"{model.name}.mlmodelc",
        DESTINATION / f"{model.name}.version",
    )


def is_current(model: Model) -> bool:
    output, stamp = paths(model)
    try:
        return output.is_dir() and stamp.read_text().strip() == model.version
    except FileNotFoundError:
        return False


def build(model: Model) -> None:
    output, stamp = paths(model)
    weights = WORK / f"{model.name}{Path(model.url).suffix}"
    download_verified(model.url, weights, model.sha256)
    DESTINATION.mkdir(parents=True, exist_ok=True)

    # Stage the model on the destination volume and keep the old one until conversion succeeds.
    with TemporaryDirectory(dir=DESTINATION) as temporary:
        stage = Path(temporary)
        compiled = stage / output.name
        subprocess.run(
            [
                "uv",
                "run",
                "--project",
                str(SCRIPTS),
                "--locked",
                "--no-active",
                "--only-group",
                "upscale",
                "python",
                str(SCRIPTS / "convert_upscale_model.py"),
                str(weights),
                str(stage / "model.mlpackage"),
                str(compiled),
                model.description,
            ],
            env={**os.environ, "UV_PROJECT_ENVIRONMENT": str(WORK / "venv")},
            check=True,
        )
        if not compiled.is_dir():
            raise ValueError("the converter did not produce a compiled Core ML model")
        new_stamp = stage / stamp.name
        new_stamp.write_text(f"{model.version}\n")
        stamp.unlink(missing_ok=True)
        if output.exists():
            shutil.rmtree(output)
        compiled.rename(output)
        new_stamp.replace(stamp)


def main() -> int:
    try:
        if all(is_current(model) for model in MODELS):
            return 0
        if sys.platform != "darwin" or platform.machine() != "arm64":
            raise ValueError(
                "building the cover upscalers requires Apple Silicon macOS"
            )

        import fcntl

        WORK.mkdir(parents=True, exist_ok=True)
        with (WORK / "build.lock").open("a") as lock:
            fcntl.flock(lock, fcntl.LOCK_EX)
            for model in MODELS:
                if not is_current(model):
                    build(model)
                    print(f"built {paths(model)[0]}")
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
