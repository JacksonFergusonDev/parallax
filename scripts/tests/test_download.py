"""Check that failed downloads leave installed artifacts untouched."""

import hashlib
import time
from email.message import Message
from io import BytesIO
from pathlib import Path
from urllib.error import HTTPError, URLError
from urllib.parse import parse_qs, urlsplit

import pytest

import download

URL = "https://example.com/sidecar"
DATA = b"expected sidecar"
SHA256 = hashlib.sha256(DATA).hexdigest()


def test_install_retries_then_reuses_verified_file(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    requests = 0

    def open_url(url: str, *, timeout: int) -> BytesIO:
        nonlocal requests
        requests += 1
        if requests == 1:
            raise URLError("temporary connection failure")
        return BytesIO(DATA)

    monkeypatch.setattr(download, "urlopen", open_url)
    monkeypatch.setattr(time, "sleep", lambda seconds: None)
    destination = tmp_path / "bin" / "sidecar"
    assert download.download_verified(URL, destination, SHA256, executable=True)
    assert destination.read_bytes() == DATA
    assert not download.download_verified(URL, destination, SHA256, executable=True)
    assert requests == 2
    assert list(destination.parent.iterdir()) == [destination]


def test_checksum_failure_preserves_existing_file(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(
        download, "urlopen", lambda *args, **kwargs: BytesIO(b"corrupt download")
    )
    destination = tmp_path / "sidecar"
    destination.write_bytes(b"installed sidecar")
    with pytest.raises(ValueError, match="checksum mismatch for sidecar"):
        download.download_verified(URL, destination, SHA256)
    assert destination.read_bytes() == b"installed sidecar"
    assert list(tmp_path.iterdir()) == [destination]


def test_expired_release_redirect_restarts_from_the_original_url(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    requests: list[str] = []
    original = f"{URL}?download=1"

    def open_url(url: str, *, timeout: int) -> BytesIO:
        requests.append(url)
        if len(requests) < 3:
            raise HTTPError(
                "https://release-assets.githubusercontent.com/expired",
                618,
                "jwt:expired",
                Message(),
                None,
            )
        return BytesIO(DATA)

    monkeypatch.setattr(download, "urlopen", open_url)
    monkeypatch.setattr(time, "sleep", lambda seconds: None)
    destination = tmp_path / "kepubify"
    assert download.download_verified(
        original, destination, SHA256, refresh_expired_redirect=True
    )
    assert destination.read_bytes() == DATA
    assert requests[0] == original
    retries = [urlsplit(url) for url in requests[1:]]
    assert all(url.geturl().split("?")[0] == URL for url in retries)
    queries = [parse_qs(url.query) for url in retries]
    assert all(query["download"] == ["1"] for query in queries)
    assert queries[0]["retry"] != queries[1]["retry"]
