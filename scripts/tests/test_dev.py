"""Exercise the launcher with fake Tauri and lsof commands and unit tests."""

import json
import os
import signal
import socket
import subprocess
import sys
from pathlib import Path

import pytest

import dev

unix_only = pytest.mark.skipif(
    sys.platform == "win32", reason="requires Unix signals and lsof"
)

SCRIPT = Path(__file__).resolve().parents[1] / "dev.py"

PNPM = """#!/bin/bash
[[ "$*" == 'tauri dev' ]] || exit 99
if [[ -s "$CALLS" ]]; then
    echo retry
    exit 0
fi
echo called >> "$CALLS"
case "$MODE" in
    success) exit 0 ;;
    unrelated) echo 'Rust compilation failed' >&2; exit 17 ;;
    *) echo 'Error: Port 1420 is already in use' >&2; exit 23 ;;
esac
"""

# The children really own TCP listeners, but each gets a private ephemeral
# port so tests never depend on port 1420 or the host process table.
LSOF = """#!/bin/bash
[[ "$*" == '-nP -t -iTCP:1420 -sTCP:LISTEN' ]] || exit 99
if [[ "$RELEASED" == 1 && -e "$CALLS.lsof" ]]; then exit 1; fi
touch "$CALLS.lsof"
exec "$TEST_PYTHON" -c '
import os, socket, sys
found = False
for pair in os.environ["LISTENER_PIDS"].split():
    pid, port = pair.split(":")
    with socket.socket() as sock:
        if sock.connect_ex(("127.0.0.1", int(port))) == 0:
            print(pid)
            found = True
sys.exit(0 if found else 1)
'
"""
CHILD = """
import socket, time
with socket.socket() as sock:
    sock.bind(("127.0.0.1", 0))
    sock.listen()
    sock.settimeout(0.1)
    print(sock.getsockname()[1], flush=True)
    deadline = time.monotonic() + 60
    while time.monotonic() < deadline:
        try:
            conn, _ = sock.accept()
            conn.close()
        except TimeoutError:
            pass
"""


def run_dev(
    directory: Path,
    answer: str = "",
    *,
    mode: str = "conflict",
    released: bool = False,
    count: int = 1,
) -> tuple[subprocess.CompletedProcess[str], list[int | None]]:
    for name, body in [("pnpm", PNPM), ("lsof", LSOF)]:
        stub = directory / name
        stub.write_text(body)
        stub.chmod(0o755)

    children: list[subprocess.Popen[bytes]] = []
    try:
        endpoints = []
        for _ in range(count):
            child = subprocess.Popen(
                [sys.executable, "-c", CHILD], stdout=subprocess.PIPE
            )
            children.append(child)
            assert child.stdout is not None
            port = int(child.stdout.readline())
            endpoints.append(f"{child.pid}:{port}")
        result = subprocess.run(
            [
                sys.executable,
                "-c",
                "import dev; raise SystemExit(dev.run_with_retry(dev.PORT))",
            ],
            cwd=SCRIPT.parent,
            env={
                **os.environ,
                "PATH": f"{directory}{os.pathsep}{os.environ['PATH']}",
                "CALLS": str(directory / "calls"),
                "MODE": mode,
                "LISTENER_PIDS": " ".join(endpoints),
                "TEST_PYTHON": sys.executable,
                "RELEASED": "1" if released else "0",
            },
            input=answer,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
            check=False,
            timeout=10,
        )
        if result.returncode == 0 and not released and mode == "conflict":
            for child in children:
                child.wait(timeout=2)
        return result, [child.poll() for child in children]
    finally:
        for child in children:
            child.kill()
            child.wait()


@pytest.mark.parametrize(
    ("answer", "expected"),
    [
        ("y\n", True),
        ("Y\n", True),
        ("yes\n", True),
        ("YES\n", True),
        ("y\r\n", True),
        ("Y\r\n", True),
        ("  yes \r\n", True),
        ("YES\r\n", True),
        ("n\n", False),
        ("n\r\n", False),
        ("\n", False),
        ("\r\n", False),
        ("", False),
        ("y", False),
        ("yes\r", False),
        ("maybe\r\n", False),
    ],
)
def test_is_yes_handles_lf_and_crlf(answer: str, expected: bool) -> None:
    assert dev.is_yes(answer) is expected


def test_parse_ss_matches_only_listening_on_port() -> None:
    output = "\n".join(
        [
            "State   Recv-Q Send-Q Local Address:Port      Peer Address:Port Process",
            'LISTEN  0      511    127.0.0.1:1420          0.0.0.0:*         users:(("node",pid=12345,fd=21))',
            'LISTEN  0      511    [::1]:1420              [::]:*            users:(("node",pid=12345,fd=22),("vite",pid=12346,fd=23))',
            'LISTEN  0      511    *:1420                  *:*               users:(("vite",pid=999,fd=18))',
            'LISTEN  0      128    0.0.0.0:14200           0.0.0.0:*         users:(("other",pid=555,fd=3))',
            'ESTAB   0      0      127.0.0.1:1420          127.0.0.1:50000   users:(("peer",pid=888,fd=9))',
            "LISTEN  0      128    127.0.0.1%lo:1420       0.0.0.0:*",
        ]
    )
    assert dev.parse_ss(output) == [12345, 12346, 999]


def test_parse_listener_pids_deduplicates_and_validates() -> None:
    assert dev.parse_listener_pids("42\n99\n42\n") == [42, 99]
    with pytest.raises(ValueError, match="invalid process ID"):
        dev.parse_listener_pids("42\nbad\n")


@unix_only
@pytest.mark.parametrize("answer", ["n\n", "\n", "", "maybe\n", "y"])
def test_declining_preserves_listeners_and_failure_status(
    tmp_path: Path, answer: str
) -> None:
    result, listeners = run_dev(tmp_path, answer)
    assert result.returncode == 23
    assert "[y/N]" in result.stdout
    assert listeners == [None]
    assert "Retrying" not in result.stdout


@unix_only
@pytest.mark.parametrize("answer", ["y\n", "Y\n", "yes\n", "YES\n", "y\r\n"])
def test_approval_terminates_all_listeners_and_retries(
    tmp_path: Path, answer: str
) -> None:
    result, listeners = run_dev(tmp_path, answer, count=2)
    assert result.returncode == 0, result.stdout
    assert "Retrying app startup" in result.stdout
    assert "retry\n" in result.stdout
    assert listeners == [-signal.SIGTERM, -signal.SIGTERM]


@unix_only
@pytest.mark.parametrize(("mode", "status"), [("success", 0), ("unrelated", 17)])
def test_other_exits_do_not_prompt(tmp_path: Path, mode: str, status: int) -> None:
    result, listeners = run_dev(tmp_path, "y\n", mode=mode)
    assert result.returncode == status
    assert "[y/N]" not in result.stdout
    assert listeners == [None]


@unix_only
def test_released_listener_is_left_running(tmp_path: Path) -> None:
    result, listeners = run_dev(tmp_path, "y\n", released=True)
    assert result.returncode == 0
    assert "Retrying app startup" in result.stdout
    assert listeners == [None]


@unix_only
def test_conflict_without_listener_exits_without_prompting(tmp_path: Path) -> None:
    result, _ = run_dev(tmp_path, "y\n", count=0)
    assert result.returncode == 23
    assert "No listener found" in result.stdout
    assert "[y/N]" not in result.stdout


def test_port_probe_detects_listener() -> None:
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        sock.listen()
        assert not dev.port_available(sock.getsockname()[1])


def test_existing_vite_on_other_port_uses_fallback(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    monkeypatch.setattr(dev, "APP", tmp_path)
    lock = dev.vite_cache(dev.PORT) / "lock" / "server.json"
    lock.parent.mkdir(parents=True)
    lock.write_text(
        json.dumps(
            {"command": "dev", "pid": 42, "urls": {"local": ["http://localhost:1441/"]}}
        )
    )
    monkeypatch.setattr(
        dev, "listeners", lambda tool=None, port=dev.PORT: [42] if port == 1441 else []
    )
    monkeypatch.setattr(dev, "port_available", lambda port: True)
    monkeypatch.setattr(sys.stdin, "isatty", lambda: False)
    assert dev.choose_port() == 1422
    # Ignore a lock whose listener is gone or belongs to a different PID.
    monkeypatch.setattr(dev, "listeners", lambda tool=None, port=dev.PORT: [99])
    assert dev.choose_port() == dev.PORT


def test_fallback_checks_both_ports_and_can_be_declined(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setattr(dev, "locked_ports", lambda port: set())
    monkeypatch.setattr(dev, "port_available", lambda port: port not in {1420, 1423})
    monkeypatch.setattr(sys.stdin, "isatty", lambda: False)
    assert dev.choose_port() == 1424
    monkeypatch.setattr(sys.stdin, "isatty", lambda: True)
    monkeypatch.setattr("builtins.input", lambda prompt: "q")
    assert dev.choose_port() is None


def test_no_free_port(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(dev, "locked_ports", lambda port: set())
    monkeypatch.setattr(dev, "port_available", lambda port: False)
    monkeypatch.setattr(sys.stdin, "isatty", lambda: False)
    assert dev.choose_port() is None
