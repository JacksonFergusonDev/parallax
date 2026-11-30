"""Run Tauri and offer to retry when Vite's port is occupied."""

import os
import re
import shutil
import signal
import subprocess
import sys
import time
from pathlib import Path

APP = Path(__file__).resolve().parents[1] / "app"
PORT = 1420
PORT_CONFLICT = b"Error: Port 1420 is already in use"
LSOF_LISTENERS = ["lsof", "-nP", "-t", f"-iTCP:{PORT}", "-sTCP:LISTEN"]
SS_LISTENERS = ["ss", "-tlnp"]
NETSTAT_LISTENERS = ["netstat", "-ano", "-p", "TCP"]
PID_RE = re.compile(r"[1-9][0-9]*")
SS_PID_RE = re.compile(r"pid=([1-9][0-9]*)")


def run_tauri() -> tuple[int, bool]:
    # Keep partial lines and terminal escape sequences visible as they arrive.
    command = shutil.which("pnpm")
    if command is None:
        print("Cannot start Tauri: pnpm is required.", file=sys.stderr)
        return 127, False
    conflict = False
    tail = b""
    with subprocess.Popen(
        [command, "tauri", "dev"],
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
                conflict = PORT_CONFLICT in window
                tail = window[-(len(PORT_CONFLICT) - 1) :]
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


def parse_lsof(output: str) -> list[int]:
    pids = output.splitlines()
    if any(PID_RE.fullmatch(pid) is None for pid in pids):
        raise ValueError("lsof reported an invalid process ID")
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


def parse_netstat(output: str, port: int = PORT) -> list[int]:
    pids: list[int] = []
    for line in output.splitlines():
        parts = line.split()
        if (
            len(parts) < 5
            or parts[0].upper() != "TCP"
            or parts[3].upper() != "LISTENING"
        ):
            continue
        if not _matches_port(parts[1], port):
            continue
        if PID_RE.fullmatch(parts[4]) is None:
            raise ValueError("netstat reported an invalid process ID")
        pids.append(int(parts[4]))
    return list(dict.fromkeys(pids))


def listener_tool() -> str | None:
    if sys.platform == "win32":
        return "netstat" if shutil.which("netstat") is not None else None
    if shutil.which("lsof") is not None:
        return "lsof"
    if sys.platform.startswith("linux") and shutil.which("ss") is not None:
        return "ss"
    return None


def listeners(tool: str | None = None) -> list[int]:
    selected = listener_tool() if tool is None else tool
    if selected == "netstat":
        result = subprocess.run(
            NETSTAT_LISTENERS, capture_output=True, text=True, check=False
        )
        result.check_returncode()
        return parse_netstat(result.stdout)
    if selected == "lsof":
        result = subprocess.run(
            LSOF_LISTENERS, capture_output=True, text=True, check=False
        )
        # lsof exits 1 without output if nothing matched.
        if result.returncode == 1 and not result.stdout and not result.stderr:
            return []
        result.check_returncode()
        return parse_lsof(result.stdout)
    if selected == "ss":
        result = subprocess.run(
            SS_LISTENERS, capture_output=True, text=True, check=False
        )
        result.check_returncode()
        return parse_ss(result.stdout)
    raise FileNotFoundError("no port-inspection tool available")


def show_process(pid: int) -> None:
    if sys.platform == "win32":
        subprocess.run(
            ["tasklist", "/FI", f"PID eq {pid}", "/FO", "CSV", "/NH"],
            check=False,
        )
    else:
        subprocess.run(["ps", "-p", str(pid), "-o", "pid=,comm="], check=False)


def terminate_process(pid: int) -> None:
    if sys.platform == "win32":
        result = subprocess.run(
            ["taskkill", "/PID", str(pid), "/T", "/F"],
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


def release_port() -> bool:
    tool = listener_tool()
    if tool is None:
        required = (
            "netstat"
            if sys.platform == "win32"
            else "lsof or ss"
            if sys.platform.startswith("linux")
            else "lsof"
        )
        print(
            f"Cannot identify the process on port {PORT}: {required} is required.",
            file=sys.stderr,
        )
        return False

    try:
        approved = listeners(tool)
        if not approved:
            print(
                f"No listener found on port {PORT}. Run just dev again to retry.",
                file=sys.stderr,
            )
            return False

        print(f"Port {PORT} is used by:", flush=True)
        for pid in approved:
            show_process(pid)
        print("Kill these processes and retry app startup? [y/N] ", end="", flush=True)
        if not is_yes(sys.stdin.readline()):
            return False

        # Only signal approved PIDs that still own the port.
        current = set(listeners(tool))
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
        while listeners(tool):
            if time.monotonic() >= deadline:
                print(
                    f"Port {PORT} is still in use. App startup cancelled.",
                    file=sys.stderr,
                )
                return False
            time.sleep(0.1)
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        print(f"Cannot identify the process on port {PORT}: {error}", file=sys.stderr)
        return False

    print(f"Port {PORT} is free. Retrying app startup…", flush=True)
    return True


def main() -> int:
    try:
        while True:
            status, conflict = run_tauri()
            if status == 0 or not conflict or not release_port():
                return status
    except KeyboardInterrupt:
        return 130
    except OSError as error:
        print(f"Cannot start Tauri: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
