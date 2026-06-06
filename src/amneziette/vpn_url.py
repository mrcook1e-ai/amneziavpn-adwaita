"""Decode/encode AmneziaVPN `vpn://` URLs and the editable profile model.

Mirrors the encoder in `amneziawg-panel/internal/awg/amneziavpn.go`.
Pipeline: JSON -> qCompress (4-byte BE length + zlib) -> base64url (no padding).
"""
from __future__ import annotations

import base64
import json
import re
import struct
import zlib
from dataclasses import dataclass, field
from typing import Literal


SplitMode = Literal["all", "whitelist", "blacklist"]
AwgVersion = Literal["1.0", "1.5", "2.0"]
Intensity = Literal["low", "medium", "high"]


@dataclass
class Profile:
    # ---- core (from vpn:// or first import) ----
    name: str
    host: str
    port: int
    dns: tuple[str, str]
    conf: str          # raw .conf as shipped by the server (preserved verbatim)
    raw: dict = field(default_factory=dict)  # full root JSON

    # ---- user overrides ----
    mtu: int = 0                          # 0 = inherit from conf, otherwise force
    persistent_keepalive: int = 0         # 0 = off
    jc: int | None = None                 # None = inherit
    jmin: int | None = None
    jmax: int | None = None
    s1: int | None = None
    s2: int | None = None
    s3: int | None = None
    s4: int | None = None
    h1: str | None = None                 # str — AWG 2.0 supports "start-end" ranges
    h2: str | None = None
    h3: str | None = None
    h4: str | None = None
    # CPS chain (AWG 1.5 / 2.0 only)
    i1: str | None = None
    i2: str | None = None
    i3: str | None = None
    i4: str | None = None
    i5: str | None = None

    # ---- generator metadata (for "regenerate" + UI hints) ----
    awg_version: AwgVersion = "2.0"
    intensity: Intensity = "medium"
    router_mode: bool = False

    # ---- routing / split tunnel ----
    split_mode: SplitMode = "all"
    split_list: str = ""                  # newline-separated CIDR/IP, # comments

    def host_port(self) -> str:
        return f"{self.host}:{self.port}"


# ===== decoder =====
def decode(url: str) -> Profile:
    payload = url.removeprefix("vpn://")
    raw = base64.urlsafe_b64decode(payload + "=" * (-len(payload) % 4))
    try:
        struct.unpack(">I", raw[:4])
        root = json.loads(zlib.decompress(raw[4:]))
    except (zlib.error, json.JSONDecodeError):
        # Fallback for legacy uncompressed format: base64(JSON) without header.
        root = json.loads(raw)

    awg = root["containers"][0]["awg"]
    last = awg["last_config"]
    if isinstance(last, str):
        last = json.loads(last)

    return Profile(
        name=root.get("description") or root.get("hostName", "amnezia"),
        host=root.get("hostName", ""),
        port=int(last.get("port", awg.get("port", 51820))),
        dns=(root.get("dns1") or "1.1.1.1", root.get("dns2") or ""),
        conf=last["config"],
        raw=root,
    )


def encode(root: dict) -> str:
    body = json.dumps(root, separators=(",", ":")).encode()
    prefix = struct.pack(">I", len(body))
    compressed = zlib.compress(body, level=9)
    return "vpn://" + base64.urlsafe_b64encode(prefix + compressed).rstrip(b"=").decode()


# ===== conf transformations =====
_DNS = re.compile(r"^\s*DNS\s*=.*$", re.MULTILINE)
_MTU = re.compile(r"^\s*MTU\s*=.*$", re.MULTILINE)
_KEEP = re.compile(r"^\s*PersistentKeepalive\s*=.*$", re.MULTILINE)
_ALLOWED = re.compile(r"^\s*AllowedIPs\s*=.*$", re.MULTILINE)
_OBF_LINE = re.compile(r"^\s*(Jc|Jmin|Jmax|S1|S2|H1|H2|H3|H4)\s*=.*$", re.MULTILINE)
_POSTUP = re.compile(r"^\s*PostUp\s*=.*$", re.MULTILINE)
_POSTDOWN = re.compile(r"^\s*PostDown\s*=.*$", re.MULTILINE)


def _set_iface_field(conf: str, pattern: re.Pattern, line: str) -> str:
    if pattern.search(conf):
        return pattern.sub(line, conf, count=1)
    return conf.replace("[Interface]", f"[Interface]\n{line}", 1)


def _set_peer_field(conf: str, pattern: re.Pattern, line: str) -> str:
    if pattern.search(conf):
        return pattern.sub(line, conf, count=1)
    return conf.replace("[Peer]", f"[Peer]\n{line}", 1)


def _parse_iplist(text: str) -> list[str]:
    out = []
    for raw in (text or "").splitlines():
        s = raw.split("#", 1)[0].strip()
        if not s:
            continue
        out.append(s if "/" in s else f"{s}/32")
    return out


def build_conf(p: Profile) -> str:
    """Apply all profile overrides onto the raw .conf and return the final text."""
    conf = p.conf

    # ---- DNS ----
    dns = ", ".join(s for s in (p.dns[0], p.dns[1]) if s)
    if dns:
        conf = _set_iface_field(conf, _DNS, f"DNS = {dns}")
    else:
        conf = _DNS.sub("", conf)

    # ---- MTU ----
    if p.mtu > 0:
        conf = _set_iface_field(conf, _MTU, f"MTU = {p.mtu}")

    # ---- Obfuscation (AmneziaWG fields live in [Interface]) ----
    obf: dict[str, object] = {
        "Jc": p.jc, "Jmin": p.jmin, "Jmax": p.jmax,
        "S1": p.s1, "S2": p.s2, "S3": p.s3, "S4": p.s4,
        "H1": p.h1, "H2": p.h2, "H3": p.h3, "H4": p.h4,
        "I1": p.i1, "I2": p.i2, "I3": p.i3, "I4": p.i4, "I5": p.i5,
    }
    for key, val in obf.items():
        if val is None or val == "":
            continue
        line = f"{key} = {val}"
        per_key = re.compile(rf"^\s*{key}\s*=.*$", re.MULTILINE)
        conf = _set_iface_field(conf, per_key, line)

    # ---- PersistentKeepalive (peer field) ----
    if p.persistent_keepalive > 0:
        conf = _set_peer_field(conf, _KEEP, f"PersistentKeepalive = {p.persistent_keepalive}")

    # ---- Split tunneling via AllowedIPs ----
    cidrs = _parse_iplist(p.split_list)
    if p.split_mode == "whitelist" and cidrs:
        conf = _set_peer_field(conf, _ALLOWED, f"AllowedIPs = {', '.join(cidrs)}")
    elif p.split_mode == "blacklist" and cidrs:
        # Keep AllowedIPs = 0.0.0.0/0, ::/0 but exclude listed CIDRs via main-table rules.
        conf = _set_peer_field(conf, _ALLOWED, "AllowedIPs = 0.0.0.0/0, ::/0")
        rule_up = "; ".join(f"ip rule add to {c} table main priority 50" for c in cidrs)
        rule_dn = "; ".join(f"ip rule del to {c} table main priority 50" for c in cidrs)
        conf = _POSTUP.sub("", conf)
        conf = _POSTDOWN.sub("", conf)
        conf = _set_iface_field(conf, re.compile("^$^", re.M), f"PostUp = {rule_up}")
        conf = conf.rstrip() + f"\nPostUp = {rule_up}\nPostDown = {rule_dn}\n"
    else:
        # "all" mode — leave AllowedIPs as is (full tunnel).
        pass

    # squeeze blank lines that may have accumulated
    conf = re.sub(r"\n{3,}", "\n\n", conf).strip() + "\n"
    return conf


# Back-compat thin wrapper used by existing window.py
def effective_conf(p: Profile) -> str:
    return build_conf(p)
