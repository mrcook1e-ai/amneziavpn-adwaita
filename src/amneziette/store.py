"""Profile storage. JSON on disk under XDG_CONFIG_HOME/amneziette/."""
from __future__ import annotations

import json
import os
from dataclasses import asdict
from pathlib import Path

from .vpn_url import Profile


def _config_dir() -> Path:
    base = os.environ.get("XDG_CONFIG_HOME") or str(Path.home() / ".config")
    p = Path(base) / "amneziette"
    p.mkdir(parents=True, exist_ok=True)
    return p


def _path() -> Path:
    return _config_dir() / "profiles.json"


def load() -> list[Profile]:
    p = _path()
    if not p.exists():
        return []
    raw = json.loads(p.read_text())
    out = []
    for d in raw:
        # backward-compat: tuple vs list for dns
        d["dns"] = tuple(d.get("dns", ("1.1.1.1", "")))
        out.append(Profile(**d))
    return out


def save(profiles: list[Profile]) -> None:
    _path().write_text(json.dumps([asdict(p) for p in profiles], indent=2, ensure_ascii=False))
