"""Decode/encode AmneziaVPN `vpn://` URLs and the editable profile model.

Mirrors the encoder in `amneziawg-panel/internal/awg/amneziavpn.go`.
Pipeline: JSON -> qCompress (4-byte BE length + zlib) -> base64url (no padding).
"""
from __future__ import annotations

import base64
import functools
import ipaddress
import json
import re
import struct
import zlib
from dataclasses import dataclass, field
from typing import Literal


SplitMode = Literal["all", "whitelist", "blacklist"]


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
    h1: int | None = None
    h2: int | None = None
    h3: int | None = None
    h4: int | None = None

    # ---- routing / split tunnel ----
    split_mode: SplitMode = "all"
    split_list: str = ""                  # newline-separated CIDR/IP, # comments

    def host_port(self) -> str:
        return f"{self.host}:{self.port}"


# ===== decoder =====
def decode(url: str) -> Profile:
    payload = url.removeprefix("vpn://")
    raw = base64.urlsafe_b64decode(payload + "=" * (-len(payload) % 4))
    struct.unpack(">I", raw[:4])
    root = json.loads(zlib.decompress(raw[4:]))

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


def _set_allowed_ips(conf: str, cidrs: list[str], chunk: int = 50) -> str:
    """Replace AllowedIPs in [Peer] with chunked multi-line entries.

    awg-quick reads conf line by line with a fixed C buffer (~4 KB).
    A single AllowedIPs line with 1000+ CIDRs gets truncated → parse error.
    WireGuard accumulates multiple AllowedIPs lines per peer, so splitting
    into chunks of `chunk` entries is safe and avoids the buffer limit.
    """
    # Remove all existing AllowedIPs lines
    conf = _ALLOWED.sub("", conf)
    # Build chunked replacement
    lines = []
    for i in range(0, len(cidrs), chunk):
        lines.append("AllowedIPs = " + ", ".join(cidrs[i:i + chunk]))
    block = "\n".join(lines)
    return conf.replace("[Peer]", f"[Peer]\n{block}", 1)


@functools.lru_cache(maxsize=8)
def _cidr_complement_cached(exclude: tuple[str, ...]) -> tuple[str, ...]:
    """Cached wrapper — same blacklist → no recomputation."""
    return tuple(_cidr_complement(list(exclude)))


def _cidr_complement(exclude: list[str]) -> list[str]:
    """Return AllowedIPs = 0.0.0.0/0 + ::/0 MINUS the excluded CIDRs.

    Used for blacklist mode: traffic to excluded CIDRs goes direct (main table),
    everything else goes through the VPN — no PostUp/PostDown needed.
    """
    v4: list[ipaddress.IPv4Network] = [ipaddress.ip_network("0.0.0.0/0")]
    v6: list[ipaddress.IPv6Network] = [ipaddress.ip_network("::/0")]

    for raw in exclude:
        try:
            net = ipaddress.ip_network(raw, strict=False)
        except ValueError:
            continue
        if net.version == 4:
            nxt: list[ipaddress.IPv4Network] = []
            for blk in v4:
                nxt.extend(blk.address_exclude(net) if blk.overlaps(net) else [blk])
            v4 = nxt
        else:
            nxt6: list[ipaddress.IPv6Network] = []
            for blk in v6:
                nxt6.extend(blk.address_exclude(net) if blk.overlaps(net) else [blk])
            v6 = nxt6

    return [str(n) for n in v4 + v6]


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
    obf = {"Jc": p.jc, "Jmin": p.jmin, "Jmax": p.jmax,
           "S1": p.s1, "S2": p.s2,
           "H1": p.h1, "H2": p.h2, "H3": p.h3, "H4": p.h4}
    for key, val in obf.items():
        if val is None:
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
        # AllowedIPs = listed CIDRs only.
        # Auto-include DNS IPs so name resolution still works inside the tunnel.
        dns_ips = [s for s in (p.dns[0], p.dns[1]) if s]
        extra = [f"{ip}/32" for ip in dns_ips
                 if ip and f"{ip}/32" not in cidrs and ip not in cidrs]
        conf = _set_allowed_ips(conf, cidrs + extra)
    elif p.split_mode == "blacklist" and cidrs:
        # AllowedIPs = complement(0.0.0.0/0, blacklist).
        # Kernel routes only complement subnets through VPN; blacklisted go direct.
        # No PostUp/PostDown — avoids shell line-length limits entirely.
        conf = _POSTUP.sub("", conf)
        conf = _POSTDOWN.sub("", conf)
        complement = list(_cidr_complement_cached(tuple(cidrs)))
        conf = _set_allowed_ips(conf, complement)
    else:
        # "all" mode — leave AllowedIPs as is (full tunnel, no split).
        pass

    # squeeze blank lines that may have accumulated
    conf = re.sub(r"\n{3,}", "\n\n", conf).strip() + "\n"
    return conf


# Back-compat thin wrapper used by existing window.py
def effective_conf(p: Profile) -> str:
    return build_conf(p)


# ===== conf field parser (for read-only display) =====
def parse_conf_fields(conf: str) -> dict[str, str]:
    """Return a flat dict of key→value from a WireGuard .conf.

    Sections are prefixed: Interface.* and Peer.*.
    Unknown/blank lines are skipped.
    """
    result: dict[str, str] = {}
    section = ""
    for raw in conf.splitlines():
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        if line.startswith("[") and line.endswith("]"):
            section = line[1:-1]
            continue
        if "=" in line:
            k, _, v = line.partition("=")
            result[f"{section}.{k.strip()}"] = v.strip()
    return result
