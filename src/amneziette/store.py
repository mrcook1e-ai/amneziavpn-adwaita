"""Profile storage. JSON on disk under XDG_CONFIG_HOME/amneziette/."""
from __future__ import annotations

import dataclasses
import json
import os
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
    fields = {f.name for f in dataclasses.fields(Profile)}
    out: list[Profile] = []
    for d in raw:
        # forward-compat: drop unknown keys; back-compat: provide defaults for missing ones.
        clean = {k: v for k, v in d.items() if k in fields}
        if "dns" in clean:
            clean["dns"] = tuple(clean["dns"])
        out.append(Profile(**clean))
    return out


def save(profiles: list[Profile]) -> None:
    _path().write_text(json.dumps([dataclasses.asdict(p) for p in profiles],
                                    indent=2, ensure_ascii=False))
