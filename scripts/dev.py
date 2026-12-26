"""Check for dev-server conflicts before launching Tauri."""

import errno
import json
import os
import re
import shutil
import signal
import socket
import subprocess
import sys
import time
from pathlib import Path
from urllib.parse import urlsplit

APP = Path(__file__).resolve().parents[1] / "app"
PORT = 1420
FALLBACK_PORTS = (1422, 1424, 1426, 1428)
LSOF_LISTENERS = ["lsof", "-nP", "-t", f"-iTCP:{PORT}", "-sTCP:LISTEN"]
SS_LISTENERS = ["ss", "-tlnp"]
POWERSHELL_LISTENERS = [
    "powershell.exe",
    "-NoProfile",
    "-NonInteractive",
    "-Command",
    "$ErrorActionPreference = 'Stop'; Get-NetTCPConnection | "
    f"Where-Object {{ $_.State -eq 'Listen' -and $_.LocalPort -eq {PORT} }} | "
    "Select-Object -ExpandProperty OwningProcess",
]
PID_RE = re.compile(r"[1-9][0-9]*")
SS_PID_RE = re.compile(r"pid=([1-9][0-9]*)")


def run_tauri(port: int = PORT) -> tuple[int, bool]:
    # Keep partial lines and terminal escape sequences visible as they arrive.
    command = shutil.which("pnpm")
    if command is None:
        print("Cannot start Tauri: pnpm is required.", file=sys.stderr)
        return 127, False
    marker = f"Error: Port {port} is already in use".encode()
    conflict = False
    tail = b""
    args = [command, "tauri", "dev"]
    env = {**os.environ, "PARALLAX_DEV_PORT": str(port)}
    if port != PORT:
        args += [
            "--config",
            json.dumps({"build": {"devUrl": f"http://localhost:{port}"}}),
        ]
    with subprocess.Popen(
        args,
        env=env,
        cwd=APP,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
    ) as child:
        assert child.stdout is not None
        while chunk := os.read(child.stdout.fileno(), 8192):
            sys.stdout.buffer.write(chunk)
            sys.stdout.buffer.flush()
            if not conflict:
                window = tail + chunk
                conflict = marker in window
                tail = window[-(len(marker) - 1) :]
        status = child.wait()
    return (status if status >= 0 else 128 - status), conflict


def is_yes(answer: str) -> bool:
    return answer.endswith("\n") and answer.strip(" \t\r\n") in {
        "y",
        "Y",
        "yes",
        "YES",
    }


def _matches_port(address: str, port: int) -> bool:
    _, sep, local_port = address.rpartition(":")
    return bool(sep) and local_port == str(port)


def parse_listener_pids(output: str) -> list[int]:
    pids = output.splitlines()
    if any(PID_RE.fullmatch(pid) is None for pid in pids):
        raise ValueError("the listener lookup reported an invalid process ID")
    return list(dict.fromkeys(int(pid) for pid in pids))


def parse_ss(output: str, port: int = PORT) -> list[int]:
    pids: list[int] = []
    for line in output.splitlines():
        parts = line.split()
        if len(parts) < 5 or parts[0] != "LISTEN":
            continue
        if not _matches_port(parts[3], port):
            continue
        for match in SS_PID_RE.finditer(" ".join(parts[5:])):
            pids.append(int(match.group(1)))
    return list(dict.fromkeys(pids))


def listener_tool() -> str | None:
    if sys.platform == "win32":
        return "powershell.exe" if shutil.which("powershell.exe") is not None else None
    if shutil.which("lsof") is not None:
        return "lsof"
    if sys.platform.startswith("linux") and shutil.which("ss") is not None:
        return "ss"
    return None


def listeners(tool: str | None = None, port: int = PORT) -> list[int]:
    selected = listener_tool() if tool is None else tool
    if selected == "powershell.exe":
        result = subprocess.run(
            [part.replace(str(PORT), str(port)) for part in POWERSHELL_LISTENERS],
            capture_output=True,
            text=True,
            check=False,
        )
        result.check_returncode()
        return parse_listener_pids(result.stdout)
    if selected == "lsof":
        result = subprocess.run(
            [part.replace(str(PORT), str(port)) for part in LSOF_LISTENERS],
            capture_output=True,
            text=True,
            check=False,
        )
        # lsof exits 1 without output if nothing matched.
        if result.returncode == 1 and not result.stdout and not result.stderr:
            return []
        result.check_returncode()
        return parse_listener_pids(result.stdout)
    if selected == "ss":
        result = subprocess.run(
            SS_LISTENERS, capture_output=True, text=True, check=False
        )
        result.check_returncode()
        return parse_ss(result.stdout, port)
    raise FileNotFoundError("no port-inspection tool available")


def show_process(pid: int) -> None:
    if sys.platform == "win32":
        subprocess.run(
            ["tasklist", "/FI", f"PID eq {pid}", "/FO", "CSV", "/NH"],
            check=False,
        )
    else:
        try:
            result = subprocess.run(
                ["ps", "-p", str(pid), "-o", "pid=,comm="], check=False
            )
            if result.returncode == 0:
                return
        except OSError:
            pass
        print(f"PID {pid}", flush=True)


def terminate_process(pid: int) -> None:
    if sys.platform == "win32":
        result = subprocess.run(
            ["taskkill", "/PID", str(pid), "/F"],
            capture_output=True,
            text=True,
            check=False,
        )
        if result.returncode != 0:
            raise OSError(
                result.stderr.strip() or f"taskkill exited {result.returncode}"
            )
    else:
        os.kill(pid, signal.SIGTERM)


def release_port(port: int = PORT) -> bool:
    tool = listener_tool()
    if tool is None:
        required = (
            "PowerShell"
            if sys.platform == "win32"
            else "lsof or ss"
            if sys.platform.startswith("linux")
            else "lsof"
        )
        print(
            f"Cannot identify the process on port {port}: {required} is required.",
            file=sys.stderr,
        )
        return False

    try:
        approved = listeners(tool, port)
        if not approved:
            print(
                f"No listener found on port {port}. Run just dev again to retry.",
                file=sys.stderr,
            )
            return False

        print(f"Port {port} is used by:", flush=True)
        for pid in approved:
            show_process(pid)
        print("Kill these processes and retry app startup? [y/N] ", end="", flush=True)
        if not is_yes(sys.stdin.readline()):
            return False

        # Only signal approved PIDs that still own the port.
        current = set(listeners(tool, port))
        for pid in approved:
            if pid in current:
                try:
                    terminate_process(pid)
                except OSError:
                    print(
                        f"Could not stop process {pid}. App startup cancelled.",
                        file=sys.stderr,
                    )
                    return False

        deadline = time.monotonic() + 5
        while listeners(tool, port):
            if time.monotonic() >= deadline:
                print(
                    f"Port {port} is still in use. App startup cancelled.",
                    file=sys.stderr,
                )
                return False
            time.sleep(0.1)
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        print(f"Cannot identify the process on port {port}: {error}", file=sys.stderr)
        return False

    print(f"Port {port} is free. Retrying app startup…", flush=True)
    return True


def port_available(port: int) -> bool:
    """Check both localhost address families, including ports whose PID is hidden."""
    for family, address in ((socket.AF_INET, "127.0.0.1"), (socket.AF_INET6, "::1")):
        try:
            with socket.socket(family, socket.SOCK_STREAM) as sock:
                sock.bind((address, port))
        except OSError as error:
            if error.errno in (errno.EAFNOSUPPORT, errno.EADDRNOTAVAIL):
                continue
            return False
    return True


def vite_cache(port: int) -> Path:
    name = ".vite" if port == PORT else f".vite-port-{port}"
    return APP / "node_modules" / name


def locked_ports(port: int) -> set[int]:
    """Vite may reject a second server on any port using the same cache."""
    result_ports: set[int] = set()
    for lock in (vite_cache(port) / "lock").glob("*.json"):
        try:
            record = json.loads(lock.read_text())
            if record.get("command") != "dev":
                continue
            pid = record["pid"]
            if type(pid) is not int or pid <= 0:
                continue
            urls = record.get("urls", {}).get("local", [])
            lock_ports = {urlsplit(url).port for url in urls}
            for locked_port in lock_ports:
                if locked_port is None:
                    continue
                # Confirm that the lock still names the listener. Stale locks
                # can survive a crash, and their PIDs can be reused.
                try:
                    if pid in listeners(port=locked_port):
                        result_ports.add(locked_port)
                except (OSError, subprocess.CalledProcessError):
                    if not port_available(locked_port):
                        result_ports.add(locked_port)
        except (OSError, ValueError, KeyError, AttributeError, TypeError):
            continue
    return result_ports


def available(port: int) -> bool:
    return port_available(port) and port_available(port + 1) and not locked_ports(port)


def choose_port() -> int | None:
    if available(PORT):
        return PORT
    free = next((port for port in FALLBACK_PORTS if available(port)), None)
    conflicts = locked_ports(PORT) | {
        port for port in (PORT, PORT + 1) if not port_available(port)
    }
    print(
        "Existing dev server or listener on port(s): "
        + ", ".join(map(str, sorted(conflicts))),
        flush=True,
    )
    if not sys.stdin.isatty():
        if free is not None:
            print(
                f"Leaving the existing server running and using port {free}.",
                flush=True,
            )
            return free
        print("All fallback ports are in use. Stop a dev server and retry.")
        return None
    prompt = (
        f"Use port {free} instead [U], stop conflicting processes [s], or quit [q]? "
        if free is not None
        else "Stop conflicting processes [s] or quit [q]? "
    )
    answer = input(prompt).strip().lower()
    if free is not None and answer in ("", "u", "use"):
        return free
    if answer in ("s", "stop"):
        for conflict in sorted(conflicts):
            if not port_available(conflict) and not release_port(conflict):
                return None
        if available(PORT):
            return PORT
        print("The default port or Vite cache is still in use. Run just dev again.")
    return None


def run_with_retry(port: int) -> int:
    while True:
        status, conflict = run_tauri(port)
        if status == 0 or not conflict or not release_port(port):
            return status


def main() -> int:
    try:
        port = choose_port()
        return 1 if port is None else run_with_retry(port)
    except (KeyboardInterrupt, EOFError):
        return 130
    except OSError as error:
        print(f"Cannot start Tauri: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
