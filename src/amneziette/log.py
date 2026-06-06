"""Tiny JSONL append-only logger at XDG_CACHE_HOME/amneziette/log.jsonl."""
from __future__ import annotations

import datetime as dt
import json
import os
from pathlib import Path


def _path() -> Path:
    base = os.environ.get("XDG_CACHE_HOME") or str(Path.home() / ".cache")
    p = Path(base) / "amneziette"
    p.mkdir(parents=True, exist_ok=True)
    return p / "log.jsonl"


def write(level: str, msg: str, **extra) -> None:
    rec = {"ts": dt.datetime.now().isoformat(timespec="seconds"),
           "level": level, "msg": msg, **extra}
    try:
        with _path().open("a", encoding="utf-8") as f:
            f.write(json.dumps(rec, ensure_ascii=False) + "\n")
    except OSError:
        pass


def info(msg: str, **extra) -> None: write("info", msg, **extra)
def warn(msg: str, **extra) -> None: write("warn", msg, **extra)
def error(msg: str, **extra) -> None: write("error", msg, **extra)


def tail(limit: int = 200) -> list[dict]:
    """Return the last `limit` records, oldest-first."""
    p = _path()
    if not p.exists():
        return []
    with p.open(encoding="utf-8") as f:
        lines = f.readlines()[-limit:]
    out = []
    for line in lines:
        try:
            out.append(json.loads(line))
        except json.JSONDecodeError:
            continue
    return out


def clear() -> None:
    try:
        _path().unlink()
    except FileNotFoundError:
        pass
