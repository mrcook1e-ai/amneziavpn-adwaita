"""Thin wrapper around the privileged `amneziette-helper` (via pkexec).

The helper lives at /usr/local/bin/amneziette-helper and is whitelisted by
a polkit action with allow_active=yes, so an active graphical user can run
it without a password prompt.
"""
from __future__ import annotations

import json
import re
import subprocess

HELPER = "/usr/local/bin/amneziette-helper"
SAFE_IFACE = re.compile(r"^[a-zA-Z0-9_-]{1,15}$")


class TunnelError(RuntimeError):
    pass


def _check_iface(name: str) -> None:
    if not SAFE_IFACE.fullmatch(name):
        raise TunnelError(f"invalid interface name: {name!r}")


def _run(*args: str, stdin: str | None = None) -> str:
    cp = subprocess.run(
        ["pkexec", HELPER, *args],
        capture_output=True,
        text=True,
        input=stdin,
        check=False,
        timeout=60,
    )
    if cp.returncode == 126:
        raise TunnelError("Permission denied (polkit). Run install-system.sh again.")
    if cp.returncode == 127:
        raise TunnelError("Helper not found. Run install-system.sh.")
    if cp.returncode != 0:
        raise TunnelError(cp.stderr.strip() or cp.stdout.strip() or f"helper failed (exit {cp.returncode}): {' '.join(args)}")
    return cp.stdout


def install_conf(iface: str, conf_text: str) -> None:
    _check_iface(iface)
    _run("install", iface, stdin=conf_text)


def up(iface: str) -> None:
    _check_iface(iface)
    _run("up", iface)


def down(iface: str) -> None:
    _check_iface(iface)
    _run("down", iface)


def is_up(iface: str) -> bool:
    _check_iface(iface)
    cp = subprocess.run(["ip", "-j", "link", "show", iface], capture_output=True, text=True)
    if cp.returncode != 0:
        return False
    try:
        return bool(json.loads(cp.stdout))
    except json.JSONDecodeError:
        return False


def stats(iface: str) -> dict[str, int]:
    _check_iface(iface)
    cp = subprocess.run(["ip", "-j", "-s", "link", "show", iface], capture_output=True, text=True)
    if cp.returncode != 0:
        return {"rx": 0, "tx": 0}
    data = json.loads(cp.stdout)
    if not data:
        return {"rx": 0, "tx": 0}
    s = data[0].get("stats64", {})
    return {"rx": int(s.get("rx", {}).get("bytes", 0)), "tx": int(s.get("tx", {}).get("bytes", 0))}
